# Lampstand

A keyboard-driven Bible study tool for Linux, built for people who live in a
tiling window manager. Phases 1–4 of 6 are done: the data core + CLI, a GUI
shell with dwm-style tiling panes, channels, and a dmenu-style command
palette, verse-anchored notes & highlights, and the tagged Greek/Hebrew
originals with hover word-linking and click-through lexicons.

## Build & bootstrap

```sh
cargo build --release
sh data/fetch.sh          # downloads texts, tagged originals, lexicons, fonts
```

`fetch.sh` prints the exact ingest commands when it finishes. The English
translations (WEB, KJV, ASV) are public domain; the tagged Greek (GRC) and
Hebrew (HEB), plus the Strong's lexicons, come from STEPBible (CC BY 4.0):

```sh
cargo run --release -- ingest --format usfx  --code WEB --name "World English Bible" data/eng-web.usfx.xml
cargo run --release -- ingest --format osis  --code KJV --name "King James Version"  data/eng-kjv.osis.xml
cargo run --release -- ingest --format tagnt --code GRC --name "Greek NT (TAGNT)"  data/tagnt-Mat-Jhn.txt data/tagnt-Act-Rev.txt
cargo run --release -- ingest --format tahot --code HEB --name "Hebrew OT (TAHOT)" data/tahot-*.txt
cargo run --release -- ingest-lexicon data/tbesg.txt data/tbesh.txt
```

The database lives at `$XDG_DATA_HOME/lampstand/lampstand.db` (override with
`--db`). With the originals and lexicons it is roughly 75 MB.

## GUI

```sh
cargo build --release            # builds both `lampstand` and `lampstand-gui`
./target/release/lampstand-gui
```

All panes show the same passage; each pane has its own translation. The
layout is dwm-style master/stack: a master area on the left (`mfact` of the
width) and a stack column on the right.

| Key | Action |
|---|---|
| `Space` or `Ctrl+P` | command palette: type `jn3.16` to jump, `/text` to search, `:cmd` |
| `Ctrl+F` | palette straight into search mode |
| `Ctrl+Enter` or `Alt+Shift+Enter` | new pane in the focused pane's channel (attaches as master) |
| `Alt+Enter` | zoom: swap focused pane into master |
| `Ctrl+W` | close pane |
| `Alt+j` / `Alt+k` | focus next / previous pane |
| `Alt+h` / `Alt+l` | shrink / grow the master area |
| `Alt+i` / `Alt+d` | more / fewer master panes |
| `Ctrl+T` | cycle focused pane's translation |
| `Ctrl+H` / `Ctrl+L` | previous / next chapter |
| `j` / `k` (or arrows) | move the verse cursor; synced panes keep it visible |
| `g` / `G` | cursor to top / bottom of the chapter |
| `v` | visual mode: selection extends with the cursor, `Esc` cancels |
| `m` | toggle highlight on cursor/selection |
| `n` | note on cursor/selection (Enter saves, Esc cancels) |
| `Ctrl+N` or `:notes` | toggle this channel's notes pane |
| `PgUp` / `PgDn` | page scroll (local to the focused pane) |
| `Alt+1..9`, `Alt+0` | set focused pane's channel |
| `F1` | key reference |

In the notes pane: `j/k` move, `Enter` jumps to the note's verse, `e` edits,
`d d` deletes. `:hl green` (yellow/green/blue/red/purple) recolors or creates
a highlight. Annotations are verse-anchored, so they show in every
translation. Export everything with `lampstand note export notes.md`.

Palette commands: `:new` `:zoom` `:close` `:t KJV` `:sync` (toggle linked
scrolling) `:help` `:q`.

Linked scrolling follows the selected verse: panes on the same channel
scroll just enough to keep the cursor verse visible, so parallel
translations stay aligned even when their verse lengths differ.

## Original languages

Set a pane's translation to `GRC` or `HEB` (`:t GRC`, `:t HEB`, or cycle with
`Ctrl+T`) to read the tagged Greek NT or Hebrew OT. These panes render one
word at a time:

- **Hover** a word to see its gloss, transliteration, and decoded morphology
  (`aorist active indicative, 3rd singular`, not `V-AAI-3S`). Every word in
  the channel that shares its Strong's number lights up at the same time, so
  putting a Greek pane beside another Greek pane — or beside itself across a
  parallel passage — shows the repetitions at a glance.
- **Click** a word to open its lexicon entry (lemma, transliteration, part of
  speech, gloss, and a fuller definition). `Esc` closes the popup.

Two honest limitations in this version:

- **English word-linking is not wired up yet.** The hover link keys on
  Strong's numbers, and our public-domain English texts (WEB, ASV) carry no
  Strong's tags, so hovering a Greek word highlights other Greek words but not
  the English. Cross-language linking waits on a tagged English text or
  word-alignment data (a later phase); verse-level sync, notes, and highlights
  work in original-language panes today.
- **Hebrew is shown unpointed and letter-reversed by necessity.** egui has no
  bidirectional text or complex-script shaping, so the Hebrew pane strips the
  niqqud/cantillation marks and lays the consonants out right-to-left by hand.
  It is readable and correctly linked, but it is not typographically polished
  Hebrew. Greek is first-class. (If you have a Hebrew-shaping path you like,
  this is the seam to improve.)

Rendering Greek and Hebrew needs fonts with those glyphs; `fetch.sh` stages
Noto Sans and Noto Sans Hebrew in `data/fonts`, and the GUI loads any
`.ttf`/`.otf` it finds there (or in `$XDG_DATA_HOME/lampstand/fonts`) as
fallback faces at startup.

## CLI usage

```sh
lampstand get "jn3.16"                 # all translations, interleaved
lampstand get "rom 8:28-30" -t WEB     # one translation
lampstand get "gen 1:1-2:3" -t KJV     # cross-chapter ranges work
lampstand get "1co13" --blocks         # per-translation blocks
lampstand get "jn 3:16" -t GRC         # tagged Greek (needs GRC ingested)
lampstand search "living water"        # FTS5 full-text search
lampstand lex G26                      # look up a Strong's number (G26 = ἀγάπη)
lampstand lex H7225                    # Hebrew works too (H7225 = רֵאשִׁית)
lampstand note add "jn 3:16" "houtos = manner, not degree"
lampstand note ls "john 3"
lampstand ls                           # ingested translations
lampstand books                        # book abbreviations the parser knows
```

The reference parser accepts `John 3:16`, `jn3.16`, `1co13`, `II Cor 5.17`,
`ps 1-3`, `first john 4:8`, and unambiguous prefixes of any book name.

## Design decisions that matter later

**Annotations anchor to the original language.** The `annotations` table
supports two anchor kinds: `verse` (what the CLI writes today) and `token`.
Token anchors will reference original-language word ids (e.g. ἠγάπησεν in
John 3:16), and word-alignment data maps those to each English translation's
words. That is how a comment on a sub-verse selection survives switching
translations — and it is the same data that powers Logos-style hover
highlighting between English and Greek/Hebrew. The `tokens` table exists now
(empty) so phase 4/5 need no schema migration.

**Everything is keyed to a canonical 66-book table** (`src/books.rs`), so
translations from different sources with different naming conventions line up.

**FTS5 is trigger-maintained**, so search stays consistent through
re-ingestion.

## Roadmap

1. **Data core + CLI** — this. ✅
2. **GUI shell** — egui; splittable panes, command palette, parallel
   translations with verse-synced scrolling. ✅
3. **Notes & highlights in the GUI** — verse cursor, visual selection,
   highlights, notes pane, Markdown export. ✅
4. **Original languages** — ingest STEPBible TAGNT/TAHOT (CC BY 4.0: tagged
   Greek/Hebrew with Strong's, lemma, morphology) into `tokens`;
   hover-highlight words sharing a Strong's number across panes;
   click-through to the STEPBible brief lexicons (TBESG/TBESH). ✅
   *English↔original word-linking still pending a tagged English text or
   alignment data; Hebrew renders unpointed pending complex-script shaping.*
5. **Word-level annotations** (token anchors) + presentation mode: a
   transparent draw-over-the-window overlay, `Esc` to clear, nothing stored.
6. **Commentaries** (Matthew Henry, Gill, Barnes, JFB, Calvin — public
   domain) and a SWORD module importer for the wider CrossWire library.

## Source formats

| Format | Flag | Notes |
|---|---|---|
| USFX | `--format usfx` | eBible.org XML; footnotes/cross-refs stripped |
| OSIS | `--format osis` | SWORD ecosystem XML; milestone and container verses |
| chapters-json | `--format chapters-json` | 66 books in canonical order, `{abbrev, chapters:[[...]]}` |
| TAGNT | `--format tagnt` | STEPBible tagged Greek NT; fills `tokens` (Strong's, lemma, morph) |
| TAHOT | `--format tahot` | STEPBible tagged Hebrew OT; fills `tokens`; multiple files per call |

`ingest` takes several source files in one call (the tagged originals ship
split across files); `ingest-lexicon` loads TBESG/TBESH lexicon files.

Public-domain English texts are fetched from
[seven1m/open-bibles](https://github.com/seven1m/open-bibles) and
[thiagobodruk/bible](https://github.com/thiagobodruk/bible). The tagged
originals and lexicons are from
[STEPBible-Data](https://github.com/STEPBible/STEPBible-Data) (CC BY 4.0);
fonts are Noto (SIL OFL).

## Toolchain note

`Cargo.lock` pins some transitive dependencies so the project builds on
Rust 1.75. On a newer toolchain everything works as-is; feel free to
`cargo update` if you're on current stable.

## License

MIT (code). Texts retain their own (public domain) status.
