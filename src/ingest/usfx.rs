//! USFX ingester (eBible.org XML, as mirrored by seven1m/open-bibles).
//!
//! USFX marks verses with *milestones*, not containers:
//!
//! ```xml
//! <book id="GEN"> ... <c id="1"/>
//!   <p><v id="1"/>In the beginning...<f caller="+">footnote</f> ...<ve/>
//!      <v id="2"/>...<ve/></p>
//! ```
//!
//! So this is a small state machine: track current book/chapter, buffer text
//! between `<v/>` and `<ve/>`, and suppress text inside note containers
//! (`f`, `fe`, `x`) — footnotes and cross-references are real elements with
//! text we must not leak into the verse.
//!
//! Books whose id we don't recognize (front matter `FRT`, deuterocanon in
//! some editions) are skipped, verse ids like "17-18" (bridged verses) take
//! the first number.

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

    let mut book: Option<u32> = None;
    let mut chapter: u32 = 0;
    let mut verse: Option<u32> = None;
    let mut text = String::new();
    let mut note_depth: u32 = 0; // inside <f>/<fe>/<x>

    macro_rules! flush {
        () => {
            if let (Some(b), Some(v)) = (book, verse.take()) {
                let t = tidy(&text);
                if !t.is_empty() && chapter > 0 {
                    out.push(VerseIn {
                        book: b,
                        chapter,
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
                b"book" => {
                    flush!();
                    book = attr(&e, "id")?.and_then(|id| books::by_usfm(&id)).map(|b| b.ord);
                    chapter = 0;
                }
                b"f" | b"fe" | b"x" => note_depth += 1,
                _ => {}
            },
            Event::Empty(e) => match e.name().as_ref() {
                b"c" => {
                    flush!();
                    chapter = attr(&e, "id")?
                        .and_then(|id| leading_number(&id))
                        .unwrap_or(0);
                }
                b"v" => {
                    flush!(); // tolerate a missing <ve/>
                    verse = attr(&e, "id")?.and_then(|id| leading_number(&id));
                }
                b"ve" => {
                    flush!();
                }
                // self-closing note (rare but legal)
                b"f" | b"fe" | b"x" => {}
                _ => {}
            },
            Event::End(e) => match e.name().as_ref() {
                b"book" => {
                    flush!();
                    book = None;
                }
                b"f" | b"fe" | b"x" => note_depth = note_depth.saturating_sub(1),
                _ => {}
            },
            Event::Text(t) => {
                if verse.is_some() && note_depth == 0 && book.is_some() {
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

fn attr(e: &quick_xml::events::BytesStart<'_>, name: &str) -> Result<Option<String>> {
    Ok(e.try_get_attribute(name)?
        .map(|a| String::from_utf8_lossy(&a.value).into_owned()))
}

fn leading_number(s: &str) -> Option<u32> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}
