//! SQLite storage.
//!
//! Design note: the schema is written for where the project is going, not
//! just for the current phase. In particular:
//!
//! * `tokens` will hold word-level data for tagged texts (Greek/Hebrew with
//!   Strong's + morphology, and aligned English translations). It is created
//!   now, unused, so annotations can reference token anchors without a
//!   migration later.
//! * `annotations` anchors to (book, chapter, verse) plus an `anchor` kind.
//!   `anchor = 'verse'` is what phase 3 writes; `anchor = 'token'` with
//!   `token_ref` (original-language token ids) is how word-level comments
//!   will survive translation switching in phase 5.

use anyhow::{anyhow, Context, Result};
use rusqlite::{params, Connection};
use std::path::Path;

use crate::books::{self, Book};
use crate::refparse::Reference;

pub struct Store {
    pub conn: Connection,
}

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS translations (
    id       INTEGER PRIMARY KEY,
    code     TEXT NOT NULL UNIQUE,
    name     TEXT NOT NULL,
    language TEXT NOT NULL DEFAULT 'en',
    license  TEXT
);

CREATE TABLE IF NOT EXISTS books (
    ord       INTEGER PRIMARY KEY,
    usfm      TEXT NOT NULL UNIQUE,
    name      TEXT NOT NULL,
    testament TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS verses (
    id             INTEGER PRIMARY KEY,
    translation_id INTEGER NOT NULL REFERENCES translations(id),
    book           INTEGER NOT NULL REFERENCES books(ord),
    chapter        INTEGER NOT NULL,
    verse          INTEGER NOT NULL,
    text           TEXT NOT NULL,
    UNIQUE (translation_id, book, chapter, verse)
);

CREATE INDEX IF NOT EXISTS idx_verses_lookup
    ON verses (translation_id, book, chapter, verse);

-- Word-level data for tagged texts (phase 4+). Unused so far.
CREATE TABLE IF NOT EXISTS tokens (
    id             INTEGER PRIMARY KEY,
    translation_id INTEGER NOT NULL REFERENCES translations(id),
    book           INTEGER NOT NULL,
    chapter        INTEGER NOT NULL,
    verse          INTEGER NOT NULL,
    position       INTEGER NOT NULL,
    surface        TEXT NOT NULL,
    strongs        TEXT,
    lemma          TEXT,
    morph          TEXT,
    align_ref      TEXT,
    UNIQUE (translation_id, book, chapter, verse, position)
);

CREATE TABLE IF NOT EXISTS annotations (
    id         INTEGER PRIMARY KEY,
    kind       TEXT NOT NULL DEFAULT 'note',   -- 'note' | 'highlight'
    book       INTEGER NOT NULL REFERENCES books(ord),
    chapter    INTEGER NOT NULL,
    verse      INTEGER NOT NULL,
    verse_end  INTEGER,
    anchor     TEXT NOT NULL DEFAULT 'verse',  -- 'verse' | 'token'
    token_ref  TEXT,
    color      TEXT,
    body       TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_annotations_ref
    ON annotations (book, chapter, verse);

CREATE TABLE IF NOT EXISTS lexicon (
    strongs    TEXT PRIMARY KEY,   -- extended Strong's code, e.g. G2424G
    lemma      TEXT,
    translit   TEXT,
    pos        TEXT,
    gloss      TEXT,
    definition TEXT
);

CREATE VIRTUAL TABLE IF NOT EXISTS verses_fts USING fts5(
    text,
    content = 'verses',
    content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER IF NOT EXISTS verses_ai AFTER INSERT ON verses BEGIN
    INSERT INTO verses_fts(rowid, text) VALUES (new.id, new.text);
END;

CREATE TRIGGER IF NOT EXISTS verses_au AFTER UPDATE OF text ON verses BEGIN
    INSERT INTO verses_fts(verses_fts, rowid, text) VALUES ('delete', old.id, old.text);
    INSERT INTO verses_fts(rowid, text) VALUES (new.id, new.text);
END;

CREATE TRIGGER IF NOT EXISTS verses_ad AFTER DELETE ON verses BEGIN
    INSERT INTO verses_fts(verses_fts, rowid, text) VALUES ('delete', old.id, old.text);
END;
"#;

#[derive(Debug)]
pub struct Translation {
    pub id: i64,
    pub code: String,
    pub name: String,
}

#[derive(Debug)]
pub struct VerseRow {
    pub book: u32,
    pub chapter: u32,
    pub verse: u32,
    pub text: String,
}

#[derive(Debug)]
pub struct SearchHit {
    pub translation: String,
    pub book: u32,
    pub chapter: u32,
    pub verse: u32,
    pub snippet: String,
}

#[derive(Debug)]
pub struct Note {
    pub id: i64,
    pub book: u32,
    pub chapter: u32,
    pub verse: u32,
    pub verse_end: Option<u32>,
    pub body: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub verse: u32,
    pub position: u32,
    pub surface: String,
    pub strongs: Option<String>, // space-separated extended codes, e.g. "H9003 H7225G"
    pub lemma: Option<String>,
    pub morph: Option<String>,
    pub translit: Option<String>,
    pub gloss: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LexEntry {
    pub strongs: String,
    pub lemma: String,
    pub translit: String,
    pub pos: String,
    pub gloss: String,
    pub definition: String,
}

#[derive(Debug, Clone)]
pub struct Annotation {
    pub id: i64,
    pub kind: String, // 'note' | 'highlight'
    pub book: u32,
    pub chapter: u32,
    pub verse: u32,
    pub verse_end: Option<u32>,
    pub color: Option<String>,
    pub body: String,
    pub created_at: String,
}

impl Annotation {
    pub fn covers(&self, verse: u32) -> bool {
        verse >= self.verse && verse <= self.verse_end.unwrap_or(self.verse)
    }
}

impl Store {
    /// Default database location: $XDG_DATA_HOME/lampstand/lampstand.db
    pub fn default_path() -> std::path::PathBuf {
        dirs::data_dir()
            .unwrap_or_else(|| std::path::PathBuf::from("."))
            .join("lampstand")
            .join("lampstand.db")
    }

    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("opening database {}", path.display()))?;
        conn.execute_batch(SCHEMA).context("applying schema")?;
        // additive migrations for databases created before phase 4
        for ddl in [
            "ALTER TABLE tokens ADD COLUMN translit TEXT",
            "ALTER TABLE tokens ADD COLUMN gloss TEXT",
        ] {
            let _ = conn.execute(ddl, []);
        }
        {
            let mut stmt = conn.prepare(
                "INSERT OR IGNORE INTO books (ord, usfm, name, testament) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for b in books::BOOKS {
                stmt.execute(params![b.ord, b.usfm, b.name, b.testament])?;
            }
        }
        Ok(Store { conn })
    }

    // ----- translations ---------------------------------------------------

    pub fn upsert_translation(&self, code: &str, name: &str, license: Option<&str>) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO translations (code, name, license) VALUES (?1, ?2, ?3)
             ON CONFLICT(code) DO UPDATE SET name = excluded.name",
            params![code, name, license],
        )?;
        let id = self.conn.query_row(
            "SELECT id FROM translations WHERE code = ?1",
            params![code],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn translations(&self) -> Result<Vec<Translation>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, code, name FROM translations ORDER BY code")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Translation {
                    id: r.get(0)?,
                    code: r.get(1)?,
                    name: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn translation_by_code(&self, code: &str) -> Result<Translation> {
        self.conn
            .query_row(
                "SELECT id, code, name FROM translations WHERE code = ?1 COLLATE NOCASE",
                params![code],
                |r| {
                    Ok(Translation {
                        id: r.get(0)?,
                        code: r.get(1)?,
                        name: r.get(2)?,
                    })
                },
            )
            .map_err(|_| anyhow!("no translation with code '{}' (see `lampstand ls`)", code))
    }

    pub fn verse_count(&self, translation_id: i64) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM verses WHERE translation_id = ?1",
            params![translation_id],
            |r| r.get(0),
        )?)
    }

    pub fn max_chapter(&self, translation_id: i64, book: u32) -> Result<u32> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(MAX(chapter), 1) FROM verses
             WHERE translation_id = ?1 AND book = ?2",
            params![translation_id, book],
            |r| r.get(0),
        )?)
    }

    pub fn verse_text(&self, translation_id: i64, book: u32, chapter: u32, verse: u32) -> Option<String> {
        self.conn
            .query_row(
                "SELECT text FROM verses
                 WHERE translation_id = ?1 AND book = ?2 AND chapter = ?3 AND verse = ?4",
                params![translation_id, book, chapter, verse],
                |r| r.get(0),
            )
            .ok()
    }

    // ----- passages ---------------------------------------------------------

    /// All verses of `reference` in one translation, in canonical order.
    pub fn passage(&self, translation_id: i64, r: &Reference) -> Result<Vec<VerseRow>> {
        let book = r.book.ord;
        let map = |row: &rusqlite::Row<'_>| {
            Ok(VerseRow {
                book: row.get(0)?,
                chapter: row.get(1)?,
                verse: row.get(2)?,
                text: row.get(3)?,
            })
        };
        let base = "SELECT book, chapter, verse, text FROM verses
                    WHERE translation_id = ?1 AND book = ?2";
        let order = " ORDER BY chapter, verse";

        let rows = match (r.chapter, r.verse, r.end_chapter, r.end_verse) {
            (None, ..) => {
                let mut s = self.conn.prepare(&format!("{base}{order}"))?;
                let rows = s
                    .query_map(params![translation_id, book], map)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            }
            (Some(c), None, ec, _) => {
                let ec = ec.unwrap_or(c);
                let mut s = self
                    .conn
                    .prepare(&format!("{base} AND chapter BETWEEN ?3 AND ?4{order}"))?;
                let rows = s
                    .query_map(params![translation_id, book, c, ec], map)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            }
            (Some(c), Some(v), ec, ev) => {
                let (ec, ev) = (ec.unwrap_or(c), ev.unwrap_or(v));
                let mut s = self.conn.prepare(&format!(
                    "{base}
                     AND (chapter > ?3 OR (chapter = ?3 AND verse >= ?4))
                     AND (chapter < ?5 OR (chapter = ?5 AND verse <= ?6)){order}"
                ))?;
                let rows = s
                    .query_map(params![translation_id, book, c, v, ec, ev], map)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            }
        };
        Ok(rows)
    }

    // ----- search -------------------------------------------------------------

    pub fn search(
        &self,
        query: &str,
        translation_id: Option<i64>,
        limit: u32,
    ) -> Result<Vec<SearchHit>> {
        let sql = "
            SELECT t.code, v.book, v.chapter, v.verse,
                   snippet(verses_fts, 0, '>>', '<<', '…', 16)
            FROM verses_fts
            JOIN verses v ON v.id = verses_fts.rowid
            JOIN translations t ON t.id = v.translation_id
            WHERE verses_fts MATCH ?1
              AND (?2 IS NULL OR v.translation_id = ?2)
            ORDER BY rank
            LIMIT ?3";
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt
            .query_map(params![query, translation_id, limit], |r| {
                Ok(SearchHit {
                    translation: r.get(0)?,
                    book: r.get(1)?,
                    chapter: r.get(2)?,
                    verse: r.get(3)?,
                    snippet: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    // ----- notes (verse-anchored, CLI-facing) -----------------------------------

    pub fn add_note(&self, r: &Reference, body: &str) -> Result<i64> {
        let (Some(chapter), Some(verse)) = (r.chapter, r.verse) else {
            return Err(anyhow!(
                "notes need a specific verse (e.g. 'jn 3:16'), got '{}'",
                r
            ));
        };
        if r.end_chapter.is_some() && r.end_chapter != Some(chapter) {
            return Err(anyhow!("notes may not span chapters yet"));
        }
        self.add_note_at(r.book.ord, chapter, verse, r.end_verse, body)
    }

    /// Notes overlapping `reference`; all notes if `reference` is None.
    pub fn notes(&self, reference: Option<&Reference>) -> Result<Vec<Note>> {
        let map = |row: &rusqlite::Row<'_>| {
            Ok(Note {
                id: row.get(0)?,
                book: row.get(1)?,
                chapter: row.get(2)?,
                verse: row.get(3)?,
                verse_end: row.get(4)?,
                body: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                created_at: row.get(6)?,
            })
        };
        let sel = "SELECT id, book, chapter, verse, verse_end, body, created_at
                   FROM annotations WHERE kind = 'note'";
        let rows = match reference {
            None => {
                let mut s = self
                    .conn
                    .prepare(&format!("{sel} ORDER BY book, chapter, verse, id"))?;
                let rows = s
                    .query_map([], map)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            }
            Some(r) => {
                let c_lo = r.chapter.unwrap_or(0);
                let c_hi = r.end_chapter.or(r.chapter).unwrap_or(u32::MAX);
                let v_lo = r.verse.unwrap_or(0);
                let v_hi = r.end_verse.or(r.verse).unwrap_or(u32::MAX);
                let mut s = self.conn.prepare(&format!(
                    "{sel} AND book = ?1
                       AND chapter BETWEEN ?2 AND ?3
                       AND (?4 = 0 OR COALESCE(verse_end, verse) >= ?4)
                       AND (?5 = {umax} OR verse <= ?5)
                     ORDER BY book, chapter, verse, id",
                    umax = u32::MAX
                ))?;
                let rows = s
                    .query_map(params![r.book.ord, c_lo, c_hi, v_lo, v_hi], map)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            }
        };
        Ok(rows)
    }

    // ----- annotations (GUI-facing) ------------------------------------------

    /// All annotations (notes and highlights) in one chapter.
    pub fn chapter_annotations(&self, book: u32, chapter: u32) -> Result<Vec<Annotation>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, book, chapter, verse, verse_end, color, body, created_at
             FROM annotations WHERE book = ?1 AND chapter = ?2
             ORDER BY verse, id",
        )?;
        let rows = stmt
            .query_map(params![book, chapter], |r| {
                Ok(Annotation {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    book: r.get(2)?,
                    chapter: r.get(3)?,
                    verse: r.get(4)?,
                    verse_end: r.get(5)?,
                    color: r.get(6)?,
                    body: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
                    created_at: r.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Ids of highlights overlapping verses [lo, hi] in a chapter.
    pub fn highlights_overlapping(
        &self,
        book: u32,
        chapter: u32,
        lo: u32,
        hi: u32,
    ) -> Result<Vec<i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM annotations
             WHERE kind = 'highlight' AND book = ?1 AND chapter = ?2
               AND verse <= ?4 AND COALESCE(verse_end, verse) >= ?3",
        )?;
        let rows = stmt
            .query_map(params![book, chapter, lo, hi], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn add_highlight(
        &self,
        book: u32,
        chapter: u32,
        verse: u32,
        verse_end: Option<u32>,
        color: &str,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO annotations (kind, book, chapter, verse, verse_end, anchor, color)
             VALUES ('highlight', ?1, ?2, ?3, ?4, 'verse', ?5)",
            params![book, chapter, verse, verse_end, color],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn add_note_at(
        &self,
        book: u32,
        chapter: u32,
        verse: u32,
        verse_end: Option<u32>,
        body: &str,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO annotations (kind, book, chapter, verse, verse_end, anchor, body)
             VALUES ('note', ?1, ?2, ?3, ?4, 'verse', ?5)",
            params![book, chapter, verse, verse_end, body],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_note(&self, id: i64, body: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE annotations SET body = ?2 WHERE id = ?1",
            params![id, body],
        )?;
        Ok(())
    }

    pub fn set_annotation_color(&self, id: i64, color: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE annotations SET color = ?2 WHERE id = ?1",
            params![id, color],
        )?;
        Ok(())
    }

    pub fn delete_annotation(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM annotations WHERE id = ?1", params![id])?;
        Ok(())
    }
}

impl Store {
    // ----- tokens & lexicon (phase 4) ----------------------------------------

    pub fn chapter_tokens(&self, translation_id: i64, book: u32, chapter: u32) -> Result<Vec<Token>> {
        let mut stmt = self.conn.prepare(
            "SELECT verse, position, surface, strongs, lemma, morph, translit, gloss
             FROM tokens
             WHERE translation_id = ?1 AND book = ?2 AND chapter = ?3
             ORDER BY verse, position",
        )?;
        let rows = stmt
            .query_map(params![translation_id, book, chapter], |r| {
                Ok(Token {
                    verse: r.get(0)?,
                    position: r.get(1)?,
                    surface: r.get(2)?,
                    strongs: r.get(3)?,
                    lemma: r.get(4)?,
                    morph: r.get(5)?,
                    translit: r.get(6)?,
                    gloss: r.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn has_tokens(&self, translation_id: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM tokens WHERE translation_id = ?1)",
            params![translation_id],
            |r| r.get(0),
        )?)
    }

    pub fn lexicon_upsert(&self, e: &LexEntry) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO lexicon (strongs, lemma, translit, pos, gloss, definition)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![e.strongs, e.lemma, e.translit, e.pos, e.gloss, e.definition],
        )?;
        Ok(())
    }

    /// Look up an (extended) Strong's code: exact, then the bare number,
    /// then any suffixed entry sharing the bare number.
    pub fn lexicon_lookup(&self, code: &str) -> Result<Option<LexEntry>> {
        let map = |r: &rusqlite::Row<'_>| {
            Ok(LexEntry {
                strongs: r.get(0)?,
                lemma: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                translit: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                pos: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                gloss: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                definition: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
            })
        };
        let sel = "SELECT strongs, lemma, translit, pos, gloss, definition FROM lexicon";
        let exact = self
            .conn
            .query_row(&format!("{sel} WHERE strongs = ?1"), params![code], map);
        if let Ok(e) = exact {
            return Ok(Some(e));
        }
        // base = leading letter + digits (strip any homonym suffix)
        let base: String = {
            let mut it = code.chars();
            let mut b = String::new();
            if let Some(l) = it.next() {
                b.push(l);
            }
            b.extend(it.take_while(|c| c.is_ascii_digit()));
            b
        };
        let exact_base = self
            .conn
            .query_row(&format!("{sel} WHERE strongs = ?1"), params![base], map);
        if let Ok(e) = exact_base {
            return Ok(Some(e));
        }
        let like = self.conn.query_row(
            &format!("{sel} WHERE strongs LIKE ?1 ORDER BY strongs LIMIT 1"),
            params![format!("{}%", base)],
            map,
        );
        Ok(like.ok())
    }

    pub fn lexicon_count(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM lexicon", [], |r| r.get(0))?)
    }
}

/// Helper: human name for a book ord.
pub fn book_name(ord: u32) -> &'static str {
    books::by_ord(ord).map(|b| b.name).unwrap_or("?")
}

pub fn book_ref(ord: u32) -> Option<&'static Book> {
    books::by_ord(ord)
}
