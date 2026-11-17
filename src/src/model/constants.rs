/// Extensions that the scanner and extractor can process.
pub const ALL_SUPPORTED_EXTENSIONS: &[&str] = &[
    "docx", "pdf", "txt", "md", "rs", "toml", "json", "xml", "html", "css", "js", "ts",
];

/// Image extensions handled via OCR (Tesseract/WinRT).
pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "tiff", "bmp"];

/// All extensions including images (used when explicitly requested).
pub const ALL_EXTENSIONS_WITH_IMAGES: &[&str] = &[
    "docx", "pdf", "txt", "md", "rs", "toml", "json", "xml", "html", "css", "js", "ts", "png",
    "jpg", "jpeg", "tiff", "bmp",
];

/// Extensions handled as decoded plain text rather than a document container.
pub const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "md", "rs", "toml", "json", "xml", "html", "css", "js", "ts",
];

pub const DEFAULT_EXTENSIONS: &[&str] = &["docx", "pdf"];
