//! Diagnostic probe for PDFs that yield no searchable text.
//!
//! Run manually on the machine that has the real documents:
//!
//! ```powershell
//! cargo test --test pdf_debug_test --features windows-ocr -- --ignored --nocapture
//! ```
//!
//! For each problem PDF it reports, at every pipeline stage, where the text
//! is lost: lopdf load, text-layer length, pdf-extract fallback length, OCR
//! outcome, and the final searchable text length.

use std::path::PathBuf;

use document_searcher::model::extractor::{extract_text, extract_text_with_pages};

fn problem_pdfs() -> Vec<PathBuf> {
    let docs = std::env::var("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_default();
    let mut files: Vec<PathBuf> = [
        "Documents/school_studying",
        "Documents/sfedu_studying/theory_of_information_processes/Pervye_laboratornye_raboty_po_TIPS_1",
    ]
    .iter()
    .map(|suffix| docs.join(suffix))
    .filter(|dir| dir.is_dir())
    .flat_map(|dir| {
        walkdir::WalkDir::new(dir)
            .into_iter()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_type().is_file())
            .map(|entry| entry.into_path())
            .filter(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            })
            .collect::<Vec<_>>()
    })
    .collect();
    files.sort();
    files
}

fn count_alphabetic(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphabetic()).count()
}

#[test]
#[ignore = "diagnostic probe for real problem PDFs"]
fn debug_problem_pdfs() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "document_searcher=debug".into()),
        )
        .with_writer(std::io::stderr)
        .try_init();

    let files = problem_pdfs();
    assert!(!files.is_empty(), "no problem PDFs found on this machine");

    for path in &files {
        eprintln!("\n===== {}", path.display());
        let size_mb = std::fs::metadata(path)
            .map(|m| m.len() as f64 / 1_048_576.0)
            .unwrap_or(0.0);
        eprintln!("size: {size_mb:.1} MB");

        // Stage 1: lopdf load + page inventory.
        match lopdf::Document::load(path) {
            Ok(doc) => {
                let pages = doc.get_pages();
                eprintln!("lopdf: loaded, {} pages", pages.len());
                let mut thin = 0usize;
                for (page_num, page_id) in &pages {
                    let text = doc.extract_text(&[*page_num]).unwrap_or_default();
                    let alpha = count_alphabetic(&text);
                    if alpha < 16 {
                        thin += 1;
                    }
                    let _ = page_id;
                }
                eprintln!(
                    "lopdf text layer: {thin}/{} pages below 16-alpha threshold",
                    pages.len()
                );
            }
            Err(error) => {
                eprintln!("lopdf: LOAD FAILED: {error}");
            }
        }

        // Stage 2: pdf-extract fallback.
        let path_copy = path.clone();
        let pe = std::panic::catch_unwind(move || pdf_extract::extract_text(&path_copy))
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or_default();
        eprintln!(
            "pdf-extract: {} chars, {} alphabetic",
            pe.len(),
            count_alphabetic(&pe)
        );

        // Stage 3: full pipeline with pages.
        let mut failures: Vec<String> = Vec::new();
        match extract_text_with_pages(path) {
            Ok(pages) => {
                let total_alpha: usize = pages.iter().map(|p| count_alphabetic(&p.text)).sum();
                eprintln!(
                    "pipeline: {} pages, {} total alphabetic chars",
                    pages.len(),
                    total_alpha
                );
                for page in pages.iter().take(3) {
                    let snippet: String = page.text.chars().take(80).collect();
                    eprintln!("  page {}: {:?}", page.number, snippet);
                }
                // Post-fix invariant: every problem PDF must yield searchable
                // text through the paged pipeline used by the search engine.
                if total_alpha == 0 {
                    failures.push("paged pipeline produced zero alphabetic chars".to_owned());
                }
            }
            Err(error) => {
                eprintln!("pipeline: FAILED: {error}");
                failures.push(format!("paged pipeline failed: {error}"));
            }
        }

        // Stage 4: flat extract_text.
        match extract_text(path) {
            Ok(text) => {
                let has_himiya = text.to_lowercase().contains("химия");
                eprintln!(
                    "extract_text: {} chars, contains 'химия': {has_himiya}",
                    text.len()
                );
            }
            Err(error) => eprintln!("extract_text: FAILED: {error}"),
        }

        assert!(failures.is_empty(), "{}: {failures:?}", path.display());
    }
}
