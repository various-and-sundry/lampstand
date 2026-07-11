//! TBESG / TBESH lexicon ingester (STEPBible.org, CC BY 4.0).
//!
//! Tab-separated: col0 base code, col2 extended code (the key), col3 lemma,
//! col4 transliteration, col5 grammar tag, col6 brief gloss, col7 a
//! definition in light HTML (<b>, <i>, <BR />, <ref='...'>...</ref>) which
//! we flatten to plain text.

use anyhow::{Context, Result};
use std::path::PathBuf;

use crate::store::LexEntry;

pub fn parse(paths: &[PathBuf]) -> Result<Vec<LexEntry>> {
    let mut out = Vec::new();
    for path in paths {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("reading {}", path.display()))?;
        for line in raw.lines() {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() < 8 {
                continue;
            }
            let base = cols[0].trim();
            if !(base.starts_with('G') || base.starts_with('H'))
                || !base[1..].chars().next().map_or(false, |c| c.is_ascii_digit())
            {
                continue;
            }
            let key = {
                let k = cols[2].trim();
                if k.is_empty() { base } else { k }
            };
            out.push(LexEntry {
                strongs: key.to_string(),
                lemma: cols[3].trim().to_string(),
                translit: cols[4].trim().to_string(),
                pos: cols[5].trim().to_string(),
                gloss: cols[6].trim().to_string(),
                definition: strip_html(cols[7]),
            });
        }
    }
    Ok(out)
}

/// Flatten the lexicon's light HTML to readable plain text.
fn strip_html(s: &str) -> String {
    let s = s
        .replace("<BR />", "\n")
        .replace("<BR/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n");
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    // tidy blank runs while keeping paragraph breaks
    let mut lines: Vec<String> = out
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    lines.dedup_by(|a, b| a.is_empty() && b.is_empty());
    // TBESH rows carry trailing numeric reference columns; drop lines that
    // are digits-only, and a dangling leading ": "
    lines.retain(|l| !(!l.is_empty() && l.chars().all(|c| c.is_ascii_digit())));
    let joined = lines.join("\n");
    joined
        .trim()
        .trim_start_matches(": ")
        .trim()
        .to_string()
}
