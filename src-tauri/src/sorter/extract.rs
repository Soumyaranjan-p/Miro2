//! Text extraction for classification. PDF text, plain text (.txt/.md).
//! Images and scanned PDFs return None in Phase 1: OCR lands in Phase 2 and
//! is a graceful fallback (filename-only classification), never an error.

use std::path::Path;

const MAX_BYTES: u64 = 5 * 1024 * 1024;
const MAX_CHARS: usize = 200_000;

pub fn extract_text(path: &Path) -> Option<String> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "pdf" => extract_pdf(path),
        "txt" | "md" | "markdown" | "log" | "csv" => {
            let meta = std::fs::metadata(path).ok()?;
            if meta.len() > MAX_BYTES {
                return None;
            }
            let bytes = std::fs::read(path).ok()?;
            let text = String::from_utf8_lossy(&bytes).into_owned();
            Some(truncate(text))
        }
        // Phase 2: Windows OCR for images. Any failure (no OCR language
        // pack, unsupported format, timeout) returns None and the file is
        // classified by name alone. Scanned PDFs have no embedded text and
        // no page renderer here, so they stay filename-only by design.
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tif" | "tiff" => ocr_image(path),
        _ => None,
    }
}

fn extract_pdf(path: &Path) -> Option<String> {
    let text = pdf_extract::extract_text(path).ok()?;
    let text = text.trim().to_string();
    if text.is_empty() {
        // Scanned PDF: no embedded text. Phase 2 adds OCR here.
        return None;
    }
    Some(truncate(text))
}

/// OCR one image with the Windows OCR engine (user-profile languages).
/// Bounded by a timeout; every failure path is None, never a panic.
fn ocr_image(path: &Path) -> Option<String> {
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use std::time::{Duration, Instant};

    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::StorageFile;

    async fn recognize(path: &Path) -> Option<String> {
        let path_h = windows::core::HSTRING::from(path.as_os_str());
        let file = StorageFile::GetFileFromPathAsync(&path_h)
            .ok()?
            .await
            .ok()?;
        let stream = file.OpenReadAsync().ok()?.await.ok()?;
        let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.await.ok()?;
        let bitmap = decoder.GetSoftwareBitmapAsync().ok()?.await.ok()?;
        let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
        let result = engine.RecognizeAsync(&bitmap).ok()?.await.ok()?;
        let text = format!("{}", result.Text().ok()?);
        let text = text.trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    // Minimal block_on: WinRT operations complete on their own threads, so
    // polling with a no-op waker plus a short sleep drives them to rest.
    let waker = std::task::Waker::noop();
    let mut cx = Context::from_waker(&waker);
    let mut fut = Box::pin(recognize(path));
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match Pin::as_mut(&mut fut).poll(&mut cx) {
            Poll::Ready(out) => return out.and_then(|t| Some(truncate(t))),
            Poll::Pending => {
                if Instant::now() > deadline {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

fn truncate(text: String) -> String {
    if text.chars().count() > MAX_CHARS {
        text.chars().take(MAX_CHARS).collect()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "miro-sorter-extract-{tag}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_text_files() {
        let dir = temp_dir("txt");
        let file = dir.join("note.txt");
        std::fs::write(&file, "Invoice total $42").unwrap();
        assert_eq!(extract_text(&file).as_deref(), Some("Invoice total $42"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn unsupported_types_return_none() {
        let dir = temp_dir("bin");
        let file = dir.join("photo.png");
        let mut f = std::fs::File::create(&file).unwrap();
        f.write_all(b"\x89PNG").unwrap();
        assert_eq!(extract_text(&file), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
