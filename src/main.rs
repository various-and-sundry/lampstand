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
    about = "A keyboard-driven Bible study tool (phase 1: data core + CLI)"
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
        /// Source format: 'usfx' or 'chapters-json'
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
        /// Path to the source file
        path: PathBuf,
    },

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
    /// Export all notes as Markdown (stdout, or --out FILE)
    Export {
        #[arg(long)]
        out: Option<PathBuf>,
    },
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
            path,
        } => {
            let n = ingest::run(&mut store, format, &path, &code, &name, license.as_deref())
                .with_context(|| format!("ingesting {}", path.display()))?;
            eprintln!("{}: {} verses ingested into {}", code, n, db.display());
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
                // Interleaved: group by verse, one line per translation.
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
            NoteCmd::Export { out } => {
                let notes = store.notes(None)?;
                let mut md = String::from("# Lampstand notes\n");
                let mut last = (0u32, 0u32);
                for n in &notes {
                    if (n.book, n.chapter) != last {
                        md.push_str(&format!("\n## {} {}\n\n", book_name(n.book), n.chapter));
                        last = (n.book, n.chapter);
                    }
                    let span = match n.verse_end {
                        Some(e) if e != n.verse => format!("{}:{}-{}", n.chapter, n.verse, e),
                        _ => format!("{}:{}", n.chapter, n.verse),
                    };
                    md.push_str(&format!("- **{}** — {}\n", span, n.body));
                }
                match out {
                    Some(p) => {
                        std::fs::write(&p, md)
                            .with_context(|| format!("writing {}", p.display()))?;
                        eprintln!("{} notes exported to {}", notes.len(), p.display());
                    }
                    None => print!("{}", md),
                }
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
        },
    }
    Ok(())
}
