//! Text ingestion.
//!
//! Each ingester turns a source file into a stream of
//! (book_ord, chapter, verse, text) rows; `run` writes them in one
//! transaction and rebuilds nothing (FTS is trigger-maintained).

pub mod chapters_json;
pub mod osis;
pub mod usfx;

use anyhow::Result;
use rusqlite::params;
use std::path::Path;

use crate::store::Store;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// `[{abbrev, chapters: [[verse, ...], ...]}, ...]` in canonical 66-book
    /// order (thiagobodruk/bible style).
    ChaptersJson,
    /// USFX XML (eBible.org / seven1m/open-bibles style).
    Usfx,
    /// OSIS XML (SWORD ecosystem).
    Osis,
}

impl std::str::FromStr for Format {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "chapters-json" | "json" => Ok(Format::ChaptersJson),
            "usfx" => Ok(Format::Usfx),
            "osis" => Ok(Format::Osis),
            other => anyhow::bail!(
                "unknown format '{}' (expected 'chapters-json', 'usfx', or 'osis')",
                other
            ),
        }
    }
}

#[derive(Debug)]
pub struct VerseIn {
    pub book: u32,
    pub chapter: u32,
    pub verse: u32,
    pub text: String,
}

pub fn run(
    store: &mut Store,
    format: Format,
    path: &Path,
    code: &str,
    name: &str,
    license: Option<&str>,
) -> Result<usize> {
    let verses = match format {
        Format::ChaptersJson => chapters_json::parse(path)?,
        Format::Usfx => usfx::parse(path)?,
        Format::Osis => osis::parse(path)?,
    };
    let translation_id = store.upsert_translation(code, name, license)?;

    let tx = store.conn.transaction()?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO verses (translation_id, book, chapter, verse, text)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (translation_id, book, chapter, verse)
             DO UPDATE SET text = excluded.text",
        )?;
        for v in &verses {
            stmt.execute(params![translation_id, v.book, v.chapter, v.verse, v.text])?;
        }
    }
    tx.commit()?;
    Ok(verses.len())
}

/// Collapse internal whitespace runs and trim.
pub(crate) fn tidy(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
            }
            last_space = true;
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}
