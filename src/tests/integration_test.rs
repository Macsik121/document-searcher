//! Integration tests for Document Searcher.
//!
//! These tests verify the full pipeline: scanning -> extraction -> search.

use std::fs;
use tempfile::tempdir;

use document_searcher::model::extractor::{extract_text, extract_text_with_pages};
use document_searcher::model::scanner::scan_directory_with_extensions;
use document_searcher::model::search::search_files;

#[test]
fn test_scanner_finds_docx_and_pdf_by_default() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("report.docx"), "dummy docx").unwrap();
    fs::write(root.path().join("slides.pdf"), "dummy pdf").unwrap();
    fs::write(root.path().join("notes.txt"), "text notes").unwrap();
    fs::write(root.path().join("image.png"), "fake png").unwrap();

    let report = scan_directory_with_extensions(root.path(), &["docx", "pdf"]).unwrap();
    assert_eq!(report.files.len(), 2);
    let paths: Vec<_> = report
        .files
        .iter()
        .map(|f| f.relative_path.as_str())
        .collect();
    assert!(paths.contains(&"report.docx"));
    assert!(paths.contains(&"slides.pdf"));
}

#[test]
fn test_scanner_includes_images_when_requested() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("photo.jpg"), "fake jpg").unwrap();
    fs::write(root.path().join("scan.png"), "fake png").unwrap();
    fs::write(root.path().join("report.docx"), "dummy docx").unwrap();

    let report = scan_directory_with_extensions(root.path(), &["docx", "jpg", "png"]).unwrap();
    assert_eq!(report.files.len(), 3);
}

#[test]
fn test_search_finds_text_in_multiple_files() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("file1.txt"), "The quick brown fox jumps").unwrap();
    fs::write(root.path().join("file2.txt"), "over the lazy dog").unwrap();
    fs::write(root.path().join("file3.txt"), "nothing relevant here").unwrap();

    let report = scan_directory_with_extensions(root.path(), &["txt"]).unwrap();
    let results = search_files(&report.files, "fox").unwrap();

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].file_relative_path, "file1.txt");
    assert!(results[0].occurrences[0].snippet.contains("fox"));
}

#[test]
fn test_search_case_insensitive_cyrillic() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("cyrillic.txt"), "ПРИВЕТ МИР").unwrap();

    let report = scan_directory_with_extensions(root.path(), &["txt"]).unwrap();
    let results = search_files(&report.files, "привет").unwrap();

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].occurrences[0].matched, "ПРИВЕТ");
}

#[test]
fn test_extract_text_from_plain_text_file() {
    let root = tempdir().unwrap();
    let path = root.path().join("test.txt");
    fs::write(&path, "Hello, World!").unwrap();

    let text = extract_text(&path).unwrap();
    assert_eq!(text, "Hello, World!");
}

#[test]
fn test_extract_text_with_pages_for_txt_returns_single_page() {
    let root = tempdir().unwrap();
    let path = root.path().join("test.txt");
    fs::write(&path, "Line 1\nLine 2").unwrap();

    let pages = extract_text_with_pages(&path).unwrap();
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].number, 1);
    assert!(pages[0].text.contains("Line 1"));
    assert!(pages[0].text.contains("Line 2"));
}

#[test]
fn test_empty_query_returns_no_results() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("test.txt"), "content").unwrap();

    let report = scan_directory_with_extensions(root.path(), &["txt"]).unwrap();
    let results = search_files(&report.files, "").unwrap();
    let results2 = search_files(&report.files, "   ").unwrap();

    assert!(results.is_empty());
    assert!(results2.is_empty());
}

#[test]
fn test_unsupported_extension_returns_error() {
    let root = tempdir().unwrap();
    let path = root.path().join("test.xyz");
    fs::write(&path, "content").unwrap();

    let result = extract_text(&path);
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("Unsupported"));
}

#[test]
fn test_scanner_respects_50mb_limit() {
    let root = tempdir().unwrap();
    let large_file = root.path().join("large.pdf");
    let file = fs::File::create(&large_file).unwrap();
    file.set_len(51 * 1024 * 1024).unwrap(); // 51 MB

    let report = scan_directory_with_extensions(root.path(), &["pdf"]).unwrap();
    assert!(report.files.is_empty());
    assert_eq!(report.oversized_files, 1);
}

#[test]
fn test_scanner_skips_hidden_files() {
    let root = tempdir().unwrap();
    fs::create_dir(root.path().join(".hidden")).unwrap();
    fs::write(root.path().join(".hidden/secret.pdf"), "secret").unwrap();
    fs::write(root.path().join("visible.pdf"), "visible").unwrap();

    let report = scan_directory_with_extensions(root.path(), &["pdf"]).unwrap();
    assert_eq!(report.files.len(), 1);
    assert_eq!(report.files[0].relative_path, "visible.pdf");
}

#[cfg(unix)]
#[test]
fn test_scanner_does_not_follow_symlinks() {
    use std::os::unix::fs::symlink;
    let root = tempdir().unwrap();
    let outside = tempdir().unwrap();
    fs::write(outside.path().join("outside.pdf"), "outside").unwrap();
    symlink(outside.path(), root.path().join("linked")).unwrap();

    let report = scan_directory_with_extensions(root.path(), &["pdf"]).unwrap();
    assert!(report.files.is_empty());
}
