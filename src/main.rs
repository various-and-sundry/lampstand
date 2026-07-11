use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

use lampstand::ingest::{self, Format};
use lampstand::refparse;
use lampstand::store::{book_name, Store};

#[derive(Parser)]
#[command(
    name = "lampstand",
    version,
    about = "A keyboard-driven Bible study tool (CLI)"
)]
struct Cli {
    /// Database path (default: $XDG_DATA_HOME/lampstand/lampstand.db)
    #[arg(long, global = true)]
    db: Option<PathBuf>,

    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Import a translation from a source file
    Ingest {
        /// Source format: 'usfx', 'osis', or 'chapters-json'
        #[arg(long)]
        format: Format,
        /// Short code, e.g. WEB, KJV
        #[arg(long)]
        code: String,
        /// Full name, e.g. "World English Bible"
        #[arg(long)]
        name: String,
        /// License note stored with the translation
        #[arg(long)]
        license: Option<String>,
        /// Path(s) to the source file(s)
        #[arg(num_args = 1..)]
        paths: Vec<PathBuf>,
    },

    /// Import a Strong's lexicon (STEPBible TBESG/TBESH files)
    IngestLexicon {
        #[arg(num_args = 1..)]
        paths: Vec<PathBuf>,
    },

    /// Look up a Strong's code, e.g. `lampstand lex G26` or `lex H7225`
    Lex { code: String },

    /// Print a passage, e.g. `lampstand get "jn 3:16" -t WEB -t KJV`
    Get {
        /// Reference: 'John 3:16', 'jn3.16', '1co13', 'rom 8:28-30', ...
        reference: String,
        /// Translation code(s); default: all ingested translations
        #[arg(short = 't', long = "translation")]
        translations: Vec<String>,
        /// Print each translation as its own block instead of interleaved
        #[arg(long)]
        blocks: bool,
    },

    /// Full-text search, e.g. `lampstand search "living water"`
    Search {
        query: String,
        #[arg(short = 't', long = "translation")]
        translation: Option<String>,
        #[arg(short = 'n', long, default_value = "20")]
        limit: u32,
    },

    /// List ingested translations
    Ls,

    /// List the 66 canonical books and their accepted abbreviations
    Books,

    /// Verse-anchored notes
    Note {
        #[command(subcommand)]
        cmd: NoteCmd,
    },
}

#[derive(Subcommand)]
enum NoteCmd {
    /// Attach a note to a verse or verse range: `note add "jn 3:16" "..."`
    Add { reference: String, body: String },
    /// List notes, optionally only those touching a reference
    Ls { reference: Option<String> },
    /// Export all notes as Markdown (to a file, or stdout if no path)
    Export {
        /// Output file (stdout if omitted)
        path: Option<PathBuf>,
        /// Translation used to quote verse text under each note
        #[arg(short = 't', long = "translation")]
        translation: Option<String>,
    },
}

/// "g26" -> "G0026", "H7225g" -> "H7225G"
fn normalize_strongs(code: &str) -> String {
    let code = code.trim();
    let mut it = code.chars();
    let Some(letter) = it.next() else { return code.to_string() };
    let rest: String = it.collect();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let suffix: String = rest.chars().skip_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return code.to_uppercase();
    }
    format!(
        "{}{:0>4}{}",
        letter.to_ascii_uppercase(),
        digits,
        suffix.to_uppercase()
    )
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let db = cli.db.unwrap_or_else(Store::default_path);
    let mut store = Store::open(&db)?;

    match cli.cmd {
        Cmd::Ingest {
            format,
            code,
            name,
            license,
            paths,
        } => {
            let (nv, nt) =
                ingest::run(&mut store, format, &paths, &code, &name, license.as_deref())
                    .with_context(|| format!("ingesting {:?}", paths))?;
            if nt > 0 {
                eprintln!(
                    "{}: {} verses, {} tagged words ingested into {}",
                    code, nv, nt, db.display()
                );
            } else {
                eprintln!("{}: {} verses ingested into {}", code, nv, db.display());
            }
        }

        Cmd::IngestLexicon { paths } => {
            let n = ingest::run_lexicon(&store, &paths)?;
            eprintln!("{} lexicon entries ingested ({} total in db)", n, store.lexicon_count()?);
        }

        Cmd::Lex { code } => {
            let norm = normalize_strongs(&code);
            match store.lexicon_lookup(&norm)? {
                Some(e) => {
                    println!("{}  {}  ({})", e.strongs, e.lemma, e.translit);
                    if !e.pos.is_empty() {
                        println!("{}", e.pos);
                    }
                    if !e.gloss.is_empty() {
                        println!("gloss: {}", e.gloss);
                    }
                    if !e.definition.is_empty() {
                        println!("\n{}", e.definition);
                    }
                }
                None => eprintln!("no lexicon entry for '{}' — run `lampstand ingest-lexicon` (see README)", norm),
            }
        }

        Cmd::Get {
            reference,
            translations,
            blocks,
        } => {
            let r = refparse::parse(&reference)?;
            let all = store.translations()?;
            anyhow::ensure!(
                !all.is_empty(),
                "no translations ingested yet — see README for `lampstand ingest`"
            );
            let selected = if translations.is_empty() {
                all
            } else {
                translations
                    .iter()
                    .map(|c| store.translation_by_code(c))
                    .collect::<Result<Vec<_>>>()?
            };

            println!("{}", r);
            if blocks || selected.len() == 1 {
                for t in &selected {
                    if selected.len() > 1 {
                        println!("\n── {} ──", t.code);
                    }
                    for v in store.passage(t.id, &r)? {
                        println!("{:>3}:{:<3} {}", v.chapter, v.verse, v.text);
                    }
                }
            } else {
                use std::collections::BTreeMap;
                let mut grid: BTreeMap<(u32, u32), Vec<(String, String)>> = BTreeMap::new();
                for t in &selected {
                    for v in store.passage(t.id, &r)? {
                        grid.entry((v.chapter, v.verse))
                            .or_default()
                            .push((t.code.clone(), v.text));
                    }
                }
                let width = selected.iter().map(|t| t.code.len()).max().unwrap_or(3);
                for ((c, v), texts) in grid {
                    println!("\n{}:{}", c, v);
                    for (code, text) in texts {
                        println!("  [{:^width$}] {}", code, text, width = width);
                    }
                }
            }
        }

        Cmd::Search {
            query,
            translation,
            limit,
        } => {
            let tid = translation
                .map(|c| store.translation_by_code(&c).map(|t| t.id))
                .transpose()?;
            let hits = store.search(&query, tid, limit)?;
            if hits.is_empty() {
                eprintln!("no matches");
            }
            for h in hits {
                println!(
                    "{} {}:{} [{}]  {}",
                    book_name(h.book),
                    h.chapter,
                    h.verse,
                    h.translation,
                    h.snippet
                );
            }
        }

        Cmd::Ls => {
            for t in store.translations()? {
                let n = store.verse_count(t.id)?;
                println!("{:<6} {:<30} {:>6} verses", t.code, t.name, n);
            }
        }

        Cmd::Books => {
            for b in lampstand::books::BOOKS {
                println!(
                    "{:>2} {:<3} {:<18} {}",
                    b.ord,
                    b.usfm,
                    b.name,
                    b.aliases.join(", ")
                );
            }
        }

        Cmd::Note { cmd } => match cmd {
            NoteCmd::Add { reference, body } => {
                let r = refparse::parse(&reference)?;
                let id = store.add_note(&r, &body)?;
                eprintln!("note {} added at {}", id, r);
            }
            NoteCmd::Ls { reference } => {
                let r = reference.as_deref().map(refparse::parse).transpose()?;
                for n in store.notes(r.as_ref())? {
                    let span = match n.verse_end {
                        Some(e) if e != n.verse => format!("{}:{}-{}", n.chapter, n.verse, e),
                        _ => format!("{}:{}", n.chapter, n.verse),
                    };
                    println!(
                        "[{}] {} {}  ({})\n    {}",
                        n.id,
                        book_name(n.book),
                        span,
                        n.created_at,
                        n.body
                    );
                }
            }
            NoteCmd::Export { path, translation } => {
                // translation used for quoting: explicit, else WEB, else first
                let tid = match translation {
                    Some(c) => Some(store.translation_by_code(&c)?.id),
                    None => {
                        let all = store.translations()?;
                        all.iter()
                            .find(|t| t.code == "WEB")
                            .or_else(|| all.first())
                            .map(|t| t.id)
                    }
                };

                let notes = store.notes(None)?;
                let mut out = String::from("# Lampstand notes\n");
                let mut last_book = 0u32;
                for n in &notes {
                    if n.book != last_book {
                        out.push_str(&format!("\n## {}\n", book_name(n.book)));
                        last_book = n.book;
                    }
                    let hi = n.verse_end.unwrap_or(n.verse);
                    let span = if hi != n.verse {
                        format!("{}:{}-{}", n.chapter, n.verse, hi)
                    } else {
                        format!("{}:{}", n.chapter, n.verse)
                    };
                    out.push_str(&format!("\n**{}**\n", span));
                    if let Some(tid) = tid {
                        let quoted: Vec<String> = (n.verse..=hi)
                            .filter_map(|v| store.verse_text(tid, n.book, n.chapter, v))
                            .collect();
                        if !quoted.is_empty() {
                            out.push_str(&format!("> {}\n", quoted.join(" ")));
                        }
                    }
                    out.push_str(&format!("\n{}\n", n.body));
                }

                match path {
                    Some(p) => {
                        std::fs::write(&p, out)
                            .with_context(|| format!("writing {}", p.display()))?;
                        eprintln!("{} notes exported to {}", notes.len(), p.display());
                    }
                    None => print!("{}", out),
                }
            }
        },
    }
    Ok(())
}
