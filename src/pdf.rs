//! PDF page rendering through the PDF engine built into Windows
//! (`Windows.Data.Pdf`). No Poppler, no extra binaries.

use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, String>;

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::HSTRING;
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Graphics::Imaging::BitmapEncoder;
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    /// Windows.Data.Pdf rejects the `\\?\` verbatim prefix returned by
    /// `canonicalize`, so strip it before handing the path to WinRT.
    fn plain_path(path: &Path) -> Result<String> {
        let canonical = path
            .canonicalize()
            .map_err(|e| format!("PDF not found: {} ({e})", path.display()))?;
        let text = canonical.to_string_lossy().into_owned();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            Ok(format!(r"\\{rest}"))
        } else if let Some(rest) = text.strip_prefix(r"\\?\") {
            Ok(rest.to_string())
        } else {
            Ok(text)
        }
    }

    fn open_document(input: &Path) -> Result<PdfDocument> {
        unsafe {
            // S_OK and S_FALSE are both fine; an already-initialized apartment
            // (RPC_E_CHANGED_MODE) can still use WinRT.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let path = plain_path(input)?;
            let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))
                .map_err(|e| format!("Cannot open PDF '{}': {e}", input.display()))?
                .get()
                .map_err(|e| format!("Cannot open PDF '{}': {e}", input.display()))?;
            PdfDocument::LoadFromFileAsync(&file)
                .map_err(|e| format!("Windows cannot read PDF '{}': {e}", input.display()))?
                .get()
                .map_err(|e| format!("Windows cannot read PDF '{}': {e}", input.display()))
        }
    }

    #[cfg(test)]
    pub fn page_count(input: &Path) -> Result<u32> {
        let doc = open_document(input)?;
        doc.PageCount().map_err(|e| format!("Cannot read PDF page count: {e}"))
    }

    /// Renders the selected 1-based pages (empty = all pages) as PNG files
    /// named page-0001.png, page-0002.png, ... in `out_dir`.
    pub fn render_pages(
        input: &Path,
        selected: &[u32],
        dpi: u32,
        out_dir: &Path,
        progress: &mut dyn FnMut(u32, u32),
    ) -> Result<Vec<PathBuf>> {
        std::fs::create_dir_all(out_dir).map_err(|e| format!("Cannot create temp folder: {e}"))?;
        let doc = open_document(input)?;
        {
            let count = doc.PageCount().map_err(|e| format!("Cannot read PDF page count: {e}"))?;
            if count == 0 {
                return Err("The PDF contains no pages".into());
            }
            let pages: Vec<u32> = if selected.is_empty() {
                (1..=count).collect()
            } else {
                for &p in selected {
                    if p == 0 || p > count {
                        return Err(format!(
                            "PDF has {count} page(s), but page {p} was requested"
                        ));
                    }
                }
                selected.to_vec()
            };
            let dpi = dpi.clamp(72, 600);
            let factor = dpi as f32 / 96.0; // Page.Size() is in 1/96 inch units
            let mut outputs = Vec::with_capacity(pages.len());
            for (i, &page_no) in pages.iter().enumerate() {
                let page = doc
                    .GetPage(page_no - 1)
                    .map_err(|e| format!("Cannot read PDF page {page_no}: {e}"))?;
                let size = page.Size().map_err(|e| format!("Cannot read PDF page size: {e}"))?;
                let w = ((size.Width * factor).round() as u32).clamp(1, 20_000);
                let h = ((size.Height * factor).round() as u32).clamp(1, 20_000);
                let opts = PdfPageRenderOptions::new().map_err(|e| e.to_string())?;
                opts.SetDestinationWidth(w).map_err(|e| e.to_string())?;
                opts.SetDestinationHeight(h).map_err(|e| e.to_string())?;
                opts.SetBitmapEncoderId(BitmapEncoder::PngEncoderId().map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
                let stream = InMemoryRandomAccessStream::new().map_err(|e| e.to_string())?;
                page.RenderWithOptionsToStreamAsync(&stream, &opts)
                    .map_err(|e| format!("Cannot render PDF page {page_no}: {e}"))?
                    .get()
                    .map_err(|e| format!("Cannot render PDF page {page_no}: {e}"))?;
                let len = stream.Size().map_err(|e| e.to_string())? as u32;
                stream.Seek(0).map_err(|e| e.to_string())?;
                let input_stream = stream.GetInputStreamAt(0).map_err(|e| e.to_string())?;
                let reader = DataReader::CreateDataReader(&input_stream).map_err(|e| e.to_string())?;
                reader.LoadAsync(len).map_err(|e| e.to_string())?.get().map_err(|e| e.to_string())?;
                let mut buf = vec![0u8; len as usize];
                reader.ReadBytes(&mut buf).map_err(|e| e.to_string())?;
                if buf.is_empty() {
                    return Err(format!("PDF page {page_no} rendered empty"));
                }
                let out = out_dir.join(format!("page-{:04}.png", i + 1));
                std::fs::write(&out, &buf).map_err(|e| format!("Cannot write rendered page: {e}"))?;
                outputs.push(out);
                progress(i as u32 + 1, pages.len() as u32);
            }
            Ok(outputs)
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    #[cfg(test)]
    pub fn page_count(_input: &Path) -> Result<u32> {
        Err("PDF rendering requires Windows 10 or later".into())
    }
    pub fn render_pages(
        _input: &Path,
        _selected: &[u32],
        _dpi: u32,
        _out_dir: &Path,
        _progress: &mut dyn FnMut(u32, u32),
    ) -> Result<Vec<PathBuf>> {
        Err("PDF rendering requires Windows 10 or later".into())
    }
}

#[cfg(test)]
pub use imp::page_count;
pub use imp::render_pages;

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn renders_pdf_fixture_pages() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/two-pages.pdf");
        assert_eq!(page_count(&fixture).unwrap(), 2);
        let out = std::env::temp_dir().join(format!("s2m-pdf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let mut seen = Vec::new();
        let pages = render_pages(&fixture, &[2], 150, &out, &mut |done, total| {
            seen.push((done, total))
        })
        .unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!(seen, vec![(1, 1)]);
        assert_eq!(pages[0].file_name().unwrap(), "page-0001.png");
        let img = image::open(&pages[0]).unwrap();
        assert!(img.width() >= 150);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn rejects_out_of_range_pages() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/two-pages.pdf");
        let out = std::env::temp_dir().join(format!("s2m-pdf-bad-{}", std::process::id()));
        let err = render_pages(&fixture, &[9], 150, &out, &mut |_, _| {}).unwrap_err();
        assert!(err.contains("page 9"), "{err}");
        let _ = std::fs::remove_dir_all(&out);
    }
}
