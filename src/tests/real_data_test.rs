//! Manual end-to-end tests against real user documents on the local filesystem.
//!
//! These tests are `#[ignore]` by default because they require specific local
//! folders with real documents. Run them explicitly on a machine that has the
//! data:
//!
//! ```powershell
//! cargo test --test real_data_test -- --ignored --nocapture
//! ```
//!
//! They never fail the suite on extraction problems of individual files —
//! instead they report aggregate statistics and assert only on global
//! invariants (scanner works, no panics, at least some text extracted).

use std::path::{Path, PathBuf};

use document_searcher::model::constants::ALL_EXTENSIONS_WITH_IMAGES;
use document_searcher::model::extractor::extract_text;
use document_searcher::model::scanner::scan_directory_with_extensions;
use document_searcher::model::search::search_files;

fn real_data_folders() -> Vec<PathBuf> {
    let docs = std::env::var("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_default();
    [
        "Documents/school_studying",
        "Documents/sfedu_studying/English",
        "Documents/sfedu_studying/immitations",
    ]
    .iter()
    .map(|suffix| docs.join(suffix))
    .filter(|path| path.is_dir())
    .collect()
}

fn scan_all_folders() -> Vec<document_searcher::model::state::FileEntry> {
    let mut all = Vec::new();
    for folder in real_data_folders() {
        let report = scan_directory_with_extensions(&folder, ALL_EXTENSIONS_WITH_IMAGES)
            .unwrap_or_else(|error| panic!("scanner failed on {}: {error}", folder.display()));
        eprintln!(
            "SCAN {}: {} files ({} oversized, {} unreadable)",
            folder.display(),
            report.files.len(),
            report.oversized_files,
            report.unreadable_entries
        );
        all.extend(report.files);
    }
    all
}

#[test]
#[ignore = "requires local real-document folders"]
fn real_data_scanner_finds_supported_files() {
    let files = scan_all_folders();
    assert!(
        files.len() >= 100,
        "expected at least 100 supported files across real folders, got {}",
        files.len()
    );
    // Relative paths must use forward slashes and never be absolute.
    for file in &files {
        assert!(!file.relative_path.contains('\\'));
        assert!(!Path::new(&file.relative_path).is_absolute());
    }
}

#[test]
#[ignore = "requires local real-document folders"]
fn real_data_extraction_never_panics() {
    let files = scan_all_folders();
    assert!(!files.is_empty(), "no files found in real folders");

    let mut ok = 0usize;
    let mut empty = 0usize;
    let mut failed: Vec<(String, String)> = Vec::new();

    for file in &files {
        // Extraction must never panic — catch any failure as data.
        let result = std::panic::catch_unwind(|| extract_text(&file.absolute_path));
        match result {
            Ok(Ok(text)) if text.trim().is_empty() => empty += 1,
            Ok(Ok(_)) => ok += 1,
            Ok(Err(error)) => failed.push((file.relative_path.clone(), error.to_string())),
            Err(_) => failed.push((file.relative_path.clone(), "PANIC".to_string())),
        }
    }

    eprintln!("EXTRACT: {ok} ok, {empty} empty, {} failed", failed.len());
    for (path, error) in &failed {
        eprintln!("  FAIL {path}: {error}");
    }
    let panics = failed.iter().filter(|(_, e)| e == "PANIC").count();
    assert_eq!(panics, 0, "extraction panicked on {panics} files");
    assert!(
        ok > 0,
        "no file yielded text at all — extraction pipeline is broken"
    );
}

#[test]
#[ignore = "requires local real-document folders"]
fn real_data_search_finds_expected_terms() {
    let files = scan_all_folders();
    // Search operates on text files directly; for binary formats it uses
    // the extraction layer internally, so this exercises the full pipeline.
    for query in ["the", "и"] {
        let results = search_files(&files, query).unwrap_or_default();
        eprintln!("SEARCH '{query}': {} files matched", results.len());
    }
    let results = search_files(&files, "the").unwrap_or_default();
    assert!(
        !results.is_empty(),
        "search for 'the' found nothing in real documents"
    );
}
