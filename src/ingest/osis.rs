//! OSIS ingester (the SWORD ecosystem's native XML format).
//!
//! Handles milestone-style verses:
//!
//! ```xml
//! <verse osisID="Gen.1.1" sID="..."/>In the beginning...<verse eID="..."/>
//! ```
//!
//! and container-style (`<verse osisID="Gen.1.1">text</verse>`), since both
//! are legal. The osisID itself carries book.chapter.verse, so book `<div>`s
//! are not needed. `<note>` content (study/margin notes) is suppressed;
//! `<transChange>` (translator-supplied words) is kept as plain text.
//! osisIDs whose book code we can't resolve (deuterocanon, front matter)
//! are skipped.

use anyhow::{Context, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::path::Path;

use super::{tidy, VerseIn};
use crate::books;

pub fn parse(path: &Path) -> Result<Vec<VerseIn>> {
    let mut reader = Reader::from_file(path)
        .with_context(|| format!("opening {}", path.display()))?;
    reader.trim_text(false);

    let mut out: Vec<VerseIn> = Vec::with_capacity(31_102);
    let mut buf = Vec::new();

    let mut cur: Option<(u32, u32, u32)> = None; // (book, chapter, verse)
    let mut text = String::new();
    let mut note_depth: u32 = 0;
    let mut container_style = false;

    macro_rules! flush {
        () => {
            if let Some((b, c, v)) = cur.take() {
                let t = tidy(&text);
                if !t.is_empty() {
                    out.push(VerseIn {
                        book: b,
                        chapter: c,
                        verse: v,
                        text: t,
                    });
                }
            }
            text.clear();
        };
    }

    loop {
        let ev = reader
            .read_event_into(&mut buf)
            .with_context(|| format!("XML error at byte {}", reader.buffer_position()))?;
        match ev {
            Event::Start(e) => match e.name().as_ref() {
                b"verse" => {
                    if let Some(osis_id) = attr(&e, "osisID")? {
                        flush!();
                        cur = parse_osis_id(&osis_id);
                        // container style: <verse osisID=...>text</verse>,
                        // closed by the End event below
                        container_style = true;
                    }
                }
                b"note" => note_depth += 1,
                _ => {}
            },
            Event::Empty(e) => match e.name().as_ref() {
                b"verse" => {
                    if let Some(osis_id) = attr(&e, "osisID")? {
                        // milestone start: <verse osisID=... sID=.../>
                        flush!();
                        cur = parse_osis_id(&osis_id);
                        container_style = false;
                    } else if attr(&e, "eID")?.is_some() {
                        // milestone end: <verse eID=.../>
                        flush!();
                    }
                }
                // self-closing <note/> carries no text; nothing to suppress
                _ => {}
            },
            Event::End(e) => match e.name().as_ref() {
                b"note" => note_depth = note_depth.saturating_sub(1),
                b"verse" => {
                    if container_style {
                        flush!();
                    }
                }
                _ => {}
            },
            Event::Text(t) => {
                if cur.is_some() && note_depth == 0 {
                    text.push_str(&t.unescape().context("bad entity in text")?);
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    flush!();
    Ok(out)
}

/// "Gen.1.1" -> (book_ord, 1, 1). Multi-verse osisIDs ("Gen.1.1 Gen.1.2")
/// take the first segment.
fn parse_osis_id(id: &str) -> Option<(u32, u32, u32)> {
    let first = id.split_whitespace().next()?;
    let mut parts = first.split('.');
    let book = books::resolve(&parts.next()?.to_lowercase()).ok()?;
    let chapter: u32 = parts.next()?.parse().ok()?;
    let verse: u32 = parts.next()?.parse().ok()?;
    Some((book.ord, chapter, verse))
}

fn attr(e: &quick_xml::events::BytesStart<'_>, name: &str) -> Result<Option<String>> {
    Ok(e.try_get_attribute(name)?
        .map(|a| String::from_utf8_lossy(&a.value).into_owned()))
}
