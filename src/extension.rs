//! The browser extension, served by the app itself.
//!
//! The files live in the repo under `extension/`. They are compiled into the binary and handed out
//! as one zip from the local server, so the download always matches the app that is installed and
//! works with no network at all. Installing it is still the browser's own "Load unpacked" step:
//! unpacked extensions need no store review and no developer account.

use std::io::{Cursor, Write};

/// name on disk, contents. `manifest.json` must be at the top of the zip, not in a folder.
const FILES: &[(&str, &str)] = &[
    ("manifest.json", include_str!("../extension/manifest.json")),
    ("background.js", include_str!("../extension/background.js")),
    ("options.html", include_str!("../extension/options.html")),
    ("options.js", include_str!("../extension/options.js")),
    ("README.md", include_str!("../extension/README.md")),
];

/// The extension as a zip. Plain stored files: they are a few kilobytes and this keeps the
/// archive readable with any tool.
pub fn zip() -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, body) in FILES {
        if w.start_file(*name, opts).is_err() {
            return Vec::new();
        }
        if w.write_all(body.as_bytes()).is_err() {
            return Vec::new();
        }
    }
    match w.finish() {
        Ok(c) => c.into_inner(),
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn the_zip_holds_the_extension_files() {
        let bytes = zip();
        assert!(!bytes.is_empty(), "the zip was not built");
        let mut a = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let names: Vec<String> = (0..a.len()).map(|i| a.by_index(i).unwrap().name().to_string()).collect();
        assert!(names.contains(&"manifest.json".to_string()), "{:?}", names);
        assert!(names.contains(&"background.js".to_string()), "{:?}", names);
        let mut m = String::new();
        a.by_name("manifest.json").unwrap().read_to_string(&mut m).unwrap();
        // The browser refuses an extension whose manifest is not the real one.
        assert!(m.contains("\"manifest_version\": 3"));
        assert!(m.contains("Universal Wrapped"));
    }
}
