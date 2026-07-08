//! Scripture reference parser.
//!
//! This is the grammar behind the (future) command palette, so it is
//! deliberately liberal about what it accepts:
//!
//! ```text
//! john            -> whole book
//! 1co13           -> 1 Corinthians 13 (whole chapter)
//! jn3.16          -> John 3:16
//! John 3:16       -> John 3:16
//! rom 8:28-30     -> Romans 8:28-30
//! gen 1:1-2:3     -> Genesis 1:1 - 2:3 (cross-chapter range)
//! ps 1-3          -> Psalms 1-3 (chapter range)
//! II Cor 5.17     -> 2 Corinthians 5:17
//! ```
//!
//! Separators `:`, `.`, and space are interchangeable between chapter and
//! verse; `-` (or en dash) marks a range.

use crate::books::{self, Book};

#[derive(Debug, Clone, Copy)]
pub struct Reference {
    pub book: &'static Book,
    /// None = whole book.
    pub chapter: Option<u32>,
    /// None (with Some chapter) = whole chapter.
    pub verse: Option<u32>,
    pub end_chapter: Option<u32>,
    pub end_verse: Option<u32>,
}

impl Reference {
    pub fn whole_book(&self) -> bool {
        self.chapter.is_none()
    }
}

impl std::fmt::Display for Reference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.book.name)?;
        let Some(c) = self.chapter else { return Ok(()) };
        write!(f, " {}", c)?;
        if let Some(v) = self.verse {
            write!(f, ":{}", v)?;
        }
        match (self.end_chapter, self.end_verse) {
            (Some(ec), Some(ev)) if ec != c => write!(f, "-{}:{}", ec, ev)?,
            (Some(ec), None) if ec != c => write!(f, "-{}", ec)?,
            (_, Some(ev)) if Some(ev) != self.verse => write!(f, "-{}", ev)?,
            _ => {}
        }
        Ok(())
    }
}

#[derive(Debug)]
pub enum ParseError {
    Empty,
    Book(books::ResolveError),
    Numbers(String),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Empty => write!(f, "empty reference"),
            ParseError::Book(e) => write!(f, "{}", e),
            ParseError::Numbers(s) => write!(f, "could not parse chapter/verse in '{}'", s),
        }
    }
}
impl std::error::Error for ParseError {}

pub fn parse(input: &str) -> Result<Reference, ParseError> {
    let s = input.trim();
    if s.is_empty() {
        return Err(ParseError::Empty);
    }
    let (book_key, spec) = split_book(s);
    let book = books::resolve(&book_key).map_err(ParseError::Book)?;
    let nums = parse_spec(&spec).ok_or_else(|| ParseError::Numbers(spec.clone()))?;
    build(book, &nums, &spec)
}

/// Split raw input into a normalized book key and the trailing number spec.
///
/// Handles "II Cor 5.17" (roman prefix), "1co13" (glued spec), and
/// multi-word names ("song of solomon 2 1").
fn split_book(s: &str) -> (String, String) {
    let lower = s.to_lowercase();
    let mut rest = lower.as_str();

    // Leading book-number: digits ("1", "2", "3"), roman ("i".."iii"),
    // or ordinal words. Roman/word forms require a following separator so
    // that "isaiah" is not read as "I saiah".
    let mut prefix = String::new();
    for (pat, digit) in [
        ("1st ", "1"), ("2nd ", "2"), ("3rd ", "3"),
        ("first ", "1"), ("second ", "2"), ("third ", "3"),
        ("iii ", "3"), ("iii.", "3"),
        ("ii ", "2"), ("ii.", "2"),
        ("i ", "1"), ("i.", "1"),
    ] {
        if let Some(r) = rest.strip_prefix(pat) {
            prefix = digit.to_string();
            rest = r;
            break;
        }
    }
    if prefix.is_empty() {
        if let Some(first) = rest.chars().next() {
            if first.is_ascii_digit() {
                prefix = first.to_string();
                rest = &rest[1..];
            }
        }
    }

    // Book letters: consume letters, spaces, periods until the first digit.
    // (Periods inside a book token, as in "gen." or "st.", are dropped.)
    let mut name = String::new();
    let mut idx = rest.len();
    for (i, ch) in rest.char_indices() {
        if ch.is_ascii_digit() {
            idx = i;
            break;
        }
        if ch.is_alphabetic() {
            name.push(ch);
        }
        // spaces/periods/other punctuation inside the name are skipped
    }
    let spec = rest[idx..].trim().to_string();
    (format!("{}{}", prefix, name), spec)
}

/// Parse the number spec into a list of numbers plus the separators between
/// them, encoded as: numbers[i] is followed by seps[i] ('c' = chapter/verse
/// separator, '-' = range separator).
fn parse_spec(spec: &str) -> Option<Vec<(u32, Option<char>)>> {
    if spec.is_empty() {
        return Some(vec![]);
    }
    let mut out = Vec::new();
    let mut num = String::new();
    let mut pending_sep: Option<char> = None;
    let flush = |num: &mut String, sep: Option<char>, out: &mut Vec<(u32, Option<char>)>| -> bool {
        if num.is_empty() {
            return false;
        }
        let n: u32 = match num.parse() {
            Ok(n) => n,
            Err(_) => return false,
        };
        out.push((n, sep));
        num.clear();
        true
    };
    for ch in spec.chars() {
        match ch {
            '0'..='9' => {
                if pending_sep.is_some() && !num.is_empty() {
                    return None; // shouldn't happen
                }
                num.push(ch);
            }
            ':' | '.' | ' ' | ',' => {
                if !num.is_empty() {
                    if !flush(&mut num, Some('c'), &mut out) {
                        return None;
                    }
                } else if let Some(last) = out.last_mut() {
                    // collapse runs of separators; range wins over c-sep
                    if last.1 != Some('-') {
                        last.1 = Some('c');
                    }
                } else {
                    return None;
                }
                pending_sep = None;
            }
            '-' | '\u{2013}' | '\u{2014}' => {
                if !num.is_empty() {
                    if !flush(&mut num, Some('-'), &mut out) {
                        return None;
                    }
                } else if let Some(last) = out.last_mut() {
                    last.1 = Some('-');
                } else {
                    return None;
                }
                pending_sep = None;
            }
            _ => return None,
        }
    }
    if !num.is_empty() && !flush(&mut num, None, &mut out) {
        return None;
    }
    // trailing separator is tolerated but meaningless
    if let Some(last) = out.last_mut() {
        last.1 = last.1.filter(|_| false).or(last.1);
    }
    Some(out)
}

fn build(
    book: &'static Book,
    nums: &[(u32, Option<char>)],
    spec: &str,
) -> Result<Reference, ParseError> {
    let err = || ParseError::Numbers(spec.to_string());
    let r = |chapter, verse, end_chapter, end_verse| Reference {
        book,
        chapter,
        verse,
        end_chapter,
        end_verse,
    };
    match nums {
        // "john"
        [] => Ok(r(None, None, None, None)),
        // "john 3"
        [(c, None)] => Ok(r(Some(*c), None, None, None)),
        // "john 3:16"
        [(c, Some('c')), (v, None)] => Ok(r(Some(*c), Some(*v), None, None)),
        // "ps 1-3" (chapter range)
        [(c1, Some('-')), (c2, None)] => Ok(r(Some(*c1), None, Some(*c2), None)),
        // "rom 8:28-30"
        [(c, Some('c')), (v1, Some('-')), (v2, None)] => {
            Ok(r(Some(*c), Some(*v1), Some(*c), Some(*v2)))
        }
        // "gen 1:1-2:3"
        [(c1, Some('c')), (v1, Some('-')), (c2, Some('c')), (v2, None)] => {
            Ok(r(Some(*c1), Some(*v1), Some(*c2), Some(*v2)))
        }
        _ => Err(err()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Reference {
        parse(s).unwrap_or_else(|e| panic!("failed to parse '{}': {}", s, e))
    }

    #[test]
    fn whole_book_and_chapter() {
        let r = p("john");
        assert_eq!(r.book.name, "John");
        assert!(r.whole_book());

        let r = p("1co13");
        assert_eq!(r.book.name, "1 Corinthians");
        assert_eq!(r.chapter, Some(13));
        assert_eq!(r.verse, None);
    }

    #[test]
    fn single_verse_forms() {
        for s in ["John 3:16", "jn3.16", "jn 3 16", "JOHN 3.16", "john3:16"] {
            let r = p(s);
            assert_eq!(r.book.name, "John", "input: {}", s);
            assert_eq!((r.chapter, r.verse), (Some(3), Some(16)), "input: {}", s);
        }
    }

    #[test]
    fn ranges() {
        let r = p("rom 8:28-30");
        assert_eq!(
            (r.chapter, r.verse, r.end_chapter, r.end_verse),
            (Some(8), Some(28), Some(8), Some(30))
        );

        let r = p("gen 1:1-2:3");
        assert_eq!(
            (r.chapter, r.verse, r.end_chapter, r.end_verse),
            (Some(1), Some(1), Some(2), Some(3))
        );

        let r = p("ps 1-3");
        assert_eq!((r.chapter, r.end_chapter), (Some(1), Some(3)));
        assert_eq!(r.verse, None);
    }

    #[test]
    fn numbered_books_and_romans_numerals() {
        assert_eq!(p("II Cor 5.17").book.name, "2 Corinthians");
        assert_eq!(p("1 john 4:8").book.name, "1 John");
        assert_eq!(p("first john 4:8").book.name, "1 John");
        // "isaiah" must not be eaten by the roman-numeral rule
        assert_eq!(p("isaiah 53").book.name, "Isaiah");
    }

    #[test]
    fn display_roundtrip() {
        assert_eq!(p("jn3.16").to_string(), "John 3:16");
        assert_eq!(p("rom 8:28-30").to_string(), "Romans 8:28-30");
        assert_eq!(p("gen 1:1-2:3").to_string(), "Genesis 1:1-2:3");
        assert_eq!(p("ps 1-3").to_string(), "Psalms 1-3");
    }

    #[test]
    fn errors() {
        assert!(parse("").is_err());
        assert!(parse("zzz 1:1").is_err());
        assert!(parse("john 3:16:20:1").is_err());
    }
}
