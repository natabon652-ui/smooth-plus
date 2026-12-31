//! Finding files through the index Windows already keeps, and listing a folder pinned to the bar.
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::time::UNIX_EPOCH;
use windows::core::*;
use windows::Storage::Search::*;
use windows::Storage::*;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub name: String,
    pub path: String,
    pub folder: bool,
}

/// Recover spelling from the directory entry without following a shortcut or symlink.
/// Only report a missing file when the root of its drive or share is available.
pub fn recent_file(path: &str) -> Result<Option<Hit>> {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW, FILE_ATTRIBUTE_DIRECTORY};
    let p = Path::new(path);
    let mut entry = WIN32_FIND_DATAW::default();
    match unsafe { FindFirstFileW(&HSTRING::from(path), &mut entry) } {
        Ok(handle) => {
            let _ = unsafe { FindClose(handle) };
            let n = entry.cFileName.iter().position(|&c| c == 0).unwrap_or(entry.cFileName.len());
            let name = String::from_utf16_lossy(&entry.cFileName[..n]);
            let path = p.with_file_name(&name).to_string_lossy().into_owned();
            Ok(Some(Hit { name, path, folder: entry.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0 }))
        }
        Err(e) if [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND].iter().any(|code| e.code() == code.to_hresult())
            && p.ancestors().last().is_some_and(Path::is_dir) => Ok(None),
        Err(e) => Err(e),
    }
}

/// One file or subfolder inside a folder shown on the bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub folder: bool,
    pub size: u64,
    /// Last modification time in UTC seconds.
    pub modified: i64,
}

/// Known user folders via Windows Shell, falling back to `%USERPROFILE%\<fallback>`.
fn known_folder(id: &GUID, fallback: &str) -> String {
    unsafe {
        if let Some(p) = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(crate::util::take).filter(|p| !p.is_empty()) {
            return p;
        }
    }
    home().map(|h| format!("{h}\\{fallback}")).unwrap_or_default()
}
pub fn downloads_dir() -> String {
    known_folder(&FOLDERID_Downloads, "Downloads")
}
pub fn desktop_dir() -> String {
    known_folder(&FOLDERID_Desktop, "Desktop")
}
pub fn documents_dir() -> String {
    known_folder(&FOLDERID_Documents, "Documents")
}

/// Lists non-hidden, non-system files and subfolders in `dir`.
/// Returns `(exists, entries)`. Safe to call from a worker thread.
pub fn list_dir(dir: &str, max: usize) -> (bool, Vec<Entry>) {
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    const SCAN_CAP: usize = 2000;

    let path = Path::new(dir);
    if dir.is_empty() || !path.is_dir() {
        return (false, vec![]);
    }
    let Ok(read) = std::fs::read_dir(path) else {
        return (false, vec![]);
    };
    let mut out = Vec::new();
    for item in read.flatten().take(SCAN_CAP) {
        let name = item.file_name().to_string_lossy().into_owned();
        if name.is_empty() || name.eq_ignore_ascii_case("desktop.ini") || name.eq_ignore_ascii_case("thumbs.db") {
            continue;
        }
        let Ok(meta) = item.metadata() else { continue };
        let attrs = meta.file_attributes();
        if attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 {
            continue;
        }
        let folder = meta.is_dir();
        let size = if folder { 0 } else { meta.len() };
        let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
        out.push(Entry { name, path: item.path().to_string_lossy().into_owned(), folder, size, modified });
    }
    // Keep the most recent entries when capping large folders so newest downloads are never dropped.
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out.truncate(max);
    (true, out)
}

/// Files and folders under the user's profile whose name contains every word of `query`.
pub fn search(query: &str, max: usize) -> Result<Vec<Hit>> {
    let Some((home, names)) = home().zip(names(query)) else { return Ok(vec![]) };
    find(&home, &names, max)
}
/// The same everywhere else, for those who let Windows index more than their own folders. A disk it does not index has
/// nothing to say, and says so at once.
pub fn elsewhere(query: &str, max: usize) -> Vec<Hit> {
    let Some((home, names)) = home().zip(names(query)) else { return vec![] };
    let filter = format!("{names} AND NOT System.ItemPathDisplay:~<\"{home}\\\"");
    let mut out = vec![];
    for disk in crate::stats::fixed() {
        if out.len() < max {
            out.extend(find(&format!("{disk}:\\"), &filter, max - out.len()).unwrap_or_default());
        }
    }
    out
}

/// What programs keep for themselves, and shortcuts to apps, which are found as apps.
const OF_NO_USE: [&str; 2] = [r"\AppData\", r"\Start Menu\"];

fn home() -> Option<String> {
    std::env::var("USERPROFILE").ok().filter(|h| !h.is_empty())
}
/// The question to the index: every word somewhere in the name.
fn names(query: &str) -> Option<String> {
    let words: Vec<String> = query.split_whitespace().map(|w| w.replace(['"', '*', '(', ')', ':'], "")).filter(|w| !w.is_empty()).collect();
    (!words.is_empty()).then(|| words.iter().map(|w| format!("System.FileName:~=\"{w}\"")).collect::<Vec<_>>().join(" AND "))
}
fn find(dir: &str, filter: &str, max: usize) -> Result<Vec<Hit>> {
    let o = QueryOptions::new()?;
    o.SetFolderDepth(FolderDepth::Deep)?;
    o.SetIndexerOption(IndexerOption::OnlyUseIndexer)?;
    o.SetUserSearchFilter(&HSTRING::from(filter))?;
    let sort = o.SortOrder()?;
    sort.Clear()?;
    sort.Append(&SortEntry { PropertyName: h!("System.DateModified").clone(), AscendingOrder: false })?;
    let dir = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir))?.join()?;
    let items = dir.CreateItemQueryWithOptions(&o)?.GetItemsAsync(0, max as u32)?.join()?;
    Ok(items
        .into_iter()
        .filter_map(|i| Some(Hit { name: i.Name().ok()?.to_string(), path: i.Path().ok()?.to_string(), folder: i.IsOfType(StorageItemTypes::Folder).unwrap_or(false) }))
        .filter(|h| !h.path.is_empty() && !OF_NO_USE.iter().any(|p| h.path.contains(p)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_folder_skips_desktop_ini_and_handles_missing_paths() {
        assert_eq!(list_dir("", 50), (false, vec![]));
        let missing = std::env::temp_dir().join(format!("smooth-no-such-dir-{}", std::process::id()));
        assert_eq!(list_dir(&missing.to_string_lossy(), 50), (false, vec![]));

        let dir = std::env::temp_dir().join(format!("smooth-folder-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Sub")).unwrap();
        std::fs::write(dir.join("desktop.ini"), b"[.ShellClassInfo]").unwrap();
        std::fs::write(dir.join("note.txt"), b"hello").unwrap();

        let (exists, items) = list_dir(&dir.to_string_lossy(), 50);
        let _ = std::fs::remove_dir_all(&dir);

        assert!(exists);
        assert_eq!(items.len(), 2);
        assert!(!items.iter().any(|e| e.name.eq_ignore_ascii_case("desktop.ini")));
        let note = items.iter().find(|e| e.name == "note.txt").unwrap();
        assert!(!note.folder && note.size == 5 && note.modified > 0);
        let sub = items.iter().find(|e| e.name == "Sub").unwrap();
        assert!(sub.folder && sub.size == 0);
    }
}
