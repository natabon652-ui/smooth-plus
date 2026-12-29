//! Windows OCR on a single background thread. Only local PNG captures are eligible.
use crate::{image, wins};
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, Prefix};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, FILE_ATTRIBUTE_REPARSE_POINT};
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::*;

pub const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_EDGE: u32 = 2048;
const MAX_PIXELS: u64 = 8192 * 4320;
const MAX_CHARS: usize = 8192;

pub fn fits(w: u32, h: u32, bytes: u64) -> bool {
    w > 0 && h > 0 && w.max(h) <= 16384 && u64::from(w) * u64::from(h) <= MAX_PIXELS && bytes <= MAX_BYTES
}

/// Don't follow paths out of the stash, including UNC, mounted shares and reparse points.
fn local_png(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else { return false };
    if !path.is_absolute() || !path.extension().is_some_and(|s| s.eq_ignore_ascii_case("png"))
        || !relative.components().all(|c| matches!(c, Component::Normal(s) if !s.to_string_lossy().contains(':')))
    {
        return false;
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else { return false };
    let Prefix::Disk(letter) = prefix.kind() else { return false };
    let drive = HSTRING::from(format!("{}:\\", letter as char));
    if unsafe { GetDriveTypeW(&drive) } != 3 {
        return false;
    }
    let mut at = std::path::PathBuf::new();
    for c in path.components() {
        at.push(c);
        if matches!(c, Component::Normal(_)) {
            let Ok(m) = at.symlink_metadata() else { return false };
            if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return false;
            }
        } else if c == Component::ParentDir {
            return false;
        }
    }
    true
}

fn valid_header(png: &[u8]) -> bool {
    if png.len() < 24 || !png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        return false;
    }
    let dim = |i| u32::from_be_bytes(png[i..i + 4].try_into().unwrap());
    fits(dim(16), dim(20), png.len() as u64)
}

fn bitmap(path: &Path, max: u32) -> Option<SoftwareBitmap> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_BYTES || max == 0 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if !valid_header(&bytes) {
        return None;
    }
    let p = image::decode(&bytes, max.min(MAX_EDGE)).ok()?;
    drop(bytes);
    let writer = DataWriter::new().ok()?;
    writer.WriteBytes(&p.bgra).ok()?;
    SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &writer.DetachBuffer().ok()?, BitmapPixelFormat::Bgra8, p.w as i32, p.h as i32, BitmapAlphaMode::Premultiplied,
    ).ok()
}

/// Must run on a dedicated worker. No language packs are requested or downloaded.
pub fn background(f: impl FnOnce(bool)) {
    unsafe {
        let handle = GetCurrentThread();
        let low = SetThreadPriority(handle, THREAD_MODE_BACKGROUND_BEGIN)
            .or_else(|_| SetThreadPriority(handle, THREAD_PRIORITY_LOWEST));
        if low.is_err() || RoInitialize(RO_INIT_MULTITHREADED).is_err() {
            return f(false);
        }
        f(true);
        RoUninitialize();
    }
}

pub fn fullscreen() -> bool {
    wins::game_running() || wins::fullscreen(wins::foreground()).is_some()
}

/// Interrupted operations never produce an index entry. Windows cancellation is best effort.
pub fn read(root: &Path, path: &Path, stop: impl Fn() -> bool) -> Option<String> {
    if stop() || !local_png(root, path) {
        return None;
    }
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
    if stop() {
        return None;
    }
    let pixels = bitmap(path, OcrEngine::MaxImageDimension().ok()?)?;
    if stop() {
        return None;
    }
    let op = engine.RecognizeAsync(&pixels).ok()?;
    let start = Instant::now();
    // AsyncStatus::Started is zero. Poll only while Windows is actually recognising a frame.
    while op.Status().ok()?.0 == 0 {
        if stop() || start.elapsed() >= Duration::from_secs(12) {
            let _ = op.Cancel();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if stop() {
        return None;
    }
    let result = op.GetResults().ok()?;
    let text = result.Text().ok()?.to_string_lossy();
    let limited: String = text.chars().take(MAX_CHARS).collect();
    Some(smooth_core::search::normalize_query(&limited))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_png_only() {
        assert!(fits(3840, 2160, MAX_BYTES));
        assert!(!fits(1, 1, MAX_BYTES + 1));
        assert!(!fits(10000, 10000, 5));
        assert!(!valid_header(&[]));
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x04\0\0\0\x03\0".to_vec();
        assert!(valid_header(&bytes));
        bytes[16] = 255;
        assert!(!valid_header(&bytes));
    }

    #[test]
    fn no_external_files() {
        let root = Path::new(r"D:\stash");
        for name in [r"D:\elsewhere.png", r"D:\stash\..\x.png", r"D:\stash\x.txt", r"\\host\share\x.png", r"D:\stash\a:stream.png"] {
            assert!(!local_png(root, Path::new(name)));
        }
        assert!(!local_png(Path::new(r"\\host\share"), Path::new(r"\\host\share\x.png")));
    }
}
