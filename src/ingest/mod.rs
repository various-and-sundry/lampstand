//! Text ingestion.
//!
//! Each ingester turns source files into verses and (for tagged texts)
//! word tokens; `run` writes them in one transaction. FTS is maintained by
//! triggers; tokens for a translation are replaced wholesale on re-ingest.

pub mod chapters_json;
pub mod lexicon;
pub mod osis;
pub mod stepbible;
pub mod usfx;

use anyhow::Result;
use rusqlite::params;
use std::path::PathBuf;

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
    /// STEPBible TAGNT (tagged Greek NT) — fills tokens too.
    Tagnt,
    /// STEPBible TAHOT (tagged Hebrew OT) — fills tokens too.
    Tahot,
}

impl std::str::FromStr for Format {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "chapters-json" | "json" => Ok(Format::ChaptersJson),
            "usfx" => Ok(Format::Usfx),
            "osis" => Ok(Format::Osis),
            "tagnt" => Ok(Format::Tagnt),
            "tahot" => Ok(Format::Tahot),
            other => anyhow::bail!(
                "unknown format '{}' (expected 'chapters-json', 'usfx', 'osis', 'tagnt', or 'tahot')",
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

#[derive(Debug)]
pub struct TokenIn {
    pub book: u32,
    pub chapter: u32,
    pub verse: u32,
    pub position: u32,
    pub surface: String,
    pub strongs: Option<String>,
    pub lemma: Option<String>,
    pub morph: Option<String>,
    pub translit: Option<String>,
    pub gloss: Option<String>,
}

#[derive(Debug, Default)]
pub struct Parsed {
    pub verses: Vec<VerseIn>,
    pub tokens: Vec<TokenIn>,
}

/// Ingest one translation from one or more source files.
/// Returns (verse count, token count).
pub fn run(
    store: &mut Store,
    format: Format,
    paths: &[PathBuf],
    code: &str,
    name: &str,
    license: Option<&str>,
) -> Result<(usize, usize)> {
    let parsed = match format {
        Format::Tagnt => stepbible::parse(paths, stepbible::Lang::Greek)?,
        Format::Tahot => stepbible::parse(paths, stepbible::Lang::Hebrew)?,
        _ => {
            let mut all = Parsed::default();
            for p in paths {
                let verses = match format {
                    Format::ChaptersJson => chapters_json::parse(p)?,
                    Format::Usfx => usfx::parse(p)?,
                    Format::Osis => osis::parse(p)?,
                    Format::Tagnt | Format::Tahot => unreachable!(),
                };
                all.verses.extend(verses);
            }
            all
        }
    };

    let translation_id = store.upsert_translation(code, name, license)?;

    let tx = store.conn.transaction()?;
    {
        let mut vstmt = tx.prepare(
            "INSERT INTO verses (translation_id, book, chapter, verse, text)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (translation_id, book, chapter, verse)
             DO UPDATE SET text = excluded.text",
        )?;
        for v in &parsed.verses {
            vstmt.execute(params![translation_id, v.book, v.chapter, v.verse, v.text])?;
        }

        if !parsed.tokens.is_empty() {
            tx.execute(
                "DELETE FROM tokens WHERE translation_id = ?1",
                params![translation_id],
            )?;
            let mut tstmt = tx.prepare(
                "INSERT INTO tokens (translation_id, book, chapter, verse, position,
                                     surface, strongs, lemma, morph, translit, gloss)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?;
            for t in &parsed.tokens {
                tstmt.execute(params![
                    translation_id,
                    t.book,
                    t.chapter,
                    t.verse,
                    t.position,
                    t.surface,
                    t.strongs,
                    t.lemma,
                    t.morph,
                    t.translit,
                    t.gloss
                ])?;
            }
        }
    }
    tx.commit()?;
    Ok((parsed.verses.len(), parsed.tokens.len()))
}

/// Ingest lexicon files (TBESG/TBESH) into the lexicon table.
pub fn run_lexicon(store: &Store, paths: &[PathBuf]) -> Result<usize> {
    let entries = lexicon::parse(paths)?;
    for e in &entries {
        store.lexicon_upsert(e)?;
    }
    Ok(entries.len())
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
