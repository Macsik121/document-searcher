use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
#[cfg(any(feature = "ocr", feature = "windows-ocr"))]
use std::process::Command;
use std::sync::{Arc, OnceLock, RwLock};
use std::time::SystemTime;
#[cfg(any(feature = "ocr", feature = "windows-ocr"))]
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result};
use lopdf::{content::Content, Dictionary, Document, Object, ObjectId};
use quick_xml::events::Event;
use quick_xml::Reader;

use crate::model::constants::TEXT_EXTENSIONS;
use crate::model::scanner::MAX_FILE_SIZE;
use crate::model::state::ExtractedPage;

const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "tiff", "bmp"];

const MAX_CACHED_TEXT_BYTES: usize = 8 * 1024 * 1024;
const MAX_CACHE_ENTRIES: usize = 4096;

#[derive(Hash, PartialEq, Eq, Clone)]
struct CacheKey {
    path: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
}

type CacheValue = std::result::Result<Arc<String>, String>;
type PagesCacheValue = std::result::Result<Arc<Vec<ExtractedPage>>, String>;

static TEXT_CACHE: OnceLock<RwLock<HashMap<CacheKey, CacheValue>>> = OnceLock::new();
static PAGES_CACHE: OnceLock<RwLock<HashMap<CacheKey, PagesCacheValue>>> = OnceLock::new();

fn cache_store() -> &'static RwLock<HashMap<CacheKey, CacheValue>> {
    TEXT_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn pages_cache_store() -> &'static RwLock<HashMap<CacheKey, PagesCacheValue>> {
    PAGES_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Normalizes Windows extended-length verbatim paths (`\\?\C:\...` and
/// `\\?\UNC\server\share\...`) produced by `Path::canonicalize()` into standard
/// paths accepted by OS Shell APIs and external CLI tools.
///
/// On Windows it also replaces forward slashes with backslashes: WinRT APIs
/// such as `StorageFile::GetFileFromPathAsync` reject mixed-separator paths
/// (e.g. `C:\Users\me/Documents/...` built by joining a base `PathBuf` with a
/// forward-slash string) with `0x800700A1` (ERROR_BAD_PATHNAME).
pub fn normalize_platform_path(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    #[cfg(target_os = "windows")]
    let raw: std::borrow::Cow<'_, str> = if raw.contains('/') {
        raw.replace('/', r"\").into()
    } else {
        raw
    };
    #[cfg(not(target_os = "windows"))]
    let raw = raw;
    if let Some(unc_tail) = raw.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc_tail}"));
    }
    if let Some(unc_tail) = raw.strip_prefix(r"\\?\unc\") {
        return PathBuf::from(format!(r"\\{unc_tail}"));
    }
    if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        return PathBuf::from(stripped);
    }
    PathBuf::from(raw.as_ref())
}

pub fn extract_text(path: &Path) -> Result<String> {
    let metadata =
        fs::metadata(path).with_context(|| format!("Cannot access {}", path.display()))?;
    if metadata.len() > MAX_FILE_SIZE {
        anyhow::bail!("File exceeds the 50 MiB extraction limit");
    }

    let key = CacheKey {
        path: path.to_path_buf(),
        len: metadata.len(),
        modified: metadata.modified().ok(),
    };

    if let Ok(guard) = cache_store().read() {
        if let Some(cached) = guard.get(&key) {
            return match cached {
                Ok(text) => Ok((**text).clone()),
                Err(err_msg) => anyhow::bail!("{err_msg}"),
            };
        }
    }

    let result = extract_text_uncached(path);

    if let Ok(mut guard) = cache_store().write() {
        if guard.len() >= MAX_CACHE_ENTRIES {
            guard.clear();
        }
        match &result {
            Ok(text) if text.len() <= MAX_CACHED_TEXT_BYTES => {
                guard.insert(key, Ok(Arc::new(text.clone())));
            }
            Ok(_) => {}
            Err(error) => {
                guard.insert(key, Err(format!("{error:#}")));
            }
        }
    }

    result
}

/// Extract text with page information from PDF files.
/// Returns a vector of pages with their text content and page numbers.
/// For non-PDF files, returns a single page with the entire document text.
/// Results are cached by (path, size, mtime) like `extract_text`.
pub fn extract_text_with_pages(path: &Path) -> Result<Vec<ExtractedPage>> {
    let metadata =
        fs::metadata(path).with_context(|| format!("Cannot access {}", path.display()))?;
    if metadata.len() > MAX_FILE_SIZE {
        anyhow::bail!("File exceeds the 50 MiB extraction limit");
    }

    let key = CacheKey {
        path: path.to_path_buf(),
        len: metadata.len(),
        modified: metadata.modified().ok(),
    };

    if let Ok(guard) = pages_cache_store().read() {
        if let Some(cached) = guard.get(&key) {
            return match cached {
                Ok(pages) => Ok((**pages).clone()),
                Err(err_msg) => anyhow::bail!("{err_msg}"),
            };
        }
    }

    let result = extract_text_with_pages_uncached(path);

    if let Ok(mut guard) = pages_cache_store().write() {
        if guard.len() >= MAX_CACHE_ENTRIES {
            guard.clear();
        }
        match &result {
            Ok(pages) => {
                let total_bytes: usize = pages.iter().map(|p| p.text.len()).sum();
                if total_bytes <= MAX_CACHED_TEXT_BYTES {
                    guard.insert(key, Ok(Arc::new(pages.clone())));
                }
            }
            Err(error) => {
                guard.insert(key, Err(format!("{error:#}")));
            }
        }
    }

    result
}

fn extract_text_with_pages_uncached(path: &Path) -> Result<Vec<ExtractedPage>> {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();

    if extension.eq_ignore_ascii_case("pdf") {
        return extract_pdf_text_with_pages(path);
    }

    // For non-PDF files, return as single page
    let text = extract_text(path)?;
    Ok(vec![ExtractedPage { number: 1, text }])
}

/// Extract text from PDF file with page information.
/// Uses lopdf for page-by-page extraction, then pdf-extract as a text-layer
/// fallback, and finally OCR (tesseract/pdftoppm or Windows WinRT) for
/// scanned/image-based PDFs.
fn extract_pdf_text_with_pages(path: &Path) -> Result<Vec<ExtractedPage>> {
    // Try lopdf first to get page-level extraction
    let lopdf_result = Document::load(path);

    match lopdf_result {
        Ok(doc) => {
            // lopdf loaded successfully: extract pages with fallbacks
            extract_pages_from_lopdf_document(&doc, path)
        }
        Err(_) => {
            // lopdf failed (malformed PDF, encryption, etc.): fallback to pdf-extract
            // which may succeed where lopdf fails. It returns flat text without pages.
            tracing::debug!(
                path = %path.display(),
                "lopdf failed to load PDF, trying pdf-extract fallback"
            );

            let path_for_extract = path.to_path_buf();
            let pe_text =
                std::panic::catch_unwind(move || pdf_extract::extract_text(&path_for_extract))
                    .ok()
                    .and_then(|r| r.ok())
                    .unwrap_or_default();

            if count_alphabetic(&pe_text) >= 32 {
                return Ok(vec![ExtractedPage {
                    number: 1,
                    text: normalize_whitespace(&pe_text),
                }]);
            }

            // No text layer from pdf-extract either: try OCR as last resort
            extract_scanned_pdf_text_with_pages(path)
        }
    }
}

/// Extract pages from a successfully loaded lopdf Document with per-page
/// fallback. Each page is extracted via the lopdf text layer first; only
/// pages whose text layer yields little or no alphabetic content are sent to
/// OCR, so mixed documents (text page + scanned page) are handled correctly
/// instead of deciding OCR-vs-text for the whole document by a single
/// summed alphabetic threshold.
fn extract_pages_from_lopdf_document(doc: &Document, path: &Path) -> Result<Vec<ExtractedPage>> {
    let pages = doc.get_pages();
    if pages.is_empty() {
        anyhow::bail!("PDF contains 0 pages");
    }

    let mut extracted_pages = Vec::with_capacity(pages.len());
    let mut page_numbers: Vec<u32> = pages.keys().copied().collect();
    page_numbers.sort();

    // Determine which pages have a usable text layer. Pages with very little
    // alphabetic content are candidates for page-level OCR.
    const PAGE_TEXT_ALPHA_THRESHOLD: usize = 16;

    let mut ocr_candidates: Vec<u32> = Vec::new();
    for &page_num in &page_numbers {
        if let Some(&page_id) = pages.get(&page_num) {
            let page_text = extract_single_page_text(doc, page_num, page_id);
            // A page is an OCR candidate when it has too little real text OR
            // its "text layer" is garbled extractor output (e.g. repeated
            // `?Identity-H Unimplemented?` markers), which passes the raw
            // alphabetic threshold but is not searchable content.
            let thin = count_alphabetic(&page_text) < PAGE_TEXT_ALPHA_THRESHOLD
                || is_garbled_text(&page_text);
            if thin {
                ocr_candidates.push(page_num);
            }
            // Preserve the page entry even before OCR: an empty page is
            // valid and OCR may fill it in below.
            extracted_pages.push(ExtractedPage {
                number: page_num,
                text: page_text,
            });
        }
    }

    // If some pages are text-thin, try a single pdf-extract pass: it sometimes
    // recovers text lopdf missed. If it yields real text, keep the per-page
    // lopdf result for the pages that already had text and fall back to OCR
    // only for the remaining candidates.
    if !ocr_candidates.is_empty() {
        let path_for_extract = path.to_path_buf();
        let pe_text =
            std::panic::catch_unwind(move || pdf_extract::extract_text(&path_for_extract))
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_default();
        if count_alphabetic(&pe_text) >= 32 && !is_garbled_text(&pe_text) {
            // pdf-extract recovered a text layer but does not report page
            // numbers. Use it as a flat fallback only when none of the
            // lopdf pages had usable text; otherwise keep page-accurate
            // lopdf results and let page-level OCR handle the thin pages.
            let total_lopdf_alpha: usize = extracted_pages
                .iter()
                .map(|p| count_alphabetic(&p.text))
                .sum();
            if total_lopdf_alpha < 32 {
                return Ok(vec![ExtractedPage {
                    number: 1,
                    text: normalize_whitespace(&pe_text),
                }]);
            }
        }

        // Page-level OCR for the text-thin pages only. Render the whole PDF
        // once and OCR the specific page images, so a mixed document does not
        // pay the OCR cost for pages that already had a text layer.
        match ocr_specific_pages(path, &ocr_candidates) {
            Ok(ocr_pages) => {
                for ocr_page in ocr_pages {
                    if let Some(slot) = extracted_pages
                        .iter_mut()
                        .find(|p| p.number == ocr_page.number)
                    {
                        if count_alphabetic(&ocr_page.text) > count_alphabetic(&slot.text)
                            || is_garbled_text(&slot.text)
                        {
                            slot.text = ocr_page.text;
                        }
                    }
                }
            }
            Err(error) => {
                tracing::warn!(
                    path = %path.display(),
                    error = %error,
                    pages = ocr_candidates.len(),
                    "Page-level OCR failed; thin pages stay unsearchable"
                );
            }
        }
    }

    // If nothing searchable came out of any page, report an honest error
    // instead of a "successful" empty index.
    let total_alpha: usize = extracted_pages
        .iter()
        .map(|page| count_alphabetic(&page.text))
        .sum();
    if total_alpha < 32 {
        anyhow::bail!("PDF has no text layer and OCR failed");
    }

    Ok(extracted_pages)
}

/// OCR a specific subset of pages, preserving their original page numbers.
///
/// Primary backend: `pdftoppm` renders the page range to PNGs and Tesseract
/// OCRs each requested page (temporary files are always removed). Fallback
/// (Windows): the WinRT OCR engine via [`ocr_pdf_pages_via_winrt`], filtered
/// to the requested page numbers. Returns an Err only when every available
/// backend failed, so the caller can report honestly instead of silently
/// returning empty pages.
#[cfg(any(feature = "ocr", feature = "windows-ocr"))]
fn ocr_specific_pages(path: &Path, page_numbers: &[u32]) -> Result<Vec<ExtractedPage>> {
    if page_numbers.is_empty() {
        return Ok(Vec::new());
    }

    match ocr_specific_pages_via_pdftoppm(path, page_numbers) {
        Ok(pages) if !pages.is_empty() => Ok(pages),
        pdftoppm_outcome => {
            if let Err(error) = &pdftoppm_outcome {
                tracing::debug!(
                    path = %path.display(),
                    error = %error,
                    "pdftoppm page-level OCR unavailable, trying next backend"
                );
            }
            match ocr_specific_pages_fallback(path, page_numbers) {
                Ok(pages) => Ok(pages),
                Err(fallback_error) => {
                    let pdftoppm_msg = match &pdftoppm_outcome {
                        Ok(_) => "pdftoppm produced no text".to_owned(),
                        Err(error) => format!("pdftoppm failed: {error:#}"),
                    };
                    Err(fallback_error).with_context(|| {
                        format!(
                            "Page-level OCR failed for {} requested pages of {} ({})",
                            page_numbers.len(),
                            path.display(),
                            pdftoppm_msg
                        )
                    })
                }
            }
        }
    }
}

/// Fallback OCR backends for [`ocr_specific_pages`] when the pdftoppm+tesseract
/// pipeline cannot run or produced nothing. On Windows the WinRT OCR engine
/// covers this; elsewhere there is no fallback yet and the caller gets an Err.
#[cfg(any(feature = "ocr", feature = "windows-ocr"))]
fn ocr_specific_pages_fallback(path: &Path, page_numbers: &[u32]) -> Result<Vec<ExtractedPage>> {
    #[cfg(target_os = "windows")]
    {
        let winrt_pages = ocr_pdf_pages_via_winrt(path)?;
        let filtered: Vec<ExtractedPage> = winrt_pages
            .into_iter()
            .filter(|page| page_numbers.contains(&page.number))
            .collect();
        if filtered.is_empty() {
            anyhow::bail!("WinRT OCR produced no text for the requested pages");
        }
        Ok(filtered)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (path, page_numbers);
        anyhow::bail!("pdftoppm OCR unavailable and no fallback backend on this platform");
    }
}

#[cfg(any(feature = "ocr", feature = "windows-ocr"))]
fn ocr_specific_pages_via_pdftoppm(
    path: &Path,
    page_numbers: &[u32],
) -> Result<Vec<ExtractedPage>> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "document-searcher-pdf-pages-{}-{timestamp}",
        std::process::id()
    ));
    fs::create_dir(&directory).with_context(|| {
        format!(
            "Could not create temporary PDF rendering directory {}",
            directory.display()
        )
    })?;

    let result: Result<Vec<ExtractedPage>> = (|| {
        let prefix = directory.join("page");
        let clean_path = normalize_platform_path(path);
        let pdftoppm_bin = resolve_pdftoppm_binary();
        let mut command = Command::new(&pdftoppm_bin);
        configure_background_command(&mut command);
        command.args(["-png", "-r", "200"]);

        // Bound the render range when possible to avoid rendering pages we
        // will not OCR. When candidates are scattered we fall back to the full
        // document and pick out only the requested page images afterwards.
        let min_page = *page_numbers.iter().min().expect("non-empty");
        let max_page = *page_numbers.iter().max().expect("non-empty");
        if max_page < u32::MAX {
            command.args(["-f", &min_page.to_string(), "-l", &max_page.to_string()]);
        }
        let output = command
            .arg(&clean_path)
            .arg(&prefix)
            .output()
            .with_context(|| {
                format!(
                    "Could not run pdftoppm ({}) for page-level OCR",
                    pdftoppm_bin.to_string_lossy()
                )
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!(
                "pdftoppm failed with status {}: {}",
                output.status,
                stderr.trim()
            );
        }

        let mut page_files: Vec<(u32, PathBuf)> = fs::read_dir(&directory)
            .context("Could not list rendered PDF pages")?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|page| page.extension().is_some_and(|extension| extension == "png"))
            .filter_map(|page| {
                let stem = page.file_stem()?.to_str()?;
                let num_str = stem.rsplit('-').next()?;
                let num: u32 = num_str.parse().ok()?;
                Some((num, page))
            })
            .filter(|(num, _)| page_numbers.contains(num))
            .collect();
        page_files.sort_by_key(|(num, _)| *num);

        let mut extracted_pages = Vec::with_capacity(page_files.len());
        for (page_num, image_path) in page_files {
            match extract_image_text(&image_path) {
                Ok(text) if !text.trim().is_empty() => {
                    extracted_pages.push(ExtractedPage {
                        number: page_num,
                        text: normalize_whitespace(&text),
                    });
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(
                        page = page_num,
                        error = %error,
                        "Page-level OCR failed for a single page, skipping it"
                    );
                }
            }
        }
        Ok(extracted_pages)
    })();

    let _ = fs::remove_dir_all(&directory);
    result
}

#[cfg(not(any(feature = "ocr", feature = "windows-ocr")))]
fn ocr_specific_pages(_path: &Path, _page_numbers: &[u32]) -> Result<Vec<ExtractedPage>> {
    Ok(Vec::new())
}

/// Extract text from a single PDF page using both lopdf builtin and custom decoder.
fn extract_single_page_text(doc: &Document, page_num: u32, page_id: ObjectId) -> String {
    let builtin = doc.extract_text(&[page_num]).unwrap_or_default();
    let custom = extract_page_custom_text(doc, page_id);

    // Normalize whitespace in builtin extraction as well
    let builtin_normalized = normalize_whitespace(&builtin);

    // Use whichever gives more alphabetic content
    if count_alphabetic(&custom) >= count_alphabetic(&builtin_normalized)
        && !custom.trim().is_empty()
    {
        custom
    } else if !builtin_normalized.trim().is_empty() {
        builtin_normalized
    } else {
        String::new()
    }
}

fn extract_text_uncached(path: &Path) -> Result<String> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default();

    if TEXT_EXTENSIONS
        .iter()
        .any(|supported| extension.eq_ignore_ascii_case(supported))
    {
        return extract_plain_text(path);
    }

    if extension.eq_ignore_ascii_case("docx") {
        return extract_docx_text(path);
    }

    if extension.eq_ignore_ascii_case("pdf") {
        return extract_pdf_text(path);
    }

    if IMAGE_EXTENSIONS
        .iter()
        .any(|supported| extension.eq_ignore_ascii_case(supported))
    {
        return extract_image_text(path);
    }

    anyhow::bail!("Unsupported document format: .{extension}");
}

fn extract_plain_text(path: &Path) -> Result<String> {
    let bytes =
        fs::read(path).with_context(|| format!("Cannot read text file: {}", path.display()))?;
    Ok(normalize_whitespace(&decode_text_bytes(&bytes)))
}

/// Decode arbitrary bytes from a `.txt`/`.md`/source file into a `String` as
/// robustly as possible, so that legacy non-UTF-8 documents (common on Russian
/// Windows) are still indexed and searchable instead of being skipped.
///
/// Decoder layers (first wins):
/// 1. **BOM fast-path** — UTF-8 / UTF-16LE / UTF-16BE byte-order marks are
///    authoritative; they decode directly without guessing.
/// 2. **Strict UTF-8 fast-path** — plain valid UTF-8 (no BOM) is the common
///    case and returns verbatim. A NUL-ratio guard rejects BOM-less UTF-16,
///    which would otherwise decode as a UTF-8 string full of NULs.
/// 3. **`chardetng` detection** — for everything else, a language-model
///    detector picks the most likely legacy encoding (CP1251 Cyrillic,
///    KOI8-R, Windows-1252, etc.) and `encoding_rs` decodes it lossily.
/// 4. **UTF-16 rescue** — if the detector's output is still NUL-heavy (it
///    can mis-detect short BOM-less UTF-16 as a single-byte encoding), retry
///    as UTF-16LE/BE and keep whichever yields fewer NULs.
///
/// This never bails on encoding grounds — only an IO failure in the caller
/// produces an error. Unmappable bytes become `U+FFFD`.
fn decode_text_bytes(bytes: &[u8]) -> String {
    // Layer 1: byte-order mark.
    if bytes.len() >= 3 && bytes[..3] == [0xEF, 0xBB, 0xBF] {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if bytes.len() >= 2 {
        if bytes[..2] == [0xFF, 0xFE] {
            return decode_utf16(bytes[2..].as_ref(), /* little */ true);
        }
        if bytes[..2] == [0xFE, 0xFF] {
            return decode_utf16(bytes[2..].as_ref(), /* little */ false);
        }
    }

    // Layer 2: strict UTF-8, but skip the attempt when the bytes look like
    // BOM-less UTF-16 (a high NUL ratio), which would otherwise decode to a
    // string full of `'\0'`.
    if !looks_like_bomless_utf16(bytes) {
        if let Ok(text) = String::from_utf8(bytes.to_vec()) {
            return text;
        }
    }

    // Layer 3: detect a legacy single-byte encoding and decode it.
    let detected = {
        let mut detector = chardetng::EncodingDetector::new();
        detector.feed(bytes, true);
        detector.guess(None, true)
    };
    let (cow, _enc, _had_errors) = detected.decode(bytes);
    let decoded = cow.into_owned();

    // Layer 4: UTF-16 rescue. `chardetng` can mis-detect short BOM-less
    // UTF-16 samples as a single-byte encoding, leaving NULs in the output.
    // If the detector's result is still NUL-heavy, try UTF-16 both ways and
    // keep whichever yields fewer NULs than the detected decode.
    if has_many_nuls(&decoded) {
        let le = decode_utf16(bytes, true);
        let be = decode_utf16(bytes, false);
        let best = [le, be]
            .into_iter()
            .min_by_key(|s| nul_count(s))
            .expect("non-empty iterator");
        if nul_count(&best) < nul_count(&decoded) {
            return best;
        }
    }

    decoded
}

/// Count `'\0'` characters in a string.
fn nul_count(s: &str) -> usize {
    s.bytes().filter(|&b| b == 0).count()
}

/// True when more than ~5% of sampled bytes are NUL — the signature of
/// BOM-less UTF-16 of mostly-ASCII text (every other byte is `0x00`).
fn looks_like_bomless_utf16(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    const SAMPLE: usize = 4096;
    let take = bytes.len().min(SAMPLE);
    let nuls = bytes[..take].iter().filter(|&&b| b == 0).count();
    nuls * 20 > take
}

/// True when more than ~5% of a *decoded* string's bytes are NUL — used to
/// decide whether the detector's output is suspect and worth a UTF-16 retry.
fn has_many_nuls(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    nul_count(s) * 20 > s.len()
}

/// Decode UTF-16 bytes (BOM already stripped) into a `String`, replacing
/// invalid surrogates with `U+FFFD`. `little_endian` selects LE vs BE.
fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i + 1 < bytes.len() {
        let unit = if little_endian {
            u16::from_le_bytes([bytes[i], bytes[i + 1]])
        } else {
            u16::from_be_bytes([bytes[i], bytes[i + 1]])
        };
        units.push(unit);
        i += 2;
    }
    if i < bytes.len() {
        // Trailing odd byte — treat it as a Latin-1 code unit.
        units.push(u16::from(bytes[i]));
    }
    String::from_utf16_lossy(&units)
}

fn extract_docx_text(path: &Path) -> Result<String> {
    let file = File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
    let mut archive = zip::ZipArchive::new(file).context("Invalid DOCX archive")?;
    let mut document = archive
        .by_name("word/document.xml")
        .context("DOCX document.xml is missing")?;

    if document.size() > MAX_FILE_SIZE {
        anyhow::bail!("DOCX document.xml exceeds the 50 MiB extraction limit");
    }

    let mut xml = String::with_capacity(document.size() as usize);
    document
        .read_to_string(&mut xml)
        .context("DOCX document.xml is not valid UTF-8")?;

    let mut reader = Reader::from_str(&xml);
    reader.trim_text(false);
    let mut output = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Text(text)) => {
                output.push_str(&text.unescape().context("Invalid XML text")?);
            }
            Ok(Event::Start(element)) if element.name().as_ref() == b"w:tab" => {
                output.push('\t');
            }
            Ok(Event::Empty(element)) if element.name().as_ref() == b"w:tab" => {
                output.push('\t');
            }
            Ok(Event::Start(element)) if element.name().as_ref() == b"w:br" => {
                output.push('\n');
            }
            Ok(Event::Empty(element)) if element.name().as_ref() == b"w:br" => {
                output.push('\n');
            }
            Ok(Event::End(element)) if element.name().as_ref() == b"w:p" => {
                output.push('\n');
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(error) => return Err(error).context("Malformed DOCX document.xml"),
        }
    }

    // Extract and OCR embedded images (word/media/*)
    let embedded_text = extract_docx_embedded_images_text(path)?;
    if !embedded_text.trim().is_empty() {
        output.push_str("\n\n--- Embedded Images Text ---\n");
        output.push_str(&embedded_text);
    }

    Ok(normalize_whitespace(&output))
}

/// Extract text from images embedded in DOCX (word/media/*).
/// Uses OCR (Tesseract/WinRT) for each image file found in the archive.
#[cfg(any(feature = "ocr", feature = "windows-ocr"))]
fn extract_docx_embedded_images_text(path: &Path) -> Result<String> {
    let file = File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
    let mut archive = zip::ZipArchive::new(file).context("Invalid DOCX archive")?;

    let mut all_text = String::new();
    let temp_dir = std::env::temp_dir();
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();

    for i in 0..archive.len() {
        let mut file = archive.by_index(i).context("Cannot read DOCX entry")?;
        let name = file.name().to_owned();

        // Only process image files in word/media/
        if !name.starts_with("word/media/") {
            continue;
        }

        let extension = Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        if !IMAGE_EXTENSIONS.contains(&extension.as_str()) {
            continue;
        }

        // Extract to temp file
        let temp_path = temp_dir.join(format!(
            "document-searcher-docx-img-{}-{}.{}",
            std::process::id(),
            timestamp,
            extension
        ));

        {
            let mut temp_file = File::create(&temp_path)
                .with_context(|| format!("Cannot create temp file {}", temp_path.display()))?;
            std::io::copy(&mut file, &mut temp_file)
                .with_context(|| format!("Cannot write temp file {}", temp_path.display()))?;
        }

        // OCR the extracted image
        match extract_image_text(&temp_path) {
            Ok(text) if !text.trim().is_empty() => {
                all_text.push_str(&format!("[Image {}]\n{}\n\n", name, text));
            }
            Ok(_) => {}
            Err(e) => {
                tracing::warn!(
                    path = %name,
                    error = %e,
                    "OCR failed for embedded DOCX image"
                );
            }
        }

        // Cleanup
        let _ = fs::remove_file(&temp_path);
    }

    Ok(all_text)
}

#[cfg(not(any(feature = "ocr", feature = "windows-ocr")))]
fn extract_docx_embedded_images_text(_path: &Path) -> Result<String> {
    Ok(String::new())
}

// ---------------------------------------------------------------------------
// Resilient PDF text extraction (lopdf Cyrillic /uniXXXX + ToUnicode + CP1251).
// ---------------------------------------------------------------------------

fn decode_afii_cyrillic(num: u32) -> Option<char> {
    match num {
        10017..=10022 => char::from_u32(0x0410 + (num - 10017)),
        10023 => Some('Ё'),
        10024..=10049 => char::from_u32(0x0416 + (num - 10024)),
        10065..=10070 => char::from_u32(0x0430 + (num - 10065)),
        10071 => Some('ё'),
        10072..=10097 => char::from_u32(0x0436 + (num - 10072)),
        894 => Some('№'),
        _ => None,
    }
}

fn decode_glyph_name(name: &str) -> Option<char> {
    let base = name.split('.').next().unwrap_or(name);
    if let Some(hex) = base.strip_prefix("uni") {
        if hex.len() >= 4 {
            if let Ok(code) = u32::from_str_radix(&hex[..4], 16) {
                return char::from_u32(code);
            }
        }
    }
    if let Some(hex) = base.strip_prefix('u') {
        if (4..=6).contains(&hex.len()) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            if let Ok(code) = u32::from_str_radix(hex, 16) {
                return char::from_u32(code);
            }
        }
    }
    if let Some(num_str) = base.strip_prefix("afii") {
        if let Ok(num) = num_str.parse::<u32>() {
            return decode_afii_cyrillic(num);
        }
    }
    match base {
        "space" | "nbspace" => Some(' '),
        "period" => Some('.'),
        "comma" => Some(','),
        "colon" => Some(':'),
        "semicolon" => Some(';'),
        "hyphen" | "minus" | "endash" | "emdash" => Some('-'),
        "guillemotleft" => Some('«'),
        "guillemotright" => Some('»'),
        "quotedblleft" | "quotedblright" | "quotedblbase" | "quotedbl" => Some('"'),
        "quotesingle" | "quoteleft" | "quoteright" => Some('\''),
        "parenleft" => Some('('),
        "parenright" => Some(')'),
        "slash" => Some('/'),
        "numbersign" => Some('#'),
        "percent" => Some('%'),
        "plus" => Some('+'),
        "equal" => Some('='),
        "question" => Some('?'),
        "exclam" => Some('!'),
        "zero" => Some('0'),
        "one" => Some('1'),
        "two" => Some('2'),
        "three" => Some('3'),
        "four" => Some('4'),
        "five" => Some('5'),
        "six" => Some('6'),
        "seven" => Some('7'),
        "eight" => Some('8'),
        "nine" => Some('9'),
        s if s.len() == 1 => s.chars().next(),
        _ => None,
    }
}

#[derive(Default)]
struct FontCharMap {
    single_byte: HashMap<u8, String>,
    two_byte: HashMap<u16, String>,
}

fn parse_hex_token(token: &str) -> Option<Vec<u8>> {
    let hex = token.trim().trim_start_matches('<').trim_end_matches('>');
    if hex.is_empty() || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let padded = if !hex.len().is_multiple_of(2) {
        format!("{hex}0")
    } else {
        hex.to_owned()
    };
    let mut bytes = Vec::with_capacity(padded.len() / 2);
    let mut idx = 0;
    while idx + 2 <= padded.len() {
        let b = u8::from_str_radix(&padded[idx..idx + 2], 16).ok()?;
        bytes.push(b);
        idx += 2;
    }
    Some(bytes)
}

fn decode_utf16be_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    if bytes.len() == 1 {
        return char::from_u32(u32::from(bytes[0])).map(|c| c.to_string());
    }
    let mut u16_units = Vec::with_capacity(bytes.len() / 2);
    let mut idx = 0;
    while idx + 1 < bytes.len() {
        u16_units.push(u16::from_be_bytes([bytes[idx], bytes[idx + 1]]));
        idx += 2;
    }
    String::from_utf16(&u16_units).ok()
}

fn insert_cmap_entry(map: &mut FontCharMap, src_bytes: &[u8], dst_str: String) {
    if src_bytes.len() == 1 {
        map.single_byte.insert(src_bytes[0], dst_str);
    } else if src_bytes.len() == 2 {
        let code = u16::from_be_bytes([src_bytes[0], src_bytes[1]]);
        map.two_byte.insert(code, dst_str);
    }
}

fn parse_tounicode_cmap(cmap_text: &str, map: &mut FontCharMap) {
    let mut lines = cmap_text.lines().map(str::trim);
    while let Some(line) = lines.next() {
        if line.ends_with("beginbfchar") {
            for entry in lines.by_ref() {
                if entry.starts_with("endbfchar") {
                    break;
                }
                let tokens: Vec<&str> = entry
                    .split('>')
                    .filter_map(|part| {
                        let start = part.find('<')?;
                        Some(&part[start + 1..])
                    })
                    .collect();
                if tokens.len() >= 2 {
                    if let (Some(src), Some(dst)) =
                        (parse_hex_token(tokens[0]), parse_hex_token(tokens[1]))
                    {
                        if let Some(decoded) = decode_utf16be_bytes(&dst) {
                            insert_cmap_entry(map, &src, decoded);
                        }
                    }
                }
            }
        } else if line.ends_with("beginbfrange") {
            for entry in lines.by_ref() {
                if entry.starts_with("endbfrange") {
                    break;
                }
                let tokens: Vec<&str> = entry
                    .split('>')
                    .filter_map(|part| {
                        let start = part.find('<')?;
                        Some(&part[start + 1..])
                    })
                    .collect();
                if tokens.len() >= 3 {
                    let (Some(start_b), Some(end_b), Some(dst_b)) = (
                        parse_hex_token(tokens[0]),
                        parse_hex_token(tokens[1]),
                        parse_hex_token(tokens[2]),
                    ) else {
                        continue;
                    };
                    if start_b.len() == 1 && end_b.len() == 1 && !dst_b.is_empty() {
                        let base_char = decode_utf16be_bytes(&dst_b)
                            .and_then(|s| s.chars().next())
                            .map(|c| c as u32);
                        if let Some(base) = base_char {
                            for code in start_b[0]..=end_b[0] {
                                let offset = u32::from(code - start_b[0]);
                                if let Some(ch) = char::from_u32(base + offset) {
                                    map.single_byte.insert(code, ch.to_string());
                                }
                            }
                        }
                    } else if start_b.len() == 2 && end_b.len() == 2 && !dst_b.is_empty() {
                        let start_u16 = u16::from_be_bytes([start_b[0], start_b[1]]);
                        let end_u16 = u16::from_be_bytes([end_b[0], end_b[1]]);
                        let base_char = decode_utf16be_bytes(&dst_b)
                            .and_then(|s| s.chars().next())
                            .map(|c| c as u32);
                        if let Some(base) = base_char {
                            if end_u16 >= start_u16 && (end_u16 - start_u16) <= 1024 {
                                for code in start_u16..=end_u16 {
                                    let offset = u32::from(code - start_u16);
                                    if let Some(ch) = char::from_u32(base + offset) {
                                        map.two_byte.insert(code, ch.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn resolve_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    match obj {
        Object::Dictionary(dict) => Some(dict),
        Object::Reference(id) => doc.get_object(*id).ok()?.as_dict().ok(),
        _ => None,
    }
}

fn build_font_char_map(doc: &Document, font_dict: &Dictionary) -> FontCharMap {
    let mut map = FontCharMap::default();

    if let Ok(encoding_obj) = font_dict.get(b"Encoding") {
        if let Some(enc_dict) = resolve_dict(doc, encoding_obj) {
            let diffs_obj = enc_dict.get(b"Differences").ok().and_then(|obj| match obj {
                Object::Array(arr) => Some(arr),
                Object::Reference(id) => doc.get_object(*id).ok().and_then(|o| o.as_array().ok()),
                _ => None,
            });
            if let Some(diffs) = diffs_obj {
                let mut current_code: u16 = 0;
                for item in diffs {
                    match item {
                        Object::Integer(code) if (0..=255).contains(code) => {
                            current_code = *code as u16;
                        }
                        Object::Name(name_bytes) => {
                            if current_code <= 255 {
                                let name = String::from_utf8_lossy(name_bytes);
                                if let Some(ch) = decode_glyph_name(&name) {
                                    map.single_byte.insert(current_code as u8, ch.to_string());
                                }
                            }
                            current_code = current_code.saturating_add(1);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    if let Ok(to_unicode_obj) = font_dict.get(b"ToUnicode") {
        let stream_res = match to_unicode_obj {
            Object::Stream(stream) => Some(stream),
            Object::Reference(id) => doc.get_object(*id).ok().and_then(|o| o.as_stream().ok()),
            _ => None,
        };
        if let Some(stream) = stream_res {
            if let Ok(decompressed) = stream.decompressed_content() {
                let cmap_text = String::from_utf8_lossy(&decompressed);
                parse_tounicode_cmap(&cmap_text, &mut map);
            }
        }
    }

    map
}

fn decode_cp1251_byte(byte: u8) -> char {
    match byte {
        0xA8 => 'Ё',
        0xB8 => 'ё',
        0xB9 => '№',
        0xAB => '«',
        0xBB => '»',
        0x96 | 0x97 => '-',
        0xC0..=0xFF => char::from_u32(0x0410 + u32::from(byte - 0xC0)).unwrap_or(' '),
        0x20..=0x7E | b'\n' | b'\r' | b'\t' => byte as char,
        _ => ' ',
    }
}

fn decode_pdf_bytes_with_font(bytes: &[u8], font_map: Option<&FontCharMap>) -> String {
    if bytes.starts_with(&[0xFE, 0xFF]) {
        if let Some(s) = decode_utf16be_bytes(&bytes[2..]) {
            return s;
        }
    }

    if let Some(map) = font_map {
        if !map.two_byte.is_empty() && bytes.len() >= 2 && bytes.len().is_multiple_of(2) {
            let mut out = String::with_capacity(bytes.len());
            let mut matched_any = false;
            let mut idx = 0;
            while idx + 1 < bytes.len() {
                let code = u16::from_be_bytes([bytes[idx], bytes[idx + 1]]);
                if let Some(mapped) = map.two_byte.get(&code) {
                    out.push_str(mapped);
                    matched_any = true;
                } else if let Some(ch) = char::from_u32(u32::from(code)) {
                    if ch.is_alphanumeric() || ch.is_whitespace() {
                        out.push(ch);
                    }
                }
                idx += 2;
            }
            if matched_any {
                return out;
            }
        }

        if !map.single_byte.is_empty() {
            let mut out = String::with_capacity(bytes.len());
            for &b in bytes {
                if let Some(mapped) = map.single_byte.get(&b) {
                    out.push_str(mapped);
                } else {
                    out.push(decode_cp1251_byte(b));
                }
            }
            return out;
        }
    }

    bytes.iter().map(|&b| decode_cp1251_byte(b)).collect()
}

fn append_pdf_text_operand(obj: &Object, font_map: Option<&FontCharMap>, output: &mut String) {
    match obj {
        Object::String(bytes, _) => {
            output.push_str(&decode_pdf_bytes_with_font(bytes, font_map));
        }
        Object::Array(items) => {
            for item in items {
                match item {
                    Object::String(bytes, _) => {
                        output.push_str(&decode_pdf_bytes_with_font(bytes, font_map));
                    }
                    Object::Integer(offset) if *offset < -120 => {
                        output.push(' ');
                    }
                    Object::Real(offset) if *offset < -120.0 => {
                        output.push(' ');
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn extract_page_custom_text(doc: &Document, page_id: ObjectId) -> String {
    let Ok(raw_content) = doc.get_page_content(page_id) else {
        return String::new();
    };
    let Ok(content) = Content::decode(&raw_content) else {
        return String::new();
    };

    let mut font_maps: BTreeMap<Vec<u8>, FontCharMap> = BTreeMap::new();
    for (name, dict) in doc.get_page_fonts(page_id) {
        font_maps.insert(name, build_font_char_map(doc, dict));
    }

    let mut current_font: Option<Vec<u8>> = None;
    let mut page_text = String::new();

    for op in &content.operations {
        match op.operator.as_str() {
            "Tf" => {
                if let Some(Object::Name(font_name)) = op.operands.first() {
                    current_font = Some(font_name.clone());
                }
            }
            "Tj" | "'" => {
                let fmap = current_font.as_ref().and_then(|f| font_maps.get(f));
                if let Some(operand) = op.operands.first() {
                    append_pdf_text_operand(operand, fmap, &mut page_text);
                }
                if op.operator == "'" {
                    page_text.push('\n');
                }
            }
            "\"" => {
                let fmap = current_font.as_ref().and_then(|f| font_maps.get(f));
                if let Some(operand) = op.operands.get(2) {
                    append_pdf_text_operand(operand, fmap, &mut page_text);
                }
                page_text.push('\n');
            }
            "TJ" => {
                let fmap = current_font.as_ref().and_then(|f| font_maps.get(f));
                if let Some(operand) = op.operands.first() {
                    append_pdf_text_operand(operand, fmap, &mut page_text);
                }
            }
            "Td" | "TD" | "T*" => {
                if !page_text.ends_with(' ') && !page_text.ends_with('\n') {
                    page_text.push(' ');
                }
            }
            "ET" if !page_text.ends_with('\n') => {
                page_text.push('\n');
            }
            _ => {}
        }
    }

    normalize_whitespace(&page_text)
}

/// Normalize whitespace in extracted text: collapse multiple spaces into single
/// space, collapse multiple newlines into single newline, and trim edges.
fn normalize_whitespace(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut prev_was_space = false;
    let mut prev_was_newline = false;

    for ch in text.chars() {
        match ch {
            ' ' | '\t' => {
                if !prev_was_space && !prev_was_newline {
                    result.push(' ');
                    prev_was_space = true;
                }
            }
            '\n' | '\r' => {
                if !prev_was_newline {
                    result.push('\n');
                    prev_was_newline = true;
                    prev_was_space = false;
                }
            }
            _ => {
                result.push(ch);
                prev_was_space = false;
                prev_was_newline = false;
            }
        }
    }

    result.trim().to_owned()
}

fn count_alphabetic(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphabetic()).count()
}

/// Detects extractor garbage that superficially looks like text: repeated
/// marker substrings such as `?Identity-H Unimplemented?` produced when a
/// PDF uses an Identity-H CID font without a usable CMap. Such output passes
/// raw alphabetic-count thresholds but carries no searchable content, so it
/// must not suppress OCR or alternative extraction backends.
///
/// Two conservative signals, either of which marks the text as garbled:
/// 1. Known extractor marker substrings cover more than 30% of the text.
/// 2. Any single line of >= 10 characters repeats enough times to cover
///    more than 50% of the whole text (garbage layers are one repeated
///    marker line).
fn is_garbled_text(text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }

    const MARKERS: &[&str] = &[
        "Identity-H Unimplemented",
        "Identity-V Unimplemented",
        "UniGB-UCS2",
        "?Identity",
    ];
    let marker_hits: usize = MARKERS
        .iter()
        .map(|marker| text.matches(marker).count() * marker.len())
        .sum();
    if marker_hits * 10 > text.len() * 3 {
        return true;
    }

    let mut line_counts: HashMap<&str, usize> = HashMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.len() >= 10 {
            *line_counts.entry(trimmed).or_insert(0) += 1;
        }
    }
    // Single-line input is handled above: only repetition across the text
    // marks garbage. Require at least two occurrences so a normal one-line
    // sentence is never misclassified.
    if let Some((line, count)) = line_counts
        .iter()
        .filter(|(_, count)| **count >= 2)
        .max_by_key(|(_, count)| *count)
    {
        if line.len() * count * 2 > text.len() {
            return true;
        }
    }

    false
}

fn extract_pdf_with_lopdf(path: &Path) -> Result<String> {
    let doc =
        Document::load(path).with_context(|| format!("lopdf could not load {}", path.display()))?;
    let pages = doc.get_pages();
    if pages.is_empty() {
        anyhow::bail!("PDF contains 0 pages");
    }

    let mut combined = String::new();
    for (&page_num, &page_id) in &pages {
        let builtin = doc.extract_text(&[page_num]).unwrap_or_default();
        let custom = extract_page_custom_text(&doc, page_id);

        if count_alphabetic(&custom) >= count_alphabetic(&builtin) && !custom.trim().is_empty() {
            combined.push_str(&custom);
            combined.push('\n');
        } else if !builtin.trim().is_empty() {
            combined.push_str(&builtin);
            combined.push('\n');
        }
    }

    Ok(combined)
}

fn extract_pdf_text(path: &Path) -> Result<String> {
    // Try pdf-extract first for better word boundary preservation.
    // It does smarter layout analysis than lopdf's raw operator concatenation.
    let path_for_extract = path.to_path_buf();
    let extract_result =
        std::panic::catch_unwind(move || pdf_extract::extract_text(&path_for_extract));

    let pdf_extract_text = match extract_result {
        Ok(Ok(text)) => {
            let normalized = normalize_whitespace(&text);
            let alpha = count_alphabetic(&normalized);
            if alpha >= 32 && !is_garbled_text(&normalized) {
                return Ok(normalized);
            }
            Some(normalized)
        }
        Ok(Err(_)) | Err(_) => None,
    };

    // Fallback to lopdf for cases where pdf-extract fails or returns very little.
    let lopdf_text = extract_pdf_with_lopdf(path).ok().unwrap_or_default();
    let lopdf_alpha = count_alphabetic(&lopdf_text);

    if lopdf_alpha >= 32 && !is_garbled_text(&lopdf_text) {
        return Ok(lopdf_text);
    }

    // If both found very little or produced only extractor garbage, prefer
    // whichever real text has more content; otherwise fall through to OCR.
    let extract_usable = pdf_extract_text
        .as_ref()
        .is_some_and(|text| !is_garbled_text(text));
    let lopdf_usable = !is_garbled_text(&lopdf_text);
    match pdf_extract_text {
        Some(extract) if extract_usable && count_alphabetic(&extract) > lopdf_alpha => Ok(extract),
        _ if lopdf_usable && !lopdf_text.trim().is_empty() => Ok(lopdf_text),
        Some(extract) if extract_usable && !extract.trim().is_empty() => Ok(extract),
        _ => extract_scanned_pdf_text(path).context("PDF has no text layer and OCR failed"),
    }
}

// ---------------------------------------------------------------------------
// Cross-platform Scanned PDF & Image OCR (Windows + ALT Linux + Ubuntu).
// ---------------------------------------------------------------------------

#[cfg(any(feature = "ocr", feature = "windows-ocr"))]
fn configure_background_command(command: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = command;
    }
}

#[cfg(all(any(feature = "ocr", feature = "windows-ocr"), target_os = "windows"))]
fn ocr_pdf_pages_via_winrt(path: &Path) -> Result<Vec<ExtractedPage>> {
    let clean_path = normalize_platform_path(path);
    // Unique page delimiter: protects against a document that literally
    // contains the delimiter text in its page content.
    let delimiter = format!("===DOCSEARCHER-PAGE-{}-{{N}}===", std::process::id());
    let ps_script = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$pdfPath = $env:DOC_SEARCHER_PDF_PATH
$pageMarker = $env:DOC_SEARCHER_PAGE_MARKER
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime]
$null = [Windows.Data.Pdf.PdfDocument, Windows.Data.Pdf, ContentType=WindowsRuntime]
$null = [Windows.Media.Ocr.OcrEngine, Windows.Media.Ocr, ContentType=WindowsRuntime]
$null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics.Imaging, ContentType=WindowsRuntime]
$null = [Windows.Storage.Streams.InMemoryRandomAccessStream, Windows.Storage.Streams, ContentType=WindowsRuntime]

$asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
})[0]

function Await($WinRtTask, $ResultType) {
    $asTask = $asTaskGeneric.MakeGenericMethod($ResultType)
    $netTask = $asTask.Invoke($null, @($WinRtTask))
    $netTask.Wait(-1) | Out-Null
    $netTask.Result
}

$file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($pdfPath)) ([Windows.Storage.StorageFile])
$pdf = Await ([Windows.Data.Pdf.PdfDocument]::LoadFromFileAsync($file)) ([Windows.Data.Pdf.PdfDocument])
$ocr = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
if ($null -eq $ocr) { exit 2 }

$failedPages = 0
for ($i = 0; $i -lt [int]$pdf.PageCount; $i++) {
    try {
        $page = $pdf.GetPage($i)
        $stream = New-Object Windows.Storage.Streams.InMemoryRandomAccessStream
        $op = $page.RenderToStreamAsync($stream)
        $asTaskAction = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
            $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction'
        })[0]
        $netAction = $asTaskAction.Invoke($null, @($op))
        $netAction.Wait(-1) | Out-Null
        $decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
        $bitmap = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
        $res = Await ($ocr.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
        Write-Output ($pageMarker -replace '\{N\}', ($i + 1))
        Write-Output $res.Text
        $stream.Dispose()
        $page.Dispose()
    } catch {
        $failedPages++
        [Console]::Error.WriteLine("Page $($i + 1) failed: $($_.Exception.Message)")
    }
}
if ($failedPages -eq [int]$pdf.PageCount) { exit 3 }
"#;

    // Run via a temporary .ps1 file instead of `-Command`: passing the whole
    // script on the command line makes PowerShell re-parse it as an
    // expression, which breaks the WinRT reflection calls on some systems
    // ("Wait: one or more errors occurred") and is fragile w.r.t. quoting.
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let script_path = std::env::temp_dir().join(format!(
        "document-searcher-winrt-ocr-{}-{timestamp}.ps1",
        std::process::id()
    ));
    fs::write(&script_path, ps_script).with_context(|| {
        format!(
            "Could not write temporary WinRT OCR script {}",
            script_path.display()
        )
    })?;

    let mut command = Command::new("powershell");
    configure_background_command(&mut command);
    let output = command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script_path)
        .env("DOC_SEARCHER_PDF_PATH", &clean_path)
        .env("DOC_SEARCHER_PAGE_MARKER", &delimiter)
        .output()
        .context("Could not start Windows WinRT PDF OCR");

    let _ = fs::remove_file(&script_path);
    let output = output?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout_tail: String = String::from_utf8_lossy(&output.stdout)
            .chars()
            .take(500)
            .collect();
        tracing::warn!(
            path = %path.display(),
            status = %output.status,
            stderr = %stderr.trim(),
            stdout_tail = %stdout_tail,
            "WinRT PDF OCR process failed"
        );
        anyhow::bail!("Windows WinRT PDF OCR exited with {}", output.status);
    }

    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let pages = parse_winrt_page_output(&text, &delimiter);
    if pages.is_empty() {
        anyhow::bail!("Windows WinRT PDF OCR produced empty text");
    }
    Ok(pages)
}

/// Splits the stdout of the WinRT PowerShell OCR script into pages using the
/// unique per-run delimiter (`...-{N}...` with `{N}` replaced by the 1-based
/// page number). Pages whose OCR text is empty or whitespace are skipped.
/// Output that contains no delimiter at all is treated as a single page 1.
#[cfg(all(any(feature = "ocr", feature = "windows-ocr"), target_os = "windows"))]
fn parse_winrt_page_output(output: &str, delimiter_template: &str) -> Vec<ExtractedPage> {
    let (prefix, suffix) = match delimiter_template.split_once("{N}") {
        Some(parts) => parts,
        None => {
            // Defensive: malformed template, treat whole output as page 1.
            let text = normalize_whitespace(output);
            return if text.is_empty() {
                Vec::new()
            } else {
                vec![ExtractedPage { number: 1, text }]
            };
        }
    };

    let mut pages = Vec::new();
    let mut current_number: Option<u32> = None;
    let mut current_text = String::new();

    let flush = |pages: &mut Vec<ExtractedPage>, number: Option<u32>, text: &mut String| {
        if let Some(number) = number {
            let normalized = normalize_whitespace(text);
            if !normalized.is_empty() {
                pages.push(ExtractedPage {
                    number,
                    text: normalized,
                });
            }
        }
        text.clear();
    };

    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            if let Some(num_str) = rest.strip_suffix(suffix) {
                if let Ok(number) = num_str.trim().parse::<u32>() {
                    flush(&mut pages, current_number, &mut current_text);
                    current_number = Some(number);
                    continue;
                }
            }
        }
        current_text.push_str(line);
        current_text.push('\n');
    }
    flush(&mut pages, current_number, &mut current_text);

    pages
}

#[cfg(any(feature = "ocr", feature = "windows-ocr"))]
fn resolve_pdftoppm_binary() -> PathBuf {
    if let Ok(custom) = std::env::var("DOCUMENT_SEARCHER_PDFTOPPM_BIN") {
        let custom_path = PathBuf::from(custom);
        if custom_path.exists() {
            return custom_path;
        }
    }

    #[cfg(target_os = "windows")]
    {
        let mut candidates = vec![
            PathBuf::from(r"C:\Program Files\poppler\Library\bin\pdftoppm.exe"),
            PathBuf::from(r"C:\Program Files\poppler\bin\pdftoppm.exe"),
        ];
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let mut user_poppler = PathBuf::from(local_app_data);
            user_poppler.push("Programs");
            user_poppler.push("poppler");
            user_poppler.push("bin");
            user_poppler.push("pdftoppm.exe");
            candidates.push(user_poppler);
        }
        for candidate in candidates {
            if candidate.is_file() {
                return candidate;
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        for candidate in [
            "/usr/bin/pdftoppm",
            "/usr/local/bin/pdftoppm",
            "/app/bin/pdftoppm",
        ] {
            let path = PathBuf::from(candidate);
            if path.is_file() {
                return path;
            }
        }
    }

    PathBuf::from("pdftoppm")
}

#[cfg(any(feature = "ocr", feature = "windows-ocr"))]
fn resolve_tesseract_binary() -> PathBuf {
    if let Ok(custom) = std::env::var("DOCUMENT_SEARCHER_TESSERACT_BIN") {
        let custom_path = PathBuf::from(custom);
        if custom_path.exists() {
            return custom_path;
        }
    }

    #[cfg(target_os = "windows")]
    {
        let mut candidates = vec![
            PathBuf::from(r"C:\Program Files\Tesseract-OCR\tesseract.exe"),
            PathBuf::from(r"C:\Program Files (x86)\Tesseract-OCR\tesseract.exe"),
        ];
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let mut user_tesseract = PathBuf::from(local_app_data);
            user_tesseract.push("Programs");
            user_tesseract.push("Tesseract-OCR");
            user_tesseract.push("tesseract.exe");
            candidates.push(user_tesseract);
        }
        for candidate in candidates {
            if candidate.is_file() {
                return candidate;
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        for candidate in [
            "/usr/bin/tesseract",
            "/usr/local/bin/tesseract",
            "/app/bin/tesseract",
        ] {
            let path = PathBuf::from(candidate);
            if path.is_file() {
                return path;
            }
        }
    }

    PathBuf::from("tesseract")
}

#[cfg(any(feature = "ocr", feature = "windows-ocr"))]
fn run_tesseract_cli(binary: &Path, image_path: &Path, language: &str) -> Result<String> {
    let mut command = Command::new(binary);
    configure_background_command(&mut command);

    if std::env::var_os("TESSDATA_PREFIX").is_none() {
        if let Some(parent) = binary.parent() {
            let tessdata = parent.join("tessdata");
            if tessdata.is_dir() {
                command.env("TESSDATA_PREFIX", &tessdata);
            }
        }
    }

    let output = command
        .arg(image_path)
        .arg("stdout")
        .args(["-l", language])
        .output()
        .with_context(|| {
            format!(
                "Could not execute Tesseract OCR ({})",
                binary.to_string_lossy()
            )
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!(
            "Tesseract OCR failed ({}): {}",
            output.status,
            stderr.trim()
        );
    }

    String::from_utf8(output.stdout).context("Tesseract OCR output is not valid UTF-8")
}

#[cfg(any(feature = "ocr", feature = "windows-ocr"))]
fn extract_image_text(path: &Path) -> Result<String> {
    let binary = resolve_tesseract_binary();
    let clean_path = normalize_platform_path(path);
    let language_env = std::env::var("DOCUMENT_SEARCHER_OCR_LANG").ok();
    let language = language_env.as_deref().unwrap_or("eng+rus");

    let raw = match run_tesseract_cli(&binary, &clean_path, language) {
        Ok(text) => text,
        Err(first_error) if language_env.is_none() => {
            if let Ok(rus_text) = run_tesseract_cli(&binary, &clean_path, "rus") {
                rus_text
            } else {
                run_tesseract_cli(&binary, &clean_path, "eng").or(Err(first_error))?
            }
        }
        Err(error) => return Err(error),
    };
    Ok(normalize_whitespace(&raw))
}

#[cfg(not(any(feature = "ocr", feature = "windows-ocr")))]
fn extract_image_text(_path: &Path) -> Result<String> {
    anyhow::bail!("OCR is disabled in this build")
}

#[cfg(any(feature = "ocr", feature = "windows-ocr"))]
fn extract_scanned_pdf_text(path: &Path) -> Result<String> {
    let pages = extract_scanned_pdf_text_with_pages(path)?;
    let mut combined = String::new();
    for page in pages {
        combined.push_str(&page.text);
        combined.push('\n');
    }
    if combined.trim().is_empty() {
        anyhow::bail!("OCR produced no text for scanned PDF");
    }
    Ok(combined)
}

/// OCR a scanned PDF page-by-page, preserving page numbers.
///
/// Renders each page to PNG via `pdftoppm` (page-NN.png naming), then runs
/// `tesseract` on each image. The page number is parsed from the filename,
/// giving exact page-to-text mapping for "Стр. N" display and deep links.
/// On Windows, if tesseract/pdftoppm are unavailable, falls back to the
/// Windows WinRT OCR engine (single consolidated page).
#[cfg(any(feature = "ocr", feature = "windows-ocr"))]
fn extract_scanned_pdf_text_with_pages(path: &Path) -> Result<Vec<ExtractedPage>> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "document-searcher-pdf-{}-{timestamp}",
        std::process::id()
    ));
    fs::create_dir(&directory).with_context(|| {
        format!(
            "Could not create temporary PDF rendering directory {}",
            directory.display()
        )
    })?;

    let pdftoppm_result: Result<Vec<ExtractedPage>> = (|| {
        let prefix = directory.join("page");
        let clean_path = normalize_platform_path(path);
        let pdftoppm_bin = resolve_pdftoppm_binary();
        let mut command = Command::new(&pdftoppm_bin);
        configure_background_command(&mut command);
        let output = command
            .args(["-png", "-r", "200"])
            .arg(&clean_path)
            .arg(&prefix)
            .output()
            .with_context(|| {
                format!(
                    "Could not run pdftoppm ({}) for scanned PDF OCR",
                    pdftoppm_bin.to_string_lossy()
                )
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!(
                "pdftoppm failed with status {}: {}",
                output.status,
                stderr.trim()
            );
        }

        // pdftoppm names pages page-1.png, page-2.png, ... (or page-01.png
        // when the total has ≥10 pages). Parse the page number from the
        // filename stem after the last '-'.
        let mut page_files: Vec<(u32, PathBuf)> = fs::read_dir(&directory)
            .context("Could not list rendered PDF pages")?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|page| page.extension().is_some_and(|extension| extension == "png"))
            .filter_map(|page| {
                let stem = page.file_stem()?.to_str()?;
                let num_str = stem.rsplit('-').next()?;
                let num: u32 = num_str.parse().ok()?;
                Some((num, page))
            })
            .collect();
        page_files.sort_by_key(|(num, _)| *num);
        if page_files.is_empty() {
            anyhow::bail!("pdftoppm produced no PDF pages");
        }

        let mut extracted_pages = Vec::with_capacity(page_files.len());
        for (page_num, image_path) in page_files {
            match extract_image_text(&image_path) {
                Ok(text) if !text.trim().is_empty() => {
                    extracted_pages.push(ExtractedPage {
                        number: page_num,
                        text,
                    });
                }
                Ok(_) => {} // skip empty pages (e.g. blank separators)
                Err(error) => {
                    tracing::warn!(
                        page = page_num,
                        error = %error,
                        "OCR failed for a single page, skipping it"
                    );
                }
            }
        }
        if extracted_pages.is_empty() {
            anyhow::bail!("OCR produced no text for any page of the scanned PDF");
        }
        Ok(extracted_pages)
    })();

    let _ = fs::remove_dir_all(&directory);

    if let Ok(pages) = pdftoppm_result {
        return Ok(pages);
    }

    // Windows WinRT fallback: OCRs every page and reports real page numbers.
    #[cfg(target_os = "windows")]
    {
        if let Ok(winrt_pages) = ocr_pdf_pages_via_winrt(path) {
            return Ok(winrt_pages);
        }
    }

    pdftoppm_result
}

#[cfg(not(any(feature = "ocr", feature = "windows-ocr")))]
fn extract_scanned_pdf_text(path: &Path) -> Result<String> {
    let _ = path;
    anyhow::bail!("PDF has no text layer; scanned-PDF OCR requires the ocr feature and pdftoppm")
}

#[cfg(not(any(feature = "ocr", feature = "windows-ocr")))]
fn extract_scanned_pdf_text_with_pages(path: &Path) -> Result<Vec<ExtractedPage>> {
    let _ = path;
    anyhow::bail!("PDF has no text layer; scanned-PDF OCR requires the ocr feature and pdftoppm")
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::content::Operation;
    use lopdf::Stream;
    use std::io::Write;
    use tempfile::NamedTempFile;

    enum FixturePage<'a> {
        Text(&'a str),
        ImageOnly,
    }

    fn pdf_name(value: &str) -> Object {
        Object::Name(value.as_bytes().to_vec())
    }

    fn create_pdf_fixture(pages: &[FixturePage<'_>]) -> anyhow::Result<NamedTempFile> {
        let mut document = Document::with_version("1.4");
        let pages_id = document.new_object_id();
        let font_id = document.add_object({
            let mut font = Dictionary::new();
            font.set("Type", pdf_name("Font"));
            font.set("Subtype", pdf_name("Type1"));
            font.set("BaseFont", pdf_name("Helvetica"));
            font
        });
        let mut page_ids = Vec::with_capacity(pages.len());

        for page in pages {
            let (content_id, image_id) = match page {
                FixturePage::Text(text) => {
                    let content = Content {
                        operations: vec![
                            Operation::new("BT", Vec::new()),
                            Operation::new("Tf", vec![pdf_name("F1"), Object::Integer(12)]),
                            Operation::new("Td", vec![Object::Integer(72), Object::Integer(720)]),
                            Operation::new("Tj", vec![Object::string_literal(*text)]),
                            Operation::new("ET", Vec::new()),
                        ],
                    };
                    let content_id =
                        document.add_object(Stream::new(Dictionary::new(), content.encode()?));
                    (content_id, None)
                }
                FixturePage::ImageOnly => {
                    let image_id = document.add_object({
                        let mut image = Dictionary::new();
                        image.set("Type", pdf_name("XObject"));
                        image.set("Subtype", pdf_name("Image"));
                        image.set("Width", Object::Integer(1));
                        image.set("Height", Object::Integer(1));
                        image.set("ColorSpace", pdf_name("DeviceGray"));
                        image.set("BitsPerComponent", Object::Integer(8));
                        Stream::new(image, vec![0xFF])
                    });
                    let content_id = document
                        .add_object(Stream::new(Dictionary::new(), b"q /Im1 Do Q".to_vec()));
                    (content_id, Some(image_id))
                }
            };

            let mut fonts = Dictionary::new();
            fonts.set("F1", Object::Reference(font_id));
            let mut resources = Dictionary::new();
            resources.set("Font", Object::Dictionary(fonts));
            if let Some(image_id) = image_id {
                let mut xobjects = Dictionary::new();
                xobjects.set("Im1", Object::Reference(image_id));
                resources.set("XObject", Object::Dictionary(xobjects));
            }

            let mut page_dict = Dictionary::new();
            page_dict.set("Type", pdf_name("Page"));
            page_dict.set("Parent", Object::Reference(pages_id));
            page_dict.set("Resources", Object::Dictionary(resources));
            page_dict.set(
                "MediaBox",
                Object::Array(vec![
                    Object::Integer(0),
                    Object::Integer(0),
                    Object::Integer(595),
                    Object::Integer(842),
                ]),
            );
            page_dict.set("Contents", Object::Reference(content_id));
            page_ids.push(document.add_object(page_dict));
        }

        let mut pages_dict = Dictionary::new();
        pages_dict.set("Type", pdf_name("Pages"));
        pages_dict.set(
            "Kids",
            Object::Array(page_ids.iter().copied().map(Object::Reference).collect()),
        );
        pages_dict.set("Count", Object::Integer(page_ids.len() as i64));
        document
            .objects
            .insert(pages_id, Object::Dictionary(pages_dict));

        let mut catalog = Dictionary::new();
        catalog.set("Type", pdf_name("Catalog"));
        catalog.set("Pages", Object::Reference(pages_id));
        let catalog_id = document.add_object(catalog);
        document.trailer.set("Root", Object::Reference(catalog_id));
        document.compress();

        let file = NamedTempFile::with_suffix(".pdf")?;
        document.save(file.path())?;
        Ok(file)
    }

    #[test]
    fn extracts_text_and_page_number_from_synthetic_pdf() -> anyhow::Result<()> {
        let file =
            create_pdf_fixture(&[FixturePage::Text("Synthetic PDF text layer for extraction")])?;

        let pages = extract_text_with_pages(file.path())?;

        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].number, 1);
        assert!(pages[0].text.contains("Synthetic PDF text layer"));
        Ok(())
    }

    #[test]
    fn mixed_pdf_preserves_text_pages_and_page_numbers() -> anyhow::Result<()> {
        let file = create_pdf_fixture(&[
            FixturePage::Text("First synthetic page has searchable text"),
            FixturePage::ImageOnly,
            FixturePage::Text("Third synthetic page has searchable text"),
        ])?;

        let pages = extract_text_with_pages(file.path())?;

        assert_eq!(
            pages.iter().map(|page| page.number).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert!(pages[0].text.contains("First synthetic page"));
        assert!(pages[2].text.contains("Third synthetic page"));
        Ok(())
    }

    #[cfg(not(any(feature = "ocr", feature = "windows-ocr")))]
    #[test]
    fn image_only_pdf_reports_honest_error_without_ocr() -> anyhow::Result<()> {
        let file = create_pdf_fixture(&[FixturePage::ImageOnly])?;

        let error = extract_text_with_pages(file.path())
            .expect_err("image-only PDF without OCR must fail honestly");

        assert!(error.to_string().contains("no text layer"));
        Ok(())
    }

    #[cfg(not(any(feature = "ocr", feature = "windows-ocr")))]
    #[test]
    fn page_ocr_stub_returns_no_pages_without_ocr_feature() -> anyhow::Result<()> {
        let pages = ocr_specific_pages(Path::new("unused.pdf"), &[1])?;
        assert!(pages.is_empty());
        Ok(())
    }

    #[test]
    fn extracts_utf8_plain_text() {
        let mut file = NamedTempFile::with_suffix(".txt").unwrap();
        writeln!(file, "Привет, searchable world!").unwrap();

        let text = extract_text(file.path()).unwrap();
        assert!(text.contains("Привет, searchable world!"));
    }

    #[test]
    fn extracts_cp1251_plain_text_from_disk() {
        // Reproduces the user's failing case: a Russian work-log `.txt` saved
        // in Windows-1251 (CP1251) on Russian Windows, which `fs::read_to_string`
        // rejected with "stream did not contain valid UTF-8". The pipeline must
        // now decode it and make it searchable.
        let mut file = NamedTempFile::with_suffix(".txt").unwrap();
        // "Отчёт по работе" in CP1251.
        let cp1251: &[u8] = &[
            0xCE, 0xF2, 0xF7, 0xB8, 0xF2, 0x20, 0xEF, 0xEE, 0x20, 0xF0, 0xE0, 0xE1, 0xEE, 0xF2,
            0xE5,
        ];
        file.write_all(cp1251).unwrap();
        file.flush().unwrap();

        let text = extract_text(file.path()).expect("CP1251 text must extract, not bail");
        assert!(
            text.contains("Отчёт"),
            "decoded text should contain 'Отчёт', got: {text:?}"
        );
        assert!(text.contains("работе"), "decoded: {text:?}");
    }

    #[test]
    fn rejects_unsupported_extensions() {
        let file = NamedTempFile::with_suffix(".odt").unwrap();
        assert!(extract_text(file.path()).is_err());
    }

    #[test]
    fn decodes_cp1251_cyrillic_text() {
        // "Привет, мир!" encoded in Windows-1251 (CP1251) — the legacy
        // encoding that Russian Windows still writes `.txt` files in.
        let cp1251: &[u8] = &[
            0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2, 0x2C, 0x20, 0xEC, 0xE8, 0xF0, 0x21,
        ];
        let text = decode_text_bytes(cp1251);
        assert!(text.contains("Привет"), "decoded: {text:?}");
        assert!(text.contains("мир"), "decoded: {text:?}");
    }

    #[test]
    fn decodes_utf16le_with_bom() {
        // "Hello, мир!" as UTF-16LE with a BOM, like Notepad writes it.
        let bytes: &[u8] = &[
            0xFF, 0xFE, // BOM: UTF-16LE
            b'H', 0x00, b'e', 0x00, b'l', 0x00, b'l', 0x00, b'o', 0x00, b',', 0x00, b' ', 0x00,
            0x3C, 0x04, // м
            0x38, 0x04, // и
            0x40, 0x04, // р
            b'!', 0x00,
        ];
        let text = decode_text_bytes(bytes);
        assert_eq!(text, "Hello, мир!");
    }

    #[test]
    fn decodes_bomless_utf16le_ascii() {
        // BOM-less UTF-16LE of ASCII text — must NOT decode as a NUL-laden
        // UTF-8 string. The detector/NUL-guard should route it to UTF-16.
        let bytes: &[u8] = &[b'H', 0x00, b'e', 0x00, b'l', 0x00, b'l', 0x00, b'o', 0x00];
        let text = decode_text_bytes(bytes);
        assert_eq!(text.trim_matches('\0'), "Hello");
        assert!(!text.contains("Hello\0"), "should not keep NULs: {text:?}");
    }

    #[test]
    fn plain_text_never_bails_on_encoding() {
        // Even a stream of pure garbage bytes must decode (lossily) to a
        // String, never an error — only IO failures can error.
        let text = decode_text_bytes(&[0xFF, 0xFE, 0xFD, 0xFC, 0x00, 0x80]);
        // The leading FF FE is a UTF-16LE BOM; the rest is one odd byte,
        // decoded lossily. We only assert it did not panic / bail.
        let _ = text;
    }

    #[test]
    fn normalizes_windows_verbatim_and_unc_paths() {
        assert_eq!(
            normalize_platform_path(Path::new(r"\\?\C:\Users\Admin\Documents\report.pdf")),
            PathBuf::from(r"C:\Users\Admin\Documents\report.pdf")
        );
        assert_eq!(
            normalize_platform_path(Path::new(r"\\?\UNC\fileserver\shared\doc.docx")),
            PathBuf::from(r"\\fileserver\shared\doc.docx")
        );
        assert_eq!(
            normalize_platform_path(Path::new("/home/documents/sample.txt")),
            PathBuf::from("/home/documents/sample.txt")
        );
    }

    #[test]
    fn decodes_cyrillic_uni_and_afii_glyph_names() {
        assert_eq!(decode_glyph_name("uni041B"), Some('Л'));
        assert_eq!(decode_glyph_name("uni044F"), Some('я'));
        assert_eq!(decode_glyph_name("afii10017"), Some('А'));
        assert_eq!(decode_glyph_name("afii10065"), Some('а'));
        assert_eq!(decode_glyph_name("guillemotleft.cap"), Some('«'));
        assert_eq!(decode_glyph_name("hyphen.cap"), Some('-'));
    }

    #[test]
    fn garbled_detector_flags_identity_h_marker_soup() {
        let garbage = "?Identity-H Unimplemented? ".repeat(40);
        assert!(is_garbled_text(&garbage));
        assert!(is_garbled_text(&format!("3 \n{garbage}")));
    }

    #[test]
    fn garbled_detector_flags_single_repeated_line() {
        let garbage = "ABCDEFGHIJABCDEFGHIJ\n".repeat(30);
        assert!(is_garbled_text(&garbage));
    }

    #[test]
    fn garbled_detector_accepts_real_text() {
        assert!(!is_garbled_text(
            "Обычный русский текст про химию и физику."
        ));
        assert!(!is_garbled_text(
            "Regular English prose with several distinct words and lines.\nSecond line here."
        ));
        assert!(!is_garbled_text(""));
        assert!(!is_garbled_text("   "));
        // A short repeated token inside otherwise normal text is fine.
        assert!(!is_garbled_text(
            "ха ха ха, смеялся он долго, а потом перестал"
        ));
    }

    #[cfg(all(any(feature = "ocr", feature = "windows-ocr"), target_os = "windows"))]
    #[test]
    fn winrt_output_parses_pages_by_delimiter() {
        let template = "===MARK-{N}===";
        let output =
            "===MARK-1===\nПервая страница\n===MARK-2===\n\n===MARK-3===\nThird page text\n";
        let pages = parse_winrt_page_output(output, template);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].number, 1);
        assert!(pages[0].text.contains("Первая страница"));
        assert_eq!(pages[1].number, 3);
        assert!(pages[1].text.contains("Third page text"));
    }

    #[cfg(all(any(feature = "ocr", feature = "windows-ocr"), target_os = "windows"))]
    #[test]
    fn winrt_output_without_delimiters_becomes_page_one() {
        let pages = parse_winrt_page_output("just some ocr text", "===MARK-{N}===");
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].number, 1);
        assert_eq!(pages[0].text, "just some ocr text");
        assert!(parse_winrt_page_output("   ", "===MARK-{N}===").is_empty());
    }
}
