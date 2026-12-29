//! A snapshot for the status island. Keep the sampler on its worker thread.
use crate::{apps, sqlite::Db, util};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use smooth_core::feeds::vdf;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub name: String,
    /// None when the partial file is the only evidence of a browser download.
    pub source: Option<&'static str>,
    pub folder: String,
    pub received: u64,
    pub total: Option<u64>,
}

pub fn progress(items: &[Download]) -> Option<f32> {
    let (mut done, mut size) = (0u128, 0u128);
    for d in items {
        if let Some(total) = d.total {
            done += d.received.min(total) as u128;
            size += total as u128;
        }
    }
    (size > 0).then(|| done as f32 / size as f32)
}

fn recent(now: SystemTime, changed: SystemTime, seconds: u64) -> bool {
    now.duration_since(changed).is_ok_and(|age| age < Duration::from_secs(seconds))
}

struct Manifest {
    name: String,
    received: u64,
    total: u64,
}

fn manifest(text: &str) -> Option<Manifest> {
    let field = |key| vdf(text, key).first().copied();
    Some(Manifest {
        name: field("name")?.to_owned(),
        received: field("BytesDownloaded")?.parse().ok()?,
        total: field("BytesToDownload")?.parse().ok()?,
    })
}

impl Manifest {
    fn running(&self, fresh: bool, old: Option<&Self>) -> bool {
        self.received < self.total && (fresh || old.is_some_and(|p| self.received > p.received || self.total > p.total))
    }
}

#[derive(Default)]
pub struct Sampler {
    steam: HashMap<PathBuf, (SystemTime, u64, Option<Manifest>)>,
    partials: HashMap<PathBuf, (u64, SystemTime)>,
}

fn entries(dir: &Path) -> impl Iterator<Item = fs::DirEntry> {
    fs::read_dir(dir).into_iter().flatten().flatten()
}

impl Sampler {
    pub fn sample(&mut self, downloads: &str) -> Vec<Download> {
        let now = SystemTime::now();
        let mut out = vec![];
        let mut previous = std::mem::take(&mut self.steam);
        // A closed Steam loads nothing, and its libraries can be on disks that sleep.
        let open = util::reg_u32(HKEY_CURRENT_USER, r"Software\Valve\Steam\ActiveProcess", "pid").is_some_and(|p| p != 0);
        let libs = if open { apps::steam_libs() } else { vec![] };
        for lib in libs {
            let dir = lib.join("steamapps");
            for file in entries(&dir) {
                let name = file.file_name();
                let Some(id) = name.to_str().and_then(|s| s.strip_prefix("appmanifest_")?.strip_suffix(".acf")) else { continue };
                let Ok(meta) = file.metadata() else { continue };
                let Ok(time) = meta.modified() else { continue };
                let path = file.path();
                let old = previous.remove(&path);
                let fresh = recent(now, time, 120);
                // Directory entries already contain the stamp and length on Windows.
                let (game, running) = match old {
                    Some((stamp, len, game)) if stamp == time && len == meta.len() => {
                        let running = game.as_ref().is_some_and(|g| g.running(fresh, None));
                        (game, running)
                    }
                    _ => {
                        let Ok(text) = fs::read_to_string(&path) else { continue };
                        let game = manifest(&text);
                        let last = old.as_ref().and_then(|p| p.2.as_ref());
                        let running = game.as_ref().is_some_and(|g| g.running(fresh, last));
                        (game, running)
                    }
                };
                if let (Some(game), true) = (&game, running) {
                    let staging = dir.join("downloading").join(id);
                    let folder = if staging.is_dir() { &staging } else { &dir };
                    out.push(Download {
                        name: game.name.clone(), source: Some("Steam"), folder: folder.to_string_lossy().into_owned(),
                        received: game.received, total: Some(game.total),
                    });
                }
                self.steam.insert(path, (time, meta.len(), game));
            }
        }
        let files = self.active_files(Path::new(downloads), now);
        if !files.is_empty() {
            let mut rows = HashMap::new();
            for (browser, root) in browser_roots() {
                // Opera also has single-profile installations and separate side profiles.
                if browser.starts_with("Opera") {
                    read_history(&root, browser, &mut rows);
                    profiles(&root.join("_side_profiles"), browser, &mut rows);
                }
                profiles(&root, browser, &mut rows);
            }
            for (path, received) in files {
                let target = path.with_extension("");
                let row = rows.get(&key(&path)).or_else(|| rows.get(&key(&target)));
                let name = row.and_then(|r| r.target.file_name()).or_else(|| target.file_name()).unwrap_or_default();
                out.push(Download {
                    name: name.to_string_lossy().into_owned(),
                    source: row.map(|r| r.source),
                    folder: downloads.to_owned(),
                    received: row.map_or(received, |r| received.max(r.received)),
                    total: row.and_then(|r| r.total),
                });
            }
        }
        out
    }

    fn active_files(&mut self, dir: &Path, now: SystemTime) -> Vec<(PathBuf, u64)> {
        let previous = std::mem::take(&mut self.partials);
        let mut files = vec![];
        for file in entries(dir) {
            let path = file.path();
            let Some(ext) = path.extension().and_then(|s| s.to_str()) else { continue };
            if !ext.eq_ignore_ascii_case("crdownload") && !ext.eq_ignore_ascii_case("opdownload") {
                continue;
            }
            let Ok(meta) = file.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            // Windows can defer updating the write time until the handle closes.
            let size = meta.len();
            let changed = activity(previous.get(&path).copied(), size, meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), now);
            self.partials.insert(path.clone(), (size, changed));
            if recent(now, changed, 60) {
                files.push((path, size));
            }
        }
        files
    }
}

fn activity(old: Option<(u64, SystemTime)>, size: u64, modified: SystemTime, now: SystemTime) -> SystemTime {
    match old {
        Some((last, _)) if size > last => now,
        Some((_, changed)) => changed.max(modified),
        None => modified,
    }
}

fn browser_roots() -> Vec<(&'static str, PathBuf)> {
    let mut roots = vec![];
    for (browser, env, dir) in [
        ("Chrome", "LOCALAPPDATA", r"Google\Chrome\User Data"),
        ("Edge", "LOCALAPPDATA", r"Microsoft\Edge\User Data"),
        ("Yandex", "LOCALAPPDATA", r"Yandex\YandexBrowser\User Data"),
        ("Brave", "LOCALAPPDATA", r"BraveSoftware\Brave-Browser\User Data"),
        ("Vivaldi", "LOCALAPPDATA", r"Vivaldi\User Data"),
        ("Opera", "APPDATA", r"Opera Software\Opera Stable"),
        ("Opera GX", "APPDATA", r"Opera Software\Opera GX Stable"),
    ] {
        if let Some(base) = std::env::var_os(env) {
            roots.push((browser, PathBuf::from(base).join(dir)));
        }
    }
    roots
}

fn profiles(root: &Path, browser: &'static str, rows: &mut HashMap<String, Row>) {
    for profile in entries(root) {
        if profile.file_type().is_ok_and(|t| t.is_dir()) {
            read_history(&profile.path(), browser, rows);
        }
    }
}

fn key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

#[derive(Clone)]
struct Row {
    source: &'static str,
    target: PathBuf,
    total: Option<u64>,
    received: u64,
}

fn read_history(profile: &Path, source: &'static str, rows: &mut HashMap<String, Row>) {
    let path = profile.join("History");
    if !path.is_file() {
        return;
    }
    let Some(db) = Db::immutable(&path) else { return };
    let Some(active) = db.rows(c"SELECT current_path, target_path, total_bytes, received_bytes FROM downloads WHERE state = 0", 0) else { return };
    for fields in active {
        let [current, target, total, received] = fields.as_slice() else { continue };
        let row = Row {
            source,
            target: PathBuf::from(target),
            total: total.parse().ok().filter(|&n| n > 0),
            received: received.parse().unwrap_or(0),
        };
        if !target.is_empty() {
            rows.insert(key(Path::new(target)), row.clone());
        }
        if !current.is_empty() {
            rows.insert(key(Path::new(current)), row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_requires_an_unfinished_manifest_and_recent_activity() {
        let text = "\"name\" \"My Game\"\n\"BytesToDownload\" \"200\"\n\"BytesDownloaded\" \"42\"";
        let game = manifest(text).unwrap();
        assert_eq!((&*game.name, game.total, game.received), ("My Game", 200, 42));
        assert!(manifest(&text.replace("42", "-1")).is_none());
        assert!(manifest("\"name\" \"My Game\"").is_none());
        let now = SystemTime::now();
        assert!(game.running(recent(now, now - Duration::from_secs(119), 120), None));
        assert!(!game.running(recent(now, now - Duration::from_secs(120), 120), Some(&game)));
        assert!(game.running(false, manifest(&text.replace("42", "41")).as_ref()));
        for done in ["200", "201"] {
            assert!(!manifest(&text.replace("42", done)).unwrap().running(true, Some(&game)));
        }
        assert!(!manifest(&text.replace("200", "0")).unwrap().running(true, None));
    }

    #[test]
    fn growth_counts_for_one_minute_even_with_a_delayed_write_stamp() {
        let now = SystemTime::now();
        let stale = now - Duration::from_secs(80);
        assert!(!recent(now, activity(None, 1, stale, now), 60));
        let changed = activity(Some((1, stale)), 2, stale, now);
        assert!(recent(now + Duration::from_secs(59), changed, 60));
        let later = now + Duration::from_secs(60);
        assert!(!recent(later, activity(Some((2, changed)), 2, stale, later), 60));
        assert!(recent(later, activity(Some((2, changed)), 2, later, later), 60));
    }

    #[test]
    fn progress_weights_bytes_and_ignores_unknown_sizes() {
        let item = |received, total| Download { name: String::new(), source: None, folder: String::new(), received, total };
        assert_eq!(progress(&[]), None);
        assert_eq!(progress(&[item(9, None), item(0, Some(0))]), None);
        assert_eq!(progress(&[item(90, Some(100)), item(10, Some(300)), item(800, None)]), Some(0.25));
        assert_eq!(progress(&[item(u64::MAX, Some(u64::MAX)), item(0, Some(u64::MAX))]), Some(0.5));
    }

    #[test]
    fn immutable_history_only_reads_running_downloads() {
        let nonce = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("downloads #100% {nonce}"));
        fs::create_dir(&dir).unwrap();
        let profile = dir.join("Profile 3");
        fs::create_dir(&profile).unwrap();
        let file = profile.join("History");
        let db = Db::fixture(&file);
        let mut rows = HashMap::new();
        read_history(&profile, "Edge", &mut rows);
        assert!(rows.is_empty());
        db.rows(c"CREATE TABLE downloads(current_path, target_path, total_bytes, received_bytes, state)", 0).unwrap();
        db.rows(c"INSERT INTO downloads VALUES ('D:/Tmp.crdownload','D:/Book.zip',500,80,0), ('','D:/Unknown',0,50,0), ('','D:/Done',10,10,1)", 0).unwrap();
        db.rows(c"BEGIN EXCLUSIVE", 0).unwrap();
        profiles(&dir, "Edge", &mut rows);
        let r = &rows[r"d:\tmp.crdownload"];
        assert_eq!((r.source, r.received, r.total), ("Edge", 80, Some(500)));
        assert_eq!(rows[r"d:\book.zip"].total, Some(500));
        assert_eq!(rows[r"d:\unknown"].total, None);
        assert!(!rows.contains_key(r"d:\done"));
    }
}
