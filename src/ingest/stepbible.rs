//! STEPBible TAGNT / TAHOT ingester (CC BY 4.0, STEPBible.org).
//!
//! Tab-separated files, one word per line:
//!
//! ```text
//! Mat.1.1#01=NKO ⭾ Βίβλος (Biblos) ⭾ [The] book ⭾ G0976=N-NSF ⭾ βίβλος=book ⭾ ...
//! Gen.1.1#01=L ⭾ בְּ/רֵאשִׁ֖ית ⭾ be./re.Shit ⭾ in/ beginning ⭾ H9003/{H7225G} ⭾ HR/Ncfsa ⭾ .. ⭾ .. ⭾ H7225G ⭾ ...
//! ```
//!
//! `#NN` is the word number within the verse; `=FLAGS` says which editions
//! contain this row (Greek: N=NA28 K=KJV/TR O=other; Hebrew: L=Leningrad,
//! plus Qere/Ketiv variants). Where the same word number appears with
//! different flags we keep the NA28 (Greek) / Leningrad (Hebrew) row,
//! falling back to whatever exists — so KJV-only verses survive.
//!
//! Hebrew words use `/` as a morpheme divider (removed for display) and the
//! Strong's column may carry several codes per word (prefix + stem); all are
//! kept, space-separated, content word first (from the dedicated column).

use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::PathBuf;

use super::{tidy, Parsed, TokenIn, VerseIn};
use crate::books;

#[derive(Clone, Copy, PartialEq)]
pub enum Lang {
    Greek,
    Hebrew,
}

/// Word key: (number, disambiguating suffix) so "#10a" sorts after "#10".
type WordKey = (u32, String);

struct Row {
    flags: String,
    surface: String,
    translit: Option<String>,
    gloss: Option<String>,
    strongs: Option<String>,
    morph: Option<String>,
    lemma: Option<String>,
}

pub fn parse(paths: &[PathBuf], lang: Lang) -> Result<Parsed> {
    // (book, chapter, verse, wordkey) -> best row so far
    let mut words: BTreeMap<(u32, u32, u32, WordKey), Row> = BTreeMap::new();

    for path in paths {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("reading {}", path.display()))?;
        for line in raw.lines() {
            let Some((key, row)) = parse_line(line, lang) else { continue };
            match words.get(&key) {
                Some(old) if rank(&old.flags, lang) >= rank(&row.flags, lang) => {}
                _ => {
                    words.insert(key, row);
                }
            }
        }
    }

    // assemble tokens (positions per verse) and verse text
    let mut tokens: Vec<TokenIn> = Vec::with_capacity(words.len());
    let mut verse_text: BTreeMap<(u32, u32, u32), String> = BTreeMap::new();
    let mut pos = 0u32;
    let mut cur: Option<(u32, u32, u32)> = None;
    for ((b, c, v, _), row) in words {
        if cur != Some((b, c, v)) {
            cur = Some((b, c, v));
            pos = 0;
        }
        pos += 1;
        let t = verse_text.entry((b, c, v)).or_default();
        if !t.is_empty() {
            t.push(' ');
        }
        t.push_str(&row.surface);
        tokens.push(TokenIn {
            book: b,
            chapter: c,
            verse: v,
            position: pos,
            surface: row.surface,
            strongs: row.strongs,
            lemma: row.lemma,
            morph: row.morph,
            translit: row.translit,
            gloss: row.gloss,
        });
    }

    let verses = verse_text
        .into_iter()
        .map(|((book, chapter, verse), text)| VerseIn {
            book,
            chapter,
            verse,
            text: tidy(&text),
        })
        .collect();

    Ok(Parsed { verses, tokens })
}

/// Edition preference: Greek NA28 ('N') > TR/KJV ('K') > anything;
/// Hebrew Leningrad ('L') > anything.
fn rank(flags: &str, lang: Lang) -> u8 {
    match lang {
        Lang::Greek => {
            if flags.contains('N') {
                2
            } else if flags.contains('K') {
                1
            } else {
                0
            }
        }
        Lang::Hebrew => {
            if flags.contains('L') {
                1
            } else {
                0
            }
        }
    }
}

fn parse_line(line: &str, lang: Lang) -> Option<((u32, u32, u32, WordKey), Row)> {
    let cols: Vec<&str> = line.split('\t').collect();
    if cols.len() < 6 {
        return None;
    }
    let (book, chapter, verse, word, flags) = parse_ref(cols[0])?;

    let row = match lang {
        Lang::Greek => {
            // col1 "Βίβλος (Biblos)", col2 gloss, col3 "G0976=N-NSF", col4 "βίβλος=book"
            let (surface, translit) = match cols[1].rsplit_once(" (") {
                Some((s, t)) => (s.trim().to_string(), Some(t.trim_end_matches(')').to_string())),
                None => (cols[1].trim().to_string(), None),
            };
            if surface.is_empty() {
                return None;
            }
            let (strongs, morph) = match cols[3].split_once('=') {
                Some((s, m)) => (
                    Some(s.trim().replace('+', " ")),
                    Some(m.trim().to_string()),
                ),
                None => (none_if_empty(cols[3]), None),
            };
            let lemma = cols[4].split('=').next().map(|s| s.trim().to_string());
            Row {
                flags,
                surface,
                translit,
                gloss: none_if_empty(cols[2]),
                strongs,
                morph,
                lemma: lemma.filter(|l| !l.is_empty()),
            }
        }
        Lang::Hebrew => {
            // col1 Hebrew with '/' morpheme dividers, col2 translit, col3
            // gloss, col4 composite strongs, col5 morph, col8 main strongs
            // '/' divides morphemes, '\\' precedes trailing punctuation
            let surface = cols[1].replace(['/', '\\'], "");
            if surface.trim().is_empty() {
                return None;
            }
            let translit = none_if_empty(&cols[2].replace(['/', '\\'], ""));
            let gloss = none_if_empty(&tidy(&cols[3].replace('/', " ")));
            let main = cols.get(8).map(|s| s.trim()).filter(|s| !s.is_empty());
            let mut codes: Vec<String> = Vec::new();
            if let Some(m) = main {
                // strip any suffix like "_A" used for special cases
                codes.push(m.split('_').next().unwrap_or(m).to_string());
            }
            for code in scan_strongs(cols[4]) {
                if !codes.contains(&code) {
                    codes.push(code);
                }
            }
            Row {
                flags,
                surface: surface.trim().to_string(),
                translit,
                gloss,
                strongs: if codes.is_empty() {
                    None
                } else {
                    Some(codes.join(" "))
                },
                morph: none_if_empty(cols[5]),
                lemma: None,
            }
        }
    };
    Some(((book, chapter, verse, word), row))
}

/// "Gen.1.1#01=L" -> (book_ord, 1, 1, (1, ""), "L")
fn parse_ref(s: &str) -> Option<(u32, u32, u32, WordKey, String)> {
    let (refpart, rest) = s.split_once('#')?;
    let (wordpart, flags) = rest.split_once('=').unwrap_or((rest, ""));
    let mut it = refpart.split('.');
    let book = books::resolve(&it.next()?.to_lowercase()).ok()?.ord;
    let chapter: u32 = it.next()?.trim().parse().ok()?;
    let verse: u32 = it.next()?.trim().parse().ok()?;
    let digits: String = wordpart.chars().take_while(|c| c.is_ascii_digit()).collect();
    let num: u32 = digits.parse().ok()?;
    let suffix: String = wordpart.chars().skip_while(|c| c.is_ascii_digit()).collect();
    Some((book, chapter, verse, (num, suffix), flags.to_string()))
}

fn scan_strongs(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if (chars[i] == 'H' || chars[i] == 'G')
            && i + 4 < chars.len()
            && chars[i + 1].is_ascii_digit()
        {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            let mut code: String = chars[i..j].iter().collect();
            if j < chars.len() && chars[j].is_ascii_uppercase() {
                code.push(chars[j]);
                j += 1;
            }
            out.push(code);
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

fn none_if_empty(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}
