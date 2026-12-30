//! Clipboard persistence. Only a verified ciphertext can replace the last good file.
use smooth_core::{date, stash::Stash, store};
use smooth_platform::{util, vault};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Win32::Foundation::{GENERIC_READ, HANDLE};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_DISPOSITION_INFO, FILE_SHARE_READ, FileDispositionInfo, MoveFileW, SetFileInformationByHandle,
};

const HEADER: &[u8] = b"SMST\x01";
type Transform = fn(&[u8]) -> smooth_platform::Result<Vec<u8>>;

#[derive(Clone, Copy)]
struct Cipher {
    seal: Transform,
    open: Transform,
}

struct Plain(Vec<u8>);
impl Drop for Plain {
    fn drop(&mut self) {
        for b in &mut self.0 {
            unsafe { std::ptr::write_volatile(b, 0) };
        }
    }
}

pub struct History {
    path: PathBuf,
    cipher: Cipher,
    // Both fingerprints are of the bytes actually read, never timestamps.
    previous: Option<String>,
    imported: Option<String>,
    writable: bool,
    pub retired_pictures: Vec<String>,
}

impl Default for History {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            cipher: Cipher { seal: vault::seal, open: vault::open },
            previous: None,
            imported: None,
            writable: false,
            retired_pictures: Vec::new(),
        }
    }
}

fn digest(bytes: &[u8]) -> Option<String> {
    u32::try_from(bytes.len()).ok()?;
    let hash = util::sha256(bytes);
    (!hash.is_empty()).then_some(hash)
}

fn read(path: &Path) -> io::Result<(File, Vec<u8>)> {
    // While deciding whether to retire the legacy file, keep the dat stable.
    let mut file = File::options().read(true).share_mode(FILE_SHARE_READ.0).open(path)?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes)?;
    Ok((file, bytes))
}

// Delete only this exact, exclusively opened file. A path-based deletion after
// closing it could remove a newer copy written by a previous version.
fn retire(path: &Path, expected: &[u8]) -> io::Result<()> {
    let mut f = File::options().read(true).access_mode(GENERIC_READ.0 | DELETE.0).share_mode(0).open(path)?;
    let mut actual = Plain(vec![]);
    f.read_to_end(&mut actual.0)?;
    if actual.0 == expected {
        let info = FILE_DISPOSITION_INFO { DeleteFile: true.into() };
        unsafe {
            SetFileInformationByHandle(HANDLE(f.as_raw_handle()), FileDispositionInfo, (&raw const info).cast(), size_of_val(&info) as u32)?;
        }
    }
    Ok(())
}

fn move_new(from: &Path, to: &Path) -> bool {
    unsafe { MoveFileW(&HSTRING::from(from), &HSTRING::from(to)) }.is_ok()
}

fn quarantine(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let stamp = date::stamp(util::to_local(util::now())).replace(' ', "-");
    for i in 0..100 {
        let suffix = if i == 0 { String::new() } else { format!("-{i}") };
        let dest = path.with_file_name(format!("stash-{stamp}{suffix}.locked"));
        if dest.with_extension("restored").exists() {
            continue;
        }
        if move_new(path, &dest) {
            return true;
        }
        if !dest.exists() {
            break;
        }
    }
    false
}

fn legacy(bytes: &[u8]) -> Option<Stash> {
    if let Some(b) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let (units, rest) = b.as_chunks::<2>();
        if !rest.is_empty() {
            return None;
        }
        let text = String::from_utf16(&units.iter().map(|u| u16::from_le_bytes(*u)).collect::<Vec<_>>()).ok()?;
        return serde_json::from_str(&text).ok();
    }
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).ok()
}

impl History {
    pub fn load(dir: &Path) -> (Self, Stash) {
        let mut disk = Self { path: dir.join("stash.dat"), ..Self::default() };
        let stash = disk.start();
        (disk, stash)
    }

    fn decrypt(&self, bytes: &[u8]) -> Option<Plain> {
        (self.cipher.open)(bytes.strip_prefix(HEADER)?).ok().map(Plain)
    }

    fn decode(&self, bytes: &[u8]) -> Option<(Option<String>, Stash)> {
        serde_json::from_slice(&self.decrypt(bytes)?.0).ok()
    }

    fn start(&mut self) -> Stash {
        let mut stash = self.load_current();
        if self.writable {
            self.recover(&mut stash);
        }
        stash
    }

    fn recover(&mut self, stash: &mut Stash) {
        let Some(dir) = self.path.parent() else { return };
        let Ok(entries) = fs::read_dir(dir) else { return };
        let mut paths: Vec<_> = entries.flatten().filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("stash-") && name.ends_with(".locked") && e.file_type().is_ok_and(|t| t.is_file())
        }).map(|e| e.path()).collect();
        // Names start with the sortable date and time of quarantine.
        paths.sort_unstable_by(|a, b| b.cmp(a));
        for path in paths.into_iter().take(4) {
            let Ok((file, bytes)) = read(&path) else { continue };
            let Some((_, recovered)) = self.decode(&bytes) else { continue };
            let mut merged = stash.clone();
            merged.merge(recovered);
            if !self.save(&mut merged) {
                break;
            }
            *stash = merged;
            let Ok((_guard, saved)) = read(&self.path) else { break };
            if digest(&saved) != self.previous {
                break;
            }
            drop(file);
            move_new(&path, &path.with_extension("restored"));
        }
    }

    fn load_current(&mut self) -> Stash {
        let mut stash = Stash::default();
        let mut guard = None;
        for wait in [0, 40, 120] {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            match read(&self.path) {
                Ok((file, bytes)) => {
                    let Some((imported, saved)) = self.decode(&bytes) else { continue };
                    self.imported = imported;
                    self.previous = digest(&bytes);
                    self.writable = self.previous.is_some();
                    guard = Some(file);
                    stash = saved;
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    self.writable = true;
                    break;
                }
                Err(_) => {}
            }
        }
        if guard.is_none() && !self.writable {
            self.writable = quarantine(&self.path);
        }

        let json = self.path.with_extension("json");
        let bytes = match read(&json) {
            Ok((_, b)) => Plain(b),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return stash,
            Err(_) => {
                // A busy legacy file is not proof of an empty history.
                self.writable &= guard.is_some();
                return stash;
            }
        };
        let Some(hash) = digest(&bytes.0) else {
            self.writable = false;
            return legacy(&bytes.0).filter(|_| guard.is_none()).unwrap_or(stash);
        };
        if self.imported.as_ref() == Some(&hash) && self.writable {
            // Only reachable on a subsequent launch. Respect intervening deletions.
            let _ = retire(&json, &bytes.0);
            return stash;
        }
        let Some(old) = legacy(&bytes.0) else {
            self.writable &= guard.is_some();
            return stash;
        };
        if guard.is_some() {
            stash.merge(old);
        } else {
            stash = old;
        }
        drop(guard);
        self.imported = Some(hash);
        // Migration failure freezes disk changes for this run. Both inputs
        // remain available for the next launch, even if a normal Save follows.
        self.writable = self.writable && self.commit(&stash, self.previous.clone(), false)
            && read(&self.path).ok().and_then(|(_, data)| digest(&data)) == self.previous;
        stash
    }

    pub fn writable(&self) -> bool {
        self.writable
    }

    pub fn save(&mut self, stash: &mut Stash) -> bool {
        if !self.writable {
            return false;
        }
        let mut locked = false;
        let expected = match read(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(_) => return false,
            Ok((_, bytes)) => {
                let Some(hash) = digest(&bytes) else { return false };
                if self.previous.as_ref() != Some(&hash) {
                    if let Some((_, other)) = self.decode(&bytes) {
                        // Keep both branches in memory too, including for subsequent saves.
                        stash.merge(other);
                    } else {
                        locked = true;
                    }
                }
                Some(hash)
            }
        };
        self.commit(stash, expected, locked)
    }

    fn commit(&mut self, stash: &Stash, expected: Option<String>, locked: bool) -> bool {
        // Stash serialization applies write_history (including code echoes).
        let Ok(json) = serde_json::to_vec(&(&self.imported, stash)) else { return false };
        let plain = Plain(json);
        let Ok(ciphertext) = (self.cipher.seal)(&plain.0) else { return false };
        let bytes = [HEADER, &ciphertext].concat();
        let Some(hash) = digest(&bytes) else { return false };

        // Stage beside the destination, with a different .tmp from old versions.
        // Verify the actual file before committing, including on an upgrade merge.
        let staged = self.path.with_extension(format!("dat.{}.pending", std::process::id()));
        if store::write_atomic(&staged, &bytes).is_err() {
            return false;
        }
        let Ok(written) = fs::read(&staged) else { return false };
        if written != bytes || self.decrypt(&written).is_none_or(|p| p.0 != plain.0) {
            return false;
        }
        // Recheck after staging. Never move a changed file aside before
        // verifying its replacement.
        let committed = match expected {
            None => move_new(&staged, &self.path),
            Some(hash) => {
                if read(&self.path).ok().and_then(|(_, b)| digest(&b)) != Some(hash) {
                    return false;
                }
                if locked {
                    quarantine(&self.path) && move_new(&staged, &self.path)
                } else {
                    fs::rename(&staged, &self.path).is_ok()
                }
            }
        };
        if committed {
            self.previous = Some(hash);
        }
        committed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::stash::StashKind;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn toggle(b: &[u8]) -> smooth_platform::Result<Vec<u8>> {
        Ok(b.iter().map(|c| !c).collect())
    }

    fn fail(_: &[u8]) -> smooth_platform::Result<Vec<u8>> {
        Err(windows::Win32::Foundation::E_FAIL.into())
    }

    const MOCK: Cipher = Cipher { seal: toggle, open: toggle };

    struct DropDir(PathBuf);
    impl Drop for DropDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl std::ops::Deref for DropDir {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }
    impl AsRef<Path> for DropDir {
        fn as_ref(&self) -> &Path {
            &self.0
        }
    }

    fn folder() -> DropDir {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let id = ID.fetch_add(1, Ordering::Relaxed);
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("smooth-history-{}-{time}-{id}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        DropDir(dir)
    }

    fn start(dir: &Path, cipher: Cipher) -> (History, Stash) {
        let mut disk = History { path: dir.join("stash.dat"), cipher, ..History::default() };
        let stash = disk.start();
        (disk, stash)
    }

    fn text(s: &str) -> StashKind {
        StashKind::Text(s.to_owned())
    }

    fn seed(dir: &Path) -> PathBuf {
        let path = dir.join("stash.json");
        let mut s = Stash::default();
        s.push(text("original text"), 1, None);
        s.push(StashKind::Image("image.png".into()), 2, None);
        s.items[0].pinned = true;
        s.items[0].ocr = Some("screenshot words".into());
        s.push(StashKind::Code { code: "998877".into(), from: "sender".into() }, 3, None);
        s.push(text("998877"), 4, None);
        store::save(&path, &s).unwrap();
        path
    }

    #[test]
    fn dpapi_file_contains_neither_text_nor_ocr() {
        let dir = folder();
        let (mut h, mut s) = History::load(&dir);
        s.push(text("plain clipboard text"), 1, None);
        s.push(StashKind::Image("plain image path".into()), 2, None);
        s.items[0].ocr = Some("plain screenshot text".into());
        assert!(h.save(&mut s));
        let data = fs::read(&h.path).unwrap();
        assert!(!data.windows(5).any(|w| w == b"plain"));
        assert_eq!(History::load(&dir).1.items, s.items);
    }

    #[test]
    fn migrate_then_restart_after_user_changes() {
        let dir = folder();
        let old = seed(&dir);
        let original = fs::read(&old).unwrap();
        let (mut h, mut s) = start(&dir, MOCK);
        assert_eq!(fs::read(&old).unwrap(), original);
        let data = fs::read(&h.path).unwrap();
        assert!(data.starts_with(HEADER));
        for phrase in ["original text", "screenshot words", "image.png"] {
            assert!(!data.windows(phrase.len()).any(|w| w == phrase.as_bytes()));
        }
        assert_eq!(s.items.len(), 2);
        s.remove(1);
        s.push(text("new text"), 5, None);
        s.push(StashKind::Code { code: "337799".into(), from: "sender".into() }, 6, None);
        s.push(text("337799"), 7, None);
        assert!(h.save(&mut s));
        let (_, s) = start(&dir, MOCK);
        assert!(!old.exists());
        assert_eq!(s.items.len(), 2);
        assert!(s.get(1).is_none());
        assert_eq!(s.get(5).unwrap().kind, text("new text"));
        let image = s.get(2).unwrap();
        assert!(image.pinned);
        assert_eq!(image.ocr.as_deref(), Some("screenshot words"));
    }

    #[test]
    fn downgrade_merge_preserves_both_branches_and_does_not_trim() {
        let dir = folder();
        let old = seed(&dir);
        let (mut h, mut s) = start(&dir, MOCK);
        s.push(text("new branch"), 5, None);
        assert!(h.save(&mut s));
        let mut older: Stash = serde_json::from_slice(&fs::read(&old).unwrap()).unwrap();
        older.items[1].pinned = true;
        for i in 0..Stash::OTHERS {
            older.push(text(&format!("old branch {i}")), i as i64 + 6, None);
        }
        store::save(&old, &older).unwrap();
        let (_, merged) = start(&dir, MOCK);
        assert!(old.exists());
        assert_eq!(merged.items.len(), Stash::OTHERS + 3);
        assert!(merged.get(1).unwrap().pinned && merged.get(2).unwrap().pinned);
        assert_eq!(merged.get(5).unwrap().kind, text("new branch"));
        assert_eq!(merged.get(155).unwrap().kind, text("old branch 0"));
        let (_, again) = start(&dir, MOCK);
        assert_eq!(again.items, merged.items);
        assert!(!old.exists());
    }

    #[test]
    fn changed_json_with_same_size_is_reconciled_before_retirement() {
        let dir = folder();
        let old = seed(&dir);
        let (h, first) = start(&dir, MOCK);
        let bytes = fs::read_to_string(&old).unwrap();
        let revised = bytes.replace("original text", "modified text").replace("screenshot words", "additional words");
        assert_eq!(bytes.len(), revised.len());
        fs::write(&old, revised).unwrap();
        let data = fs::read(&h.path).unwrap();
        let (mut frozen, mut merged) = start(&dir, Cipher { seal: fail, ..MOCK });
        assert_eq!(merged.items.len(), first.items.len() + 2);
        assert!(!frozen.save(&mut merged));
        assert_eq!(fs::read(&h.path).unwrap(), data);
        assert!(old.exists());
        assert_eq!(start(&dir, MOCK).1.items, merged.items);
        assert!(old.exists());
        assert_eq!(start(&dir, MOCK).1.items, merged.items);
        assert!(!old.exists());
    }

    #[test]
    fn write_or_readback_failure_keeps_the_only_copy() {
        for busy in [true, false] {
            let dir = folder();
            let old = seed(&dir);
            let original = fs::read(&old).unwrap();
            let cipher = if busy {
                fs::create_dir(dir.join(format!("stash.dat.{}.tmp", std::process::id()))).unwrap();
                MOCK
            } else {
                Cipher { open: fail, ..MOCK }
            };
            let (mut h, s) = start(&dir, cipher);
            assert!(!h.writable && !h.path.exists());
            assert_eq!(s.items.len(), 2);
            assert!(!h.save(&mut Stash::default()));
            assert_eq!(fs::read(&old).unwrap(), original);
            if !busy {
                assert_eq!(start(&dir, MOCK).1.items, s.items);
                assert!(old.exists());
            }
        }
    }

    #[test]
    fn no_plain_fallback_or_replacement_on_failed_save() {
        let dir = folder();
        let (mut h, mut s) = start(&dir, MOCK);
        s.push(text("first"), 1, None);
        assert!(h.save(&mut s));
        let before = fs::read(&h.path).unwrap();
        s.push(text("second"), 2, None);
        for cipher in [Cipher { seal: fail, ..MOCK }, Cipher { open: fail, ..MOCK }] {
            h.cipher = cipher;
            assert!(!h.save(&mut s));
            assert_eq!(fs::read(&h.path).unwrap(), before);
            assert!(!dir.join("stash.json").exists());
        }
        h.cipher = MOCK;
        assert!(h.save(&mut s));
        assert_eq!(start(&dir, MOCK).1.items, s.items);
    }

    #[test]
    fn stale_session_preserves_both_branches_on_later_saves() {
        let dir = folder();
        let (mut h, mut s) = start(&dir, MOCK);
        s.push(text("first"), 1, None);
        assert!(h.save(&mut s));
        let (mut stale, mut old) = start(&dir, MOCK);
        s.push(text("second"), 2, None);
        assert!(h.save(&mut s));
        old.push(text("local"), 3, None);
        assert!(stale.save(&mut old));
        assert_eq!(old.items.len(), 3);
        assert!(old.items.iter().any(|i| i.kind == text("second")));
        assert_eq!(start(&dir, MOCK).1.items, old.items);
        old.push(text("later"), 4, None);
        assert!(stale.save(&mut old));
        assert_eq!(start(&dir, MOCK).1.items, old.items);
    }

    #[test]
    fn missing_dat_is_recreated_from_memory() {
        let dir = folder();
        let (mut h, mut s) = start(&dir, MOCK);
        s.push(text("first"), 1, None);
        assert!(h.save(&mut s));
        fs::rename(&h.path, dir.join("elsewhere.dat")).unwrap();
        s.push(text("second"), 2, None);
        assert!(h.save(&mut s));
        assert_eq!(start(&dir, MOCK).1.items, s.items);
    }

    #[test]
    fn temporarily_locked_history_returns_once_after_new_copies() {
        let dir = folder();
        let (mut h, mut s) = start(&dir, MOCK);
        s.push(text("before"), 1, None);
        s.items[0].pinned = true;
        assert!(h.save(&mut s));
        let original = fs::read(&h.path).unwrap();
        let (mut first, mut fresh) = start(&dir, Cipher { open: fail, ..MOCK });
        assert!(fresh.items.is_empty());
        let locked = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path())
            .find(|p| p.extension().is_some_and(|ext| ext == "locked")).unwrap();
        first.cipher = MOCK;
        fresh.push(text("after"), 2, None);
        assert!(first.save(&mut fresh));
        assert_eq!(fs::read(&locked).unwrap(), original);
        let (mut second, mut both) = start(&dir, MOCK);
        assert_eq!(both.items.len(), 2);
        assert_eq!(both.items[0].kind, text("after"));
        assert_eq!(both.items[1].kind, text("before"));
        assert!(both.items[1].pinned);
        assert!(!locked.exists());
        assert_eq!(fs::read(locked.with_extension("restored")).unwrap(), original);
        let recovered = both.items[1].id;
        both.remove(recovered);
        assert!(second.save(&mut both));
        assert_eq!(start(&dir, MOCK).1.items, fresh.items);
    }

    #[test]
    fn damaged_data_is_preserved_with_or_without_legacy() {
        for with_old in [true, false] {
            let dir = folder();
            if with_old {
                seed(&dir);
            }
            let bad = [HEADER, b"broken"].concat();
            fs::write(dir.join("stash.dat"), &bad).unwrap();
            let (mut h, mut s) = start(&dir, MOCK);
            assert_eq!(s.items.len(), if with_old { 2 } else { 0 });
            assert!(h.save(&mut s));
            assert!(fs::read_dir(&dir).unwrap().flatten().map(|e| e.path())
                .any(|p| p.extension().is_some_and(|ext| ext == "locked") && fs::read(p).unwrap() == bad));
        }
    }

    #[test]
    fn busy_dat_disables_writes_even_after_it_is_released() {
        let dir = folder();
        let old = seed(&dir);
        let (h, s) = start(&dir, MOCK);
        let original = fs::read(&h.path).unwrap();
        let busy = File::options().read(true).share_mode(0).open(&h.path).unwrap();
        let (mut blocked, fallback) = start(&dir, MOCK);
        drop(busy);
        assert_eq!(fallback.items, s.items);
        assert!(old.exists() && !blocked.save(&mut Stash::default()));
        assert_eq!(fs::read(&h.path).unwrap(), original);
    }

    #[test]
    fn transient_open_error_retries_without_quarantine() {
        fn flaky(b: &[u8]) -> smooth_platform::Result<Vec<u8>> {
            static CALLS: AtomicUsize = AtomicUsize::new(0);
            if CALLS.fetch_add(1, Ordering::Relaxed) == 0 { fail(b) } else { toggle(b) }
        }
        let dir = folder();
        seed(&dir);
        let (h, s) = start(&dir, MOCK);
        let original = fs::read(&h.path).unwrap();
        let (_, retried) = start(&dir, Cipher { open: flaky, ..MOCK });
        assert_eq!(s.items, retried.items);
        assert_eq!(fs::read(&h.path).unwrap(), original);
    }

    #[test]
    #[ignore]
    fn a_copy_of_a_real_history_survives() {
        let src_dir = PathBuf::from(std::env::var_os("SMOOTH_HISTORY_COPY").expect("SMOOTH_HISTORY_COPY"));
        let src = src_dir.join("stash.json");
        let raw = fs::read(&src).expect("read");
        let expected = legacy(&raw).expect("parse");
        let dir = folder();
        let dst = dir.join("stash.json");
        fs::copy(&src, &dst).expect("copy");

        for run in 1..=3usize {
            let (mut h, mut s) = History::load(&dir);
            assert!(h.writable(), "run {run} writable");
            assert_eq!(s.items.len(), expected.items.len(), "run {run} len");
            for (idx, (a, b)) in s.items.iter().zip(&expected.items).enumerate() {
                assert_eq!(a.id, b.id, "run {run} index {idx} id");
                assert_eq!(a.pinned, b.pinned, "run {run} index {idx} pinned");
                assert!(a.ocr == b.ocr, "run {run} index {idx} ocr");
                assert!(a.kind == b.kind, "run {run} index {idx} kind");
            }
            if run == 1 {
                assert!(dst.exists(), "run 1 json present");
                assert!(h.save(&mut s), "run 1 save");
            } else {
                assert!(!dst.exists(), "run {run} json retired");
                assert!(h.save(&mut s), "run {run} save");
            }
        }
        let pinned = expected.items.iter().filter(|i| i.pinned).count();
        let with_ocr = expected.items.iter().filter(|i| i.ocr.is_some()).count();
        println!("items={} pinned={} ocr={}", expected.items.len(), pinned, with_ocr);
    }
}
