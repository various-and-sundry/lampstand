//! Canonical (66-book Protestant) book table.
//!
//! Every text we ingest is normalized onto this table, keyed by `ord`
//! (1 = Genesis .. 66 = Revelation). `usfm` is the Paratext/USFM code used
//! by USFX files; `aliases` feed the reference parser.

#[derive(Debug)]
pub struct Book {
    /// 1-based canonical order.
    pub ord: u32,
    /// USFM/Paratext book code (as found in USFX `<book id="...">`).
    pub usfm: &'static str,
    /// Display name.
    pub name: &'static str,
    /// "OT" or "NT".
    pub testament: &'static str,
    /// Lowercase abbreviations accepted by the reference parser
    /// (in addition to unambiguous prefixes of `name`).
    pub aliases: &'static [&'static str],
}

macro_rules! books {
    ( $( $ord:expr, $usfm:expr, $name:expr, $tst:expr, [ $($al:expr),* ] );* $(;)? ) => {
        &[ $( Book { ord: $ord, usfm: $usfm, name: $name, testament: $tst, aliases: &[$($al),*] } ),* ]
    };
}

pub static BOOKS: &[Book] = books![
    1,  "GEN", "Genesis",         "OT", ["gen", "gn", "ge"];
    2,  "EXO", "Exodus",          "OT", ["exo", "ex", "exod"];
    3,  "LEV", "Leviticus",       "OT", ["lev", "lv", "le"];
    4,  "NUM", "Numbers",         "OT", ["num", "nm", "nu", "nb"];
    5,  "DEU", "Deuteronomy",     "OT", ["deut", "deu", "dt", "de"];
    6,  "JOS", "Joshua",          "OT", ["josh", "jos", "jsh"];
    7,  "JDG", "Judges",          "OT", ["judg", "jdg", "jgs", "jg"];
    8,  "RUT", "Ruth",            "OT", ["ruth", "rut", "rth", "ru"];
    9,  "1SA", "1 Samuel",        "OT", ["1sam", "1sa", "1sm", "1s"];
    10, "2SA", "2 Samuel",        "OT", ["2sam", "2sa", "2sm", "2s"];
    11, "1KI", "1 Kings",         "OT", ["1kings", "1kgs", "1ki", "1kg", "1k"];
    12, "2KI", "2 Kings",         "OT", ["2kings", "2kgs", "2ki", "2kg", "2k"];
    13, "1CH", "1 Chronicles",    "OT", ["1chron", "1chr", "1ch"];
    14, "2CH", "2 Chronicles",    "OT", ["2chron", "2chr", "2ch"];
    15, "EZR", "Ezra",            "OT", ["ezra", "ezr"];
    16, "NEH", "Nehemiah",        "OT", ["neh", "ne"];
    17, "EST", "Esther",          "OT", ["esth", "est", "es"];
    18, "JOB", "Job",             "OT", ["job", "jb"];
    19, "PSA", "Psalms",          "OT", ["psalm", "psalms", "psa", "pss", "ps"];
    20, "PRO", "Proverbs",        "OT", ["prov", "pro", "prv", "pr"];
    21, "ECC", "Ecclesiastes",    "OT", ["eccl", "ecc", "ec", "qoh"];
    22, "SNG", "Song of Solomon", "OT", ["song", "sos", "sng", "ss", "cant", "songofsongs", "songofsolomon"];
    23, "ISA", "Isaiah",          "OT", ["isa", "is"];
    24, "JER", "Jeremiah",        "OT", ["jer", "je"];
    25, "LAM", "Lamentations",    "OT", ["lam", "la"];
    26, "EZK", "Ezekiel",         "OT", ["ezek", "eze", "ezk"];
    27, "DAN", "Daniel",          "OT", ["dan", "dn", "da"];
    28, "HOS", "Hosea",           "OT", ["hos", "ho"];
    29, "JOL", "Joel",            "OT", ["joel", "jol", "jl"];
    30, "AMO", "Amos",            "OT", ["amos", "amo", "am"];
    31, "OBA", "Obadiah",         "OT", ["obad", "oba", "ob"];
    32, "JON", "Jonah",           "OT", ["jonah", "jon", "jnh"];
    33, "MIC", "Micah",           "OT", ["mic", "mi"];
    34, "NAM", "Nahum",           "OT", ["nah", "nam", "na"];
    35, "HAB", "Habakkuk",        "OT", ["hab", "hb"];
    36, "ZEP", "Zephaniah",       "OT", ["zeph", "zep", "zp"];
    37, "HAG", "Haggai",          "OT", ["hag", "hg"];
    38, "ZEC", "Zechariah",       "OT", ["zech", "zec", "zc"];
    39, "MAL", "Malachi",         "OT", ["mal", "ml"];
    40, "MAT", "Matthew",         "NT", ["matt", "mat", "mt"];
    41, "MRK", "Mark",            "NT", ["mark", "mrk", "mk", "mr"];
    42, "LUK", "Luke",            "NT", ["luke", "luk", "lk"];
    43, "JHN", "John",            "NT", ["john", "jhn", "jn"];
    44, "ACT", "Acts",            "NT", ["acts", "act", "ac"];
    45, "ROM", "Romans",          "NT", ["rom", "ro", "rm"];
    46, "1CO", "1 Corinthians",   "NT", ["1cor", "1co", "1c"];
    47, "2CO", "2 Corinthians",   "NT", ["2cor", "2co", "2c"];
    48, "GAL", "Galatians",       "NT", ["gal", "ga"];
    49, "EPH", "Ephesians",       "NT", ["eph", "ep"];
    50, "PHP", "Philippians",     "NT", ["phil", "php", "pp"];
    51, "COL", "Colossians",      "NT", ["col", "co"];
    52, "1TH", "1 Thessalonians", "NT", ["1thess", "1thes", "1th"];
    53, "2TH", "2 Thessalonians", "NT", ["2thess", "2thes", "2th"];
    54, "1TI", "1 Timothy",       "NT", ["1tim", "1ti", "1tm", "1t"];
    55, "2TI", "2 Timothy",       "NT", ["2tim", "2ti", "2tm", "2t"];
    56, "TIT", "Titus",           "NT", ["titus", "tit", "ti"];
    57, "PHM", "Philemon",        "NT", ["phlm", "phm", "philem", "pm"];
    58, "HEB", "Hebrews",         "NT", ["heb", "he"];
    59, "JAS", "James",           "NT", ["james", "jas", "jm", "ja"];
    60, "1PE", "1 Peter",         "NT", ["1pet", "1pe", "1pt", "1p"];
    61, "2PE", "2 Peter",         "NT", ["2pet", "2pe", "2pt", "2p"];
    62, "1JN", "1 John",          "NT", ["1john", "1jn", "1jo", "1j"];
    63, "2JN", "2 John",          "NT", ["2john", "2jn", "2jo", "2j"];
    64, "3JN", "3 John",          "NT", ["3john", "3jn", "3jo", "3j"];
    65, "JUD", "Jude",            "NT", ["jude", "jud", "jd"];
    66, "REV", "Revelation",      "NT", ["rev", "rv", "re", "apoc"];
];

/// Look up by USFM code (e.g. "GEN"), case-insensitive.
pub fn by_usfm(code: &str) -> Option<&'static Book> {
    BOOKS.iter().find(|b| b.usfm.eq_ignore_ascii_case(code))
}

/// Look up by canonical order (1..=66).
pub fn by_ord(ord: u32) -> Option<&'static Book> {
    BOOKS.get(ord.checked_sub(1)? as usize)
}

/// Resolve a user-typed book name.
///
/// `key` must already be normalized: lowercase, no spaces or periods,
/// roman numeral prefixes converted to digits (the ref parser does this).
///
/// Resolution order:
/// 1. exact alias match;
/// 2. exact match of the normalized full name;
/// 3. unambiguous prefix of a normalized full name.
pub fn resolve(key: &str) -> Result<&'static Book, ResolveError> {
    if key.is_empty() {
        return Err(ResolveError::NoMatch);
    }
    if let Some(b) = BOOKS.iter().find(|b| b.aliases.contains(&key)) {
        return Ok(b);
    }
    let norm = |name: &str| name.to_lowercase().replace(' ', "");
    if let Some(b) = BOOKS.iter().find(|b| norm(b.name) == key) {
        return Ok(b);
    }
    let candidates: Vec<&'static Book> = BOOKS
        .iter()
        .filter(|b| norm(b.name).starts_with(key))
        .collect();
    match candidates.len() {
        0 => Err(ResolveError::NoMatch),
        1 => Ok(candidates[0]),
        _ => Err(ResolveError::Ambiguous(
            candidates.iter().map(|b| b.name).collect(),
        )),
    }
}

#[derive(Debug, PartialEq)]
pub enum ResolveError {
    NoMatch,
    Ambiguous(Vec<&'static str>),
}

impl std::fmt::Display for ResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ResolveError::NoMatch => write!(f, "no book matches"),
            ResolveError::Ambiguous(names) => {
                write!(f, "ambiguous book name; could be: {}", names.join(", "))
            }
        }
    }
}
impl std::error::Error for ResolveError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sane() {
        assert_eq!(BOOKS.len(), 66);
        for (i, b) in BOOKS.iter().enumerate() {
            assert_eq!(b.ord as usize, i + 1, "ord out of sequence at {}", b.name);
        }
        // No alias may be claimed by two books.
        let mut seen = std::collections::HashMap::new();
        for b in BOOKS {
            for a in b.aliases {
                if let Some(prev) = seen.insert(*a, b.name) {
                    panic!("alias '{}' claimed by both {} and {}", a, prev, b.name);
                }
            }
        }
    }

    #[test]
    fn resolution() {
        assert_eq!(resolve("jn").unwrap().name, "John");
        assert_eq!(resolve("1jn").unwrap().name, "1 John");
        assert_eq!(resolve("gen").unwrap().name, "Genesis");
        assert_eq!(resolve("rom").unwrap().name, "Romans");
        assert_eq!(resolve("songofsolomon").unwrap().name, "Song of Solomon");
        // prefix of full name
        assert_eq!(resolve("revel").unwrap().name, "Revelation");
        // ambiguous prefix
        assert!(matches!(resolve("z"), Err(ResolveError::Ambiguous(_))));
        assert!(matches!(resolve("xyz"), Err(ResolveError::NoMatch)));
    }
}
