//! `chapters-json` ingester.
//!
//! Format (thiagobodruk/bible): a JSON array of exactly 66 books in
//! canonical Protestant order, each `{ "abbrev": ..., "chapters": [[verse
//! strings]] }`. Book identity comes from position, not from the abbrevs
//! (which are non-standard in the wild).
//!
//! The KJV file in this format wraps translator-supplied words in braces
//! (`the earth was {without form}`); we unwrap them, keeping the words.
//! When word-level markup matters (phase 4+), a tagged source will be used
//! instead.

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::path::Path;

use super::{tidy, VerseIn};

#[derive(Deserialize)]
struct BookJson {
    #[allow(dead_code)]
    abbrev: String,
    chapters: Vec<Vec<String>>,
}

pub fn parse(path: &Path) -> Result<Vec<VerseIn>> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("reading {}", path.display()))?;
    let raw = raw.trim_start_matches('\u{feff}'); // BOM
    let books: Vec<BookJson> =
        serde_json::from_str(raw).context("parsing chapters-json")?;
    if books.len() != 66 {
        bail!(
            "expected 66 books in canonical order, found {} — refusing to guess the mapping",
            books.len()
        );
    }

    let mut out = Vec::with_capacity(31_102);
    for (i, book) in books.iter().enumerate() {
        let ord = (i + 1) as u32;
        for (ci, chapter) in book.chapters.iter().enumerate() {
            for (vi, text) in chapter.iter().enumerate() {
                let text = tidy(&text.replace(['{', '}'], ""));
                if text.is_empty() {
                    continue;
                }
                out.push(VerseIn {
                    book: ord,
                    chapter: (ci + 1) as u32,
                    verse: (vi + 1) as u32,
                    text,
                });
            }
        }
    }
    Ok(out)
}
