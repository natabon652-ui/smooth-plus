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
const MAX_COPY_CHARS: usize = 32_768;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    NoLanguage,
    Unavailable,
    Failed,
}

pub fn fits(w: u32, h: u32, bytes: u64) -> bool {
    w > 0 && h > 0 && w.max(h) <= 16384 && u64::from(w) * u64::from(h) <= MAX_PIXELS && bytes <= MAX_BYTES
}

/// Target dimensions for OCR: always within `max.min(MAX_EDGE)`, and small crops are scaled up
/// when `upscale` is true so tiny UI text becomes legible to Windows OCR.
pub fn target_size(w: u32, h: u32, max: u32, upscale: bool) -> Option<(u32, u32)> {
    let limit = max.min(MAX_EDGE);
    if w == 0 || h == 0 || limit == 0 {
        return None;
    }
    let longest = w.max(h);
    if longest > limit {
        let k = limit as f64 / longest as f64;
        return Some((((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1)));
    }
    if upscale {
        let want: f64 = if w.min(h) < 60 { 3.0 } else if w.min(h) < 160 || longest < 400 { 2.0 } else { 1.0 };
        let k = want.min(limit as f64 / longest as f64);
        if k > 1.0 {
            return Some((((w as f64 * k).round() as u32).clamp(1, limit), ((h as f64 * k).round() as u32).clamp(1, limit)));
        }
    }
    Some((w, h))
}

/// Join OCR lines into plain clipboard text: preserve original case, trim outer whitespace per
/// line, drop blank lines, separate with `\n`, and cap at `limit` characters without a trailing `\n`.
pub fn join_lines<'a>(lines: impl IntoIterator<Item = &'a str>, limit: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for raw in lines {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if !out.is_empty() {
            if count + 1 >= limit {
                break;
            }
            out.push('\n');
            count += 1;
        }
        for ch in line.chars() {
            if count >= limit {
                return out;
            }
            out.push(ch);
            count += 1;
        }
    }
    out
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

fn header_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24 || !png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        return None;
    }
    let dim = |i| u32::from_be_bytes(png[i..i + 4].try_into().unwrap());
    let (w, h) = (dim(16), dim(20));
    fits(w, h, png.len() as u64).then_some((w, h))
}

#[cfg(test)]
fn valid_header(png: &[u8]) -> bool {
    header_size(png).is_some()
}

fn bitmap(path: &Path, max: u32, upscale: bool) -> Option<SoftwareBitmap> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_BYTES || max == 0 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    let (w, h) = header_size(&bytes)?;
    let (tw, th) = target_size(w, h, max, upscale)?;
    let p = if upscale && (tw != w || th != h) {
        image::decode_sized(&bytes, tw, th).ok()?
    } else {
        image::decode(&bytes, max.min(MAX_EDGE)).ok()?
    };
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

/// Dedicated worker for an explicit user click, without background I/O throttling.
pub fn worker(f: impl FnOnce(bool)) {
    unsafe {
        if RoInitialize(RO_INIT_MULTITHREADED).is_err() {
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
    let pixels = bitmap(path, OcrEngine::MaxImageDimension().ok()?, false)?;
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

/// Recognize real lines and original casing from a local stash PNG for copying to the clipboard.
pub fn read_lines(root: &Path, path: &Path, stop: impl Fn() -> bool) -> std::result::Result<String, ReadError> {
    if stop() {
        return Err(ReadError::Failed);
    }
    if !local_png(root, path) {
        return Err(ReadError::Unavailable);
    }
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| ReadError::NoLanguage)?;
    if stop() {
        return Err(ReadError::Failed);
    }
    let max = OcrEngine::MaxImageDimension().map_err(|_| ReadError::Failed)?;
    let pixels = bitmap(path, max, true).ok_or(ReadError::Unavailable)?;
    if stop() {
        return Err(ReadError::Failed);
    }
    let op = engine.RecognizeAsync(&pixels).map_err(|_| ReadError::Failed)?;
    let start = Instant::now();
    while op.Status().map_err(|_| ReadError::Failed)?.0 == 0 {
        if stop() || start.elapsed() >= Duration::from_secs(12) {
            let _ = op.Cancel();
            return Err(ReadError::Failed);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    if stop() {
        return Err(ReadError::Failed);
    }
    let result = op.GetResults().map_err(|_| ReadError::Failed)?;
    let lines = result.Lines().map_err(|_| ReadError::Failed)?;
    let count = lines.Size().map_err(|_| ReadError::Failed)?;
    let mut parts = Vec::with_capacity(count as usize);
    for idx in 0..count {
        let line = lines.GetAt(idx).map_err(|_| ReadError::Failed)?;
        parts.push(line.Text().map_err(|_| ReadError::Failed)?.to_string_lossy());
    }
    Ok(join_lines(parts.iter().map(String::as_str), MAX_COPY_CHARS))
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

    #[test]
    fn joins_lines_preserving_case_and_respecting_limit() {
        assert_eq!(
            join_lines(["  Hello World  ", "", "   \t ", "Вторая Строка\r\n", "  123 "], 100),
            "Hello World\nВторая Строка\n123"
        );
        assert_eq!(join_lines(["   ", "\n"], 100), "");
        assert_eq!(join_lines(["abc", "def"], 5), "abc\nd");
        assert_eq!(join_lines(["abc", "def"], 4), "abc");
        assert_eq!(join_lines(["Привет", "Мир"], 6), "Привет");
        assert_eq!(join_lines(["abc"], 0), "");
    }

    #[test]
    fn upscales_small_crops_within_dimension_limit() {
        assert_eq!(target_size(0, 10, 2048, true), None);
        assert_eq!(target_size(10, 10, 0, true), None);
        // Tiny single-line crop scales 3x.
        assert_eq!(target_size(180, 24, 4096, true), Some((540, 72)));
        // Medium small crop scales 2x.
        assert_eq!(target_size(300, 100, 4096, true), Some((600, 200)));
        // Wide thin strip stays within MAX_EDGE.
        let (w, h) = target_size(1200, 28, 4096, true).unwrap();
        assert!(w <= MAX_EDGE && h <= MAX_EDGE && h > 28);
        // Smaller engine limit is respected.
        let (w, h) = target_size(400, 50, 1000, true).unwrap();
        assert_eq!((w, h), (1000, 125));
        // Ordinary screenshot is left untouched.
        assert_eq!(target_size(1920, 1080, 4096, true), Some((1920, 1080)));
        // Large screenshot scales down within MAX_EDGE.
        assert_eq!(target_size(3840, 2160, 4096, true), Some((2048, 1152)));
        // Search path without upscale leaves small crops untouched.
        assert_eq!(target_size(180, 24, 4096, false), Some((180, 24)));
    }

    #[test]
    #[ignore]
    fn reads_lines_of_a_real_picture() {
        let path = std::path::PathBuf::from(std::env::var_os("SMOOTH_OCR_PICTURE").expect("SMOOTH_OCR_PICTURE"));
        let dir = path.parent().expect("picture parent folder");
        let mut out = None;
        worker(|ready| {
            assert!(ready, "WinRT worker not ready");
            out = Some(read_lines(dir, &path, || false));
        });
        let res = out.expect("worker callback did not run");
        match &res {
            Ok(text) => println!("{text}"),
            Err(err) => println!("{err:?}"),
        }
        assert!(res.is_ok(), "read_lines failed: {res:?}");
    }
}
