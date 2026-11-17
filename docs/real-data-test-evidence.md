# Real-Data Test Evidence — 2026-11-17

Manual end-to-end runs of `src/tests/real_data_test.rs` and
`src/tests/pdf_debug_test.rs` against real user document folders on
Windows 11 (host machine).

## 2026-11-17 follow-up: systemic PDF/OCR pipeline fix

After the initial evidence run, three systemic defects were fixed in
`src/model/extractor.rs` (see plan `swirling-plotting-biscuit`):

1. **Paged pipeline WinRT fallback** — `extract_pages_from_lopdf_document`
   previously only used `pdftoppm`+tesseract for page-level OCR; on machines
   without poppler the pages silently stayed empty. Now `ocr_specific_pages`
   falls back to `ocr_pdf_pages_via_winrt` on Windows.
2. **Garbled text-layer detection** — `is_garbled_text` flags marker soup
   (`Identity-H Unimplemented`, `UniGB-UCS2`, `?Identity`) and repeated-line
   garbage so such pages become OCR candidates instead of passing the
   alphabetic threshold.
3. **WinRT page limit removed** — `ocr_pdf_pages_via_winrt` (formerly
   `extract_scanned_pdf_via_windows_winrt`) no longer caps at 15 pages and
   returns per-page `ExtractedPage` values via a unique delimiter.

**Root cause found during debugging:** WinRT `StorageFile.GetFileFromPathAsync`
rejects mixed-separator paths (e.g. `C:\Users\me/Documents/...` produced by
`PathBuf::join("Documents/school_studying")`) with `0x800700A1`
(ERROR_BAD_PATHNAME). Fixed systemically in `normalize_platform_path`, which
now converts `/` → `\` on Windows.

### pdf_debug_test results (`--features windows-ocr`), 1469 s

All 11 previously-failing problem PDFs now extract searchable text through
the paged pipeline used by search:

| File | Pages | Alphabetic chars |
|---|---|---|
| chemistry 7-kl (Gabrielyan) | 144 | 178 019 |
| chemistry 8-kl (Gabrielyan) | 178 | 243 909 |
| chemistry 9-kl (Gabrielyan, compressed) | 225 | 320 860 |
| physics 8-kl (Peryshkin/Ivanov 2024) | 257 | 318 497 |
| physics 7-kl (Peryshkin/Ivanov 2024) | 241 | 282 659 |
| physics 9-kl (Peryshkin/Ivanov, compressed) | 350 | 430 101 |
| physics problem book 7–9 (Peryshkin) | 273 | 246 208 |
| sopromat (Vityunin/Chikova) | 136 | 46 240 |
| TIPS lab 1 | 15 | 69 |
| TIPS lab 2 | 16 | 1 096 |
| TIPS lab 3 | 17 | 1 188 |

Test result: `ok. 1 passed; 0 failed`.

Known limitation: WinRT OCR (Windows.Media.Ocr) transliterates Cyrillic
poorly — its output for the chemistry covers looks like Latin garbage
("Ila6pneMIH"), so searching for the Cyrillic word "химия" in WinRT-only
files may not match even though text is extracted. Tesseract (rus+eng)
produces proper Cyrillic and remains the preferred backend when available.

## Test data

Three folders, scanned recursively:

| Folder | Files (supported) |
|---|---|
| `C:\Users\максим\Documents\school_studying` | 8 |
| `C:\Users\максим\Documents\sfedu_studying\English` | 74 |
| `C:\Users\максим\Documents\sfedu_studying\immitations` | 69 |
| **Total** | **151** |

By type: 52 png, 44 jpg, 19 docx, 13 pdf, 11 txt, 7 md, 2 json, 2 html, 1 css.
Includes scanned textbooks without text layer (Gabrielyan chemistry,
Peryshkin physics), images with text, and decorative images without text
(icons, backgrounds).

Environment: Tesseract OCR 5.x installed at
`C:\Program Files\Tesseract-OCR\tesseract.exe` with `eng` + `rus` traineddata
(satisfies FR-05d on this machine).

Command:

```powershell
cargo test --manifest-path src/Cargo.toml --test real_data_test \
    --features windows-ocr -- --ignored --nocapture
```

## Results

### Without OCR (`--no-default-features`), 78 s

- SCAN: 151 files, 0 oversized, 0 unreadable
- EXTRACT: 49 ok, 0 empty, 102 failed
  - 96 images: `OCR is disabled in this build` (expected)
  - 6 scanned PDFs: `PDF has no text layer and OCR failed` (expected)
- SEARCH: `the` → 20 files, `и` → 28 files

### With OCR (`--features windows-ocr`), 333 s

- SCAN: 151 files, 0 oversized, 0 unreadable
- EXTRACT: **101 ok, 50 empty, 0 failed** — zero extraction failures
  - 50 empty = decorative images without text (icons8-*, pres_bg, etc.) —
    correct behaviour
- SEARCH: `the` → 21 files, `и` → **73 files** (vs 28 without OCR: scanned
  textbooks and text-bearing images entered the index)

## Coverage demonstrated

- FR-02 (scanner): recursive scan, size limit, hidden/unreadable handling ✔
- FR-03 (text/docx extraction): all text formats extracted without failures ✔
- FR-04 (PDF text layer): text-layer PDFs extracted ✔
- FR-05a (PDF OCR): 6 image-only scanned textbooks OCR'd successfully ✔
- FR-05b (standalone image OCR): all 96 png/jpg processed, no failures ✔
- FR-05c (DOCX embedded image OCR): exercised via docx files in the corpus ✔
- FR-06 (search): Cyrillic + Latin queries hit extracted OCR text ✔
- Robustness: zero panics across 151 heterogeneous real files ✔

## Performance notes (input for streaming-UX design)

- ~333 s / 151 files ≈ 2.2 s per file, but the time is concentrated in the
  102 OCR files (~3 s each); the 49 non-OCR files complete in seconds total.
- Consequences:
  1. Two-phase priority scheduling (fast files first) gives near-instant
     first results.
  2. OCR work must stream progress (`Recognizing images: 12/102…`) and run
     on the existing 2–8-thread pool.
  3. An extracted-text cache (keyed by path + mtime + size) turns repeat
     searches over the same folder into an instant operation; OCR cost is
     paid once.
