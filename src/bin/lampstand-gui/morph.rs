//! Best-effort human decoding of morphology codes.
//!
//! Greek (TAGNT, Robinson-style): "V-AAI-3S" -> "verb, aorist active
//! indicative, 3rd singular". Hebrew (TAHOT, OSHB-style): "HVqp3ms" ->
//! "verb, qal perfect, 3rd masculine singular"; morphemes are separated by
//! '/'. Unknown pieces fall back to the raw code, so nothing is hidden.

pub fn human(code: &str) -> String {
    let code = code.trim();
    if code.is_empty() {
        return String::new();
    }
    if code.starts_with('H') || code.starts_with('A') {
        // Hebrew/Aramaic: language letter, then '/'-separated morphemes
        let body = &code[1..];
        let parts: Vec<String> = body.split('/').map(hebrew_morpheme).collect();
        return parts.join(" + ");
    }
    greek(code)
}

fn greek(code: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for (i, seg) in code.split('-').enumerate() {
        if i == 0 {
            out.push(
                match seg {
                    "N" => "noun",
                    "V" => "verb",
                    "A" => "adjective",
                    "T" => "article",
                    "P" => "personal pronoun",
                    "R" => "relative pronoun",
                    "D" => "demonstrative pronoun",
                    "I" => "interrogative pronoun",
                    "X" => "indefinite pronoun",
                    "F" => "reflexive pronoun",
                    "S" => "possessive pronoun",
                    "C" => "reciprocal pronoun",
                    "K" => "correlative pronoun",
                    "Q" => "correlative/interrogative pronoun",
                    "ADV" => "adverb",
                    "CONJ" => "conjunction",
                    "PREP" => "preposition",
                    "PRT" => "particle",
                    "INJ" => "interjection",
                    "COND" => "conditional particle",
                    "ARAM" => "Aramaic word",
                    "HEB" => "Hebrew word",
                    other => other,
                }
                .to_string(),
            );
            continue;
        }
        if let Some(s) = greek_tvm(seg) {
            out.push(s);
        } else if let Some(s) = greek_person_number(seg) {
            out.push(s);
        } else if let Some(s) = greek_cng(seg) {
            out.push(s);
        } else {
            out.push(
                match seg {
                    "P" => "proper name",
                    "T" => "title",
                    "L" => "location",
                    "G" => "gentilic",
                    "NUI" => "indeclinable numeral",
                    "PRI" => "indeclinable proper noun",
                    other => other,
                }
                .to_string(),
            );
        }
    }
    out.join(", ")
}

fn greek_tvm(seg: &str) -> Option<String> {
    let (second, seg) = match seg.strip_prefix('2') {
        Some(rest) => (true, rest),
        None => (false, seg),
    };
    let ch: Vec<char> = seg.chars().collect();
    if ch.len() != 3 {
        return None;
    }
    let tense = match ch[0] {
        'P' => "present",
        'I' => "imperfect",
        'F' => "future",
        'A' => "aorist",
        'R' => "perfect",
        'L' => "pluperfect",
        'X' => "",
        _ => return None,
    };
    let voice = match ch[1] {
        'A' => "active",
        'M' => "middle",
        'P' => "passive",
        'E' => "middle/passive",
        'D' => "middle deponent",
        'O' => "passive deponent",
        'N' => "middle/passive deponent",
        _ => return None,
    };
    let mood = match ch[2] {
        'I' => "indicative",
        'S' => "subjunctive",
        'O' => "optative",
        'M' => "imperative",
        'N' => "infinitive",
        'P' => "participle",
        _ => return None,
    };
    let mut s = String::new();
    if second {
        s.push_str("2nd ");
    }
    if !tense.is_empty() {
        s.push_str(tense);
        s.push(' ');
    }
    s.push_str(voice);
    s.push(' ');
    s.push_str(mood);
    Some(s)
}

fn greek_person_number(seg: &str) -> Option<String> {
    let ch: Vec<char> = seg.chars().collect();
    if ch.len() != 2 || !"123".contains(ch[0]) {
        return None;
    }
    let n = match ch[1] {
        'S' => "singular",
        'P' => "plural",
        _ => return None,
    };
    Some(format!(
        "{} {}",
        match ch[0] {
            '1' => "1st",
            '2' => "2nd",
            _ => "3rd",
        },
        n
    ))
}

fn greek_cng(seg: &str) -> Option<String> {
    let ch: Vec<char> = seg.chars().collect();
    if ch.len() != 3 {
        return None;
    }
    let case = match ch[0] {
        'N' => "nominative",
        'G' => "genitive",
        'D' => "dative",
        'A' => "accusative",
        'V' => "vocative",
        _ => return None,
    };
    let num = match ch[1] {
        'S' => "singular",
        'P' => "plural",
        'D' => "dual",
        _ => return None,
    };
    let gen = match ch[2] {
        'M' => "masculine",
        'F' => "feminine",
        'N' => "neuter",
        _ => return None,
    };
    Some(format!("{} {} {}", case, num, gen))
}

fn hebrew_morpheme(m: &str) -> String {
    let ch: Vec<char> = m.chars().collect();
    if ch.is_empty() {
        return String::new();
    }
    match ch[0] {
        'V' => {
            let mut out = vec!["verb".to_string()];
            if ch.len() > 1 {
                out.push(
                    match ch[1] {
                        'q' => "qal",
                        'N' => "niphal",
                        'p' => "piel",
                        'P' => "pual",
                        'h' => "hiphil",
                        'H' => "hophal",
                        't' => "hithpael",
                        _ => return format!("verb ({})", ch[1..].iter().collect::<String>()),
                    }
                    .to_string(),
                );
            }
            if ch.len() > 2 {
                out.push(
                    match ch[2] {
                        'p' => "perfect",
                        'q' => "sequential perfect",
                        'i' => "imperfect",
                        'w' => "wayyiqtol",
                        'h' => "cohortative",
                        'j' => "jussive",
                        'v' => "imperative",
                        'r' => "participle",
                        's' => "passive participle",
                        'a' => "infinitive absolute",
                        'c' => "infinitive construct",
                        _ => "",
                    }
                    .to_string(),
                );
            }
            out.push(hebrew_pgn(&ch[3..]));
            out.retain(|s| !s.is_empty());
            out.join(" ")
        }
        'N' => {
            let mut out = vec!["noun".to_string()];
            if ch.get(1) == Some(&'p') {
                out.push("proper".into());
            }
            out.push(hebrew_gns(&ch[2..]));
            out.retain(|s| !s.is_empty());
            out.join(" ")
        }
        'A' => format!("adjective {}", hebrew_gns(&ch[2..])).trim().to_string(),
        'P' => "pronoun".to_string(),
        'R' => {
            if ch.get(1) == Some(&'d') {
                "preposition + article".to_string()
            } else {
                "preposition".to_string()
            }
        }
        'C' => "conjunction".to_string(),
        'D' => "adverb".to_string(),
        'S' => format!("suffix {}", hebrew_pgn(&ch[1..])).trim().to_string(),
        'T' => match ch.get(1) {
            Some('d') => "article".to_string(),
            Some('o') => "object marker".to_string(),
            Some('r') => "relative".to_string(),
            Some('i') => "interrogative".to_string(),
            Some('n') => "negative".to_string(),
            _ => "particle".to_string(),
        },
        _ => m.to_string(),
    }
}

/// person-gender-number tail, e.g. "3ms" -> "3rd masculine singular"
fn hebrew_pgn(ch: &[char]) -> String {
    let mut out = Vec::new();
    for c in ch {
        out.push(match c {
            '1' => "1st",
            '2' => "2nd",
            '3' => "3rd",
            'm' => "masculine",
            'f' => "feminine",
            'c' => "common",
            'b' => "both",
            's' => "singular",
            'p' => "plural",
            'd' => "dual",
            _ => continue,
        });
    }
    out.join(" ")
}

/// gender-number-state tail, e.g. "fsa" -> "feminine singular absolute"
fn hebrew_gns(ch: &[char]) -> String {
    let mut out = Vec::new();
    for c in ch {
        out.push(match c {
            'm' => "masculine",
            'f' => "feminine",
            'c' => "common",
            'b' => "both",
            's' => "singular",
            'p' => "plural",
            'd' => "dual",
            'a' => "absolute",
            _ => continue,
        });
    }
    out.join(" ")
}
