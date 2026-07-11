//! Lampstand GUI — phases 2+3: master/stack panes, channels, annotations.
//!
//! A verse cursor (j/k, g/G) drives everything: annotation targets it, and
//! panes on the same channel scroll to keep the selected verse visible.
//! `v` starts a visual selection, `m` toggles a highlight, `n` writes a
//! note (top bar). Notes live in a notes pane (Ctrl+N / :notes).

mod morph;
mod palette;
mod panes;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use eframe::egui::text::{CCursor, LayoutJob, TextFormat};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::text_selection::CCursorRange;
use eframe::egui::{
    self, Align, Color32, FontId, Key, Label, Modifiers, Rect, RichText, Stroke,
};

use lampstand::books;
use lampstand::refparse::Reference;
use lampstand::store::{book_name, Annotation, LexEntry, Store, Token, VerseRow};

use palette::{Action, Palette};
use panes::{Pane, PaneKind, Panes};

const ALT_SHIFT: Modifiers = Modifiers {
    ctrl: false,
    shift: true,
    alt: true,
    mac_cmd: false,
    command: false,
};

const HL_COLORS: [&str; 5] = ["yellow", "green", "blue", "red", "purple"];

fn hl_fill(name: &str) -> Color32 {
    match name {
        "green" => Color32::from_rgb(28, 60, 36),
        "blue" => Color32::from_rgb(26, 46, 76),
        "red" => Color32::from_rgb(76, 32, 32),
        "purple" => Color32::from_rgb(56, 34, 74),
        _ => Color32::from_rgb(72, 62, 22), // yellow (default)
    }
}

/// Positive = scroll down.
enum ScrollCmd {
    Page(f32),
}

#[derive(Clone, Copy)]
struct Channel {
    /// false until a pane lands here; a fresh channel copies the passage of
    /// the pane that first switches onto it
    used: bool,
    book: u32,
    chapter: u32,
    /// verse cursor: annotation target and the sync anchor for the channel
    cursor: u32,
    /// visual-mode anchor; selection = cursor..=sel_start (either order)
    sel_start: Option<u32>,
    /// highlighted verse range from the last jump
    hl: Option<(u32, u32)>,
    /// scroll panes of this channel to this verse this frame (top-aligned)
    scroll_to: Option<u32>,
}

impl Default for Channel {
    fn default() -> Self {
        Channel {
            used: false,
            book: 43, // John
            chapter: 1,
            cursor: 1,
            sel_start: None,
            hl: None,
            scroll_to: None,
        }
    }
}

/// The note-entry bar (create or edit).
struct NoteInput {
    editing: Option<i64>,
    book: u32,
    chapter: u32,
    verse: u32,
    verse_end: Option<u32>,
    text: String,
    /// place the text cursor at the end when the bar opens
    place_cursor: bool,
}

struct LexPopup {
    code: String,
    entry: Option<LexEntry>,
}

struct App {
    store: Store,
    tids: HashMap<String, i64>,
    codes: Vec<String>,

    panes: Panes,
    next_id: u64,
    focus: u64,
    pane_rects: Vec<(u64, Rect)>,

    channels: [Channel; 10],
    /// chapter text, keyed (translation, book, chapter)
    cache: HashMap<(String, u32, u32), Rc<Vec<VerseRow>>>,
    /// chapter annotations, keyed (book, chapter); cleared on any edit
    ann_cache: HashMap<(u32, u32), Rc<Vec<Annotation>>>,
    /// word tokens for tagged texts, keyed (translation, book, chapter)
    tok_cache: HashMap<(String, u32, u32), Rc<Vec<Token>>>,
    /// Strong's codes under the mouse (last frame / being built this frame)
    hover_strongs: Option<String>,
    hover_next: Option<String>,
    lex_popup: Option<LexPopup>,
    /// scroll offset per pane id (explicit, so keyboard scrolling does not
    /// depend on egui's hover-based scroll routing)
    offsets: HashMap<u64, f32>,
    /// max scroll offset per pane id (clamp: no scrolling past the end)
    offsets_max: HashMap<u64, f32>,

    palette: Palette,
    note_input: Option<NoteInput>,
    /// annotation id armed for deletion (press d twice)
    pending_delete: Option<i64>,
    sync: bool,
    pending_scroll: Option<ScrollCmd>,
    /// the focused channel's cursor moved this frame: panes on that channel
    /// scroll minimally to keep the selected verse visible
    cursor_moved: bool,
    show_help: bool,
    status: String,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, db: PathBuf) -> Self {
        install_fonts(&cc.egui_ctx);
        let store = match Store::open(&db) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("lampstand-gui: {:#}", e);
                std::process::exit(1);
            }
        };
        let translations = store.translations().unwrap_or_default();
        let mut codes: Vec<String> = translations.iter().map(|t| t.code.clone()).collect();
        codes.sort_by_key(|c| (c != "WEB", c.clone()));
        let tids: HashMap<String, i64> =
            translations.into_iter().map(|t| (t.code, t.id)).collect();
        let first = codes.first().cloned().unwrap_or_default();

        App {
            store,
            tids,
            codes,
            panes: Panes::new(1, first),
            next_id: 1,
            focus: 1,
            pane_rects: Vec::new(),
            channels: {
                let mut chs = [Channel::default(); 10];
                chs[0].used = true;
                chs
            },
            cache: HashMap::new(),
            ann_cache: HashMap::new(),
            tok_cache: HashMap::new(),
            hover_strongs: None,
            hover_next: None,
            lex_popup: None,
            offsets: HashMap::new(),
            offsets_max: HashMap::new(),
            palette: Palette::default(),
            note_input: None,
            pending_delete: None,
            sync: true,
            pending_scroll: None,
            cursor_moved: false,
            show_help: false,
            status: String::new(),
        }
    }

    fn focused_pane(&self) -> Option<&Pane> {
        self.panes.find(self.focus)
    }

    fn focused_channel(&self) -> u8 {
        self.focused_pane().map(|p| p.channel).unwrap_or(0)
    }

    fn focused_translation(&self) -> Option<String> {
        self.focused_pane()
            .and_then(|p| p.translation().map(|s| s.to_string()))
    }

    /// Any translation usable for the focused channel (for cursor movement
    /// and chapter extents): the focused pane's, else the first text pane on
    /// the channel, else the first ingested.
    fn channel_translation(&self, chan: u8) -> Option<String> {
        if let Some(t) = self
            .focused_pane()
            .filter(|p| p.channel == chan)
            .and_then(|p| p.translation())
        {
            return Some(t.to_string());
        }
        self.panes
            .list
            .iter()
            .find(|p| p.channel == chan && !p.is_notes())
            .and_then(|p| p.translation().map(|s| s.to_string()))
            .or_else(|| self.codes.first().cloned())
    }

    /// Jump the focused pane's channel.
    fn jump(&mut self, book: u32, chapter: u32, verse: Option<u32>, verse_end: Option<u32>) {
        let ch = &mut self.channels[self.focused_channel() as usize];
        ch.used = true;
        ch.book = book;
        ch.chapter = chapter.max(1);
        ch.cursor = verse.unwrap_or(1);
        ch.sel_start = None;
        ch.hl = verse.map(|v| (v, verse_end.unwrap_or(v)));
        ch.scroll_to = Some(verse.unwrap_or(1));
    }

    fn chapter_nav(&mut self, delta: i64) {
        let chan = self.focused_channel();
        let Some(code) = self.channel_translation(chan) else { return };
        let Some(tid) = self.tids.get(&code).copied() else { return };
        let ch = self.channels[chan as usize];
        let max = self.store.max_chapter(tid, ch.book).unwrap_or(1) as i64;
        let c = (ch.chapter as i64 + delta).clamp(1, max) as u32;
        if c != ch.chapter {
            self.jump(ch.book, c, None, None);
        }
    }

    fn verses_for(&mut self, code: &str, book: u32, chapter: u32) -> Rc<Vec<VerseRow>> {
        let key = (code.to_string(), book, chapter);
        if !self.cache.contains_key(&key) {
            let rows = (|| {
                let tid = *self.tids.get(code)?;
                let r = Reference {
                    book: books::by_ord(book)?,
                    chapter: Some(chapter),
                    verse: None,
                    end_chapter: None,
                    end_verse: None,
                };
                self.store.passage(tid, &r).ok()
            })()
            .unwrap_or_default();
            self.cache.insert(key.clone(), Rc::new(rows));
        }
        self.cache.get(&key).unwrap().clone()
    }

    fn tokens_for(&mut self, code: &str, book: u32, chapter: u32) -> Rc<Vec<Token>> {
        let key = (code.to_string(), book, chapter);
        if !self.tok_cache.contains_key(&key) {
            let rows = self
                .tids
                .get(code)
                .and_then(|tid| self.store.chapter_tokens(*tid, book, chapter).ok())
                .unwrap_or_default();
            self.tok_cache.insert(key.clone(), Rc::new(rows));
        }
        self.tok_cache.get(&key).unwrap().clone()
    }

    fn open_lexicon(&mut self, code: &str) {
        let entry = self.store.lexicon_lookup(code).ok().flatten();
        self.lex_popup = Some(LexPopup {
            code: code.to_string(),
            entry,
        });
    }

    fn anns_for(&mut self, book: u32, chapter: u32) -> Rc<Vec<Annotation>> {
        let key = (book, chapter);
        if !self.ann_cache.contains_key(&key) {
            let rows = self.store.chapter_annotations(book, chapter).unwrap_or_default();
            self.ann_cache.insert(key, Rc::new(rows));
        }
        self.ann_cache.get(&key).unwrap().clone()
    }

    fn chapter_notes(&mut self, book: u32, chapter: u32) -> Vec<Annotation> {
        self.anns_for(book, chapter)
            .iter()
            .filter(|a| a.kind == "note")
            .cloned()
            .collect()
    }

    /// Selection range (lo, hi) on the focused channel: visual selection if
    /// active, else just the cursor verse.
    fn selection(&self) -> (u32, u32) {
        let ch = self.channels[self.focused_channel() as usize];
        match ch.sel_start {
            Some(s) => (s.min(ch.cursor), s.max(ch.cursor)),
            None => (ch.cursor, ch.cursor),
        }
    }

    /// Move the verse cursor, clamped to the chapter's verses. Panes on the
    /// channel follow the cursor, so there is no scrolling past the end.
    fn move_cursor(&mut self, delta: i64) {
        let chan = self.focused_channel();
        let Some(code) = self.channel_translation(chan) else { return };
        let ch = self.channels[chan as usize];
        let verses = self.verses_for(&code, ch.book, ch.chapter);
        if verses.is_empty() {
            return;
        }
        let idx = verses
            .iter()
            .position(|v| v.verse >= ch.cursor)
            .unwrap_or(verses.len() - 1) as i64;
        let new = (idx + delta).clamp(0, verses.len() as i64 - 1) as usize;
        self.channels[chan as usize].cursor = verses[new].verse;
        self.cursor_moved = true;
    }

    /// g / G: cursor to the first / last verse of the chapter.
    fn cursor_edge(&mut self, last: bool) {
        let chan = self.focused_channel();
        let Some(code) = self.channel_translation(chan) else { return };
        let ch = self.channels[chan as usize];
        let verses = self.verses_for(&code, ch.book, ch.chapter);
        if verses.is_empty() {
            return;
        }
        let idx = if last { verses.len() - 1 } else { 0 };
        self.channels[chan as usize].cursor = verses[idx].verse;
        self.cursor_moved = true;
    }

    /// `m` (or `:hl COLOR`): toggle/recolor highlights over the selection.
    fn toggle_highlight(&mut self, color: Option<&str>) {
        let chan = self.focused_channel() as usize;
        let ch = self.channels[chan];
        let (lo, hi) = self.selection();
        let overlapping = self
            .store
            .highlights_overlapping(ch.book, ch.chapter, lo, hi)
            .unwrap_or_default();
        let result = match color {
            Some(c) if !overlapping.is_empty() => overlapping
                .iter()
                .try_for_each(|id| self.store.set_annotation_color(*id, c)),
            Some(c) => self
                .store
                .add_highlight(ch.book, ch.chapter, lo, (hi != lo).then_some(hi), c)
                .map(|_| ()),
            None if !overlapping.is_empty() => overlapping
                .iter()
                .try_for_each(|id| self.store.delete_annotation(*id)),
            None => self
                .store
                .add_highlight(ch.book, ch.chapter, lo, (hi != lo).then_some(hi), "yellow")
                .map(|_| ()),
        };
        if let Err(e) = result {
            self.status = format!("highlight failed: {}", e);
        }
        self.ann_cache.clear();
        self.channels[chan].sel_start = None;
    }

    /// `n`: open the note bar for the selection.
    fn open_note_input(&mut self) {
        let chan = self.focused_channel() as usize;
        let ch = self.channels[chan];
        let (lo, hi) = self.selection();
        self.note_input = Some(NoteInput {
            editing: None,
            book: ch.book,
            chapter: ch.chapter,
            verse: lo,
            verse_end: (hi != lo).then_some(hi),
            text: String::new(),
            place_cursor: true,
        });
        self.channels[chan].sel_start = None;
    }

    fn toggle_notes_pane(&mut self) {
        let chan = self.focused_channel();
        if let Some(id) = self
            .panes
            .list
            .iter()
            .find(|p| p.is_notes() && p.channel == chan)
            .map(|p| p.id)
        {
            if self.panes.len() > 1 {
                self.panes.close(id);
                self.offsets.remove(&id);
                if self.focus == id {
                    self.focus = self.panes.list[0].id;
                }
            }
        } else {
            self.next_id += 1;
            self.panes.attach_tail(Pane {
                id: self.next_id,
                kind: PaneKind::Notes { selected: 0 },
                channel: chan,
            });
            self.focus = self.next_id;
        }
    }

    /// dwm spawn: new text pane becomes master, inheriting the focused
    /// pane's channel and a sensible translation.
    fn do_spawn(&mut self) {
        let chan = self.focused_channel();
        let t = self.channel_translation(chan).unwrap_or_default();
        self.next_id += 1;
        self.panes.spawn_text(self.next_id, t, chan);
        self.focus = self.next_id;
    }

    fn do_close(&mut self) {
        if self.panes.len() > 1 {
            let next = self.panes.cycle(self.focus, 1);
            self.offsets.remove(&self.focus);
            self.panes.close(self.focus);
            self.focus = next;
        }
    }

    fn cycle_translation(&mut self) {
        if self.codes.is_empty() {
            return;
        }
        let codes = self.codes.clone();
        if let Some(p) = self.panes.find_mut(self.focus) {
            if let PaneKind::Text { translation } = &mut p.kind {
                let i = codes.iter().position(|c| c == translation).unwrap_or(0);
                *translation = codes[(i + 1) % codes.len()].clone();
            }
        }
    }

    // ----- notes-pane operations -------------------------------------------

    fn notes_pane_selected(&mut self) -> Option<(usize, Annotation)> {
        let (chan, sel) = match self.focused_pane() {
            Some(Pane {
                kind: PaneKind::Notes { selected },
                channel,
                ..
            }) => (*channel, *selected),
            _ => return None,
        };
        let ch = self.channels[chan as usize];
        let notes = self.chapter_notes(ch.book, ch.chapter);
        if notes.is_empty() {
            return None;
        }
        let i = sel.min(notes.len() - 1);
        Some((i, notes[i].clone()))
    }

    fn notes_pane_move(&mut self, delta: i64) {
        let chan = self.focused_channel();
        let ch = self.channels[chan as usize];
        let len = self.chapter_notes(ch.book, ch.chapter).len();
        if let Some(p) = self.panes.find_mut(self.focus) {
            if let PaneKind::Notes { selected } = &mut p.kind {
                let i = (*selected as i64 + delta).clamp(0, (len as i64 - 1).max(0));
                *selected = i as usize;
            }
        }
        self.pending_delete = None;
    }

    fn notes_pane_jump(&mut self) {
        if let Some((_, n)) = self.notes_pane_selected() {
            let chan = self.focused_channel() as usize;
            let ch = &mut self.channels[chan];
            ch.cursor = n.verse;
            ch.hl = Some((n.verse, n.verse_end.unwrap_or(n.verse)));
            ch.scroll_to = Some(n.verse);
        }
    }

    fn notes_pane_edit(&mut self) {
        if let Some((_, n)) = self.notes_pane_selected() {
            self.note_input = Some(NoteInput {
                editing: Some(n.id),
                book: n.book,
                chapter: n.chapter,
                verse: n.verse,
                verse_end: n.verse_end,
                text: n.body.clone(),
                place_cursor: true,
            });
        }
    }

    fn notes_pane_delete(&mut self) {
        if let Some((_, n)) = self.notes_pane_selected() {
            if self.pending_delete == Some(n.id) {
                if let Err(e) = self.store.delete_annotation(n.id) {
                    self.status = format!("delete failed: {}", e);
                }
                self.pending_delete = None;
                self.ann_cache.clear();
            } else {
                self.pending_delete = Some(n.id);
            }
        }
    }

    // ----- actions & keys ------------------------------------------------------

    fn apply(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::Jump {
                book,
                chapter,
                verse,
                verse_end,
            } => self.jump(book, chapter, verse, verse_end),
            Action::SetTranslation(code) => {
                if self.tids.contains_key(&code) {
                    if let Some(p) = self.panes.find_mut(self.focus) {
                        if let PaneKind::Text { translation } = &mut p.kind {
                            *translation = code;
                        }
                    }
                } else {
                    self.status = format!(
                        "no translation '{}' (have: {})",
                        code,
                        self.codes.join(", ")
                    );
                }
            }
            Action::NewPane => self.do_spawn(),
            Action::Zoom => self.panes.zoom(self.focus),
            Action::ClosePane => self.do_close(),
            Action::NotesPane => self.toggle_notes_pane(),
            Action::SetHlColor(c) => {
                if HL_COLORS.contains(&c.as_str()) {
                    self.toggle_highlight(Some(&c));
                } else {
                    self.status = format!("colors: {}", HL_COLORS.join(", "));
                }
            }
            Action::ToggleSync => self.sync = !self.sync,
            Action::Help => self.show_help = true,
            Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        if self.palette.open || self.note_input.is_some() {
            return;
        }

        // ':' and '/' open the palette pre-filled. They arrive as text
        // events (shifted keys), not as Key presses we could consume.
        let typed: Vec<String> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| {
                    if let egui::Event::Text(t) = e {
                        Some(t.clone())
                    } else {
                        None
                    }
                })
                .collect()
        });
        let mut open_palette: Option<&str> = None;
        if typed.iter().any(|t| t == ":") {
            open_palette = Some(":");
        } else if typed.iter().any(|t| t == "/") {
            open_palette = Some("/");
        }

        let focused_is_notes = self.focused_pane().map(|p| p.is_notes()).unwrap_or(false);

        ctx.input_mut(|i| {
            // dwm binds: Alt is the Mod key.
            if i.consume_key(Modifiers::ALT, Key::Enter) {
                self.panes.zoom(self.focus);
            }
            if i.consume_key(Modifiers::CTRL, Key::Enter)
                || i.consume_key(ALT_SHIFT, Key::Enter)
            {
                self.do_spawn();
            }
            if i.consume_key(Modifiers::CTRL, Key::W) {
                self.do_close();
            }
            if i.consume_key(Modifiers::CTRL, Key::N) {
                self.toggle_notes_pane();
            }

            if i.consume_key(Modifiers::ALT, Key::J) {
                self.focus = self.panes.cycle(self.focus, 1);
            }
            if i.consume_key(Modifiers::ALT, Key::K) {
                self.focus = self.panes.cycle(self.focus, -1);
            }

            if i.consume_key(Modifiers::ALT, Key::H) {
                self.panes.adjust_mfact(-0.05);
            }
            if i.consume_key(Modifiers::ALT, Key::L) {
                self.panes.adjust_mfact(0.05);
            }
            if i.consume_key(Modifiers::ALT, Key::I) {
                self.panes.adjust_nmaster(1);
            }
            if i.consume_key(Modifiers::ALT, Key::D) {
                self.panes.adjust_nmaster(-1);
            }

            // Alt+1..9, Alt+0: set focused pane's channel (dwm tags).
            // A never-used channel inherits the pane's current passage.
            for (key, n) in [
                (Key::Num1, 1u8),
                (Key::Num2, 2),
                (Key::Num3, 3),
                (Key::Num4, 4),
                (Key::Num5, 5),
                (Key::Num6, 6),
                (Key::Num7, 7),
                (Key::Num8, 8),
                (Key::Num9, 9),
                (Key::Num0, 0),
            ] {
                if i.consume_key(Modifiers::ALT, key) {
                    let cur = self.focused_channel() as usize;
                    if let Some(p) = self.panes.find_mut(self.focus) {
                        if !self.channels[n as usize].used {
                            self.channels[n as usize] = self.channels[cur];
                        }
                        self.channels[n as usize].used = true;
                        p.channel = n;
                    }
                }
            }

            // palette: Space (dmenu-style) or Ctrl+P; Ctrl+F = search mode
            if i.consume_key(Modifiers::NONE, Key::Space)
                || i.consume_key(Modifiers::CTRL, Key::P)
            {
                open_palette = Some("");
            }
            if i.consume_key(Modifiers::CTRL, Key::F) {
                open_palette = Some("/");
            }

            if i.consume_key(Modifiers::CTRL, Key::T) {
                self.cycle_translation();
            }
            if i.consume_key(Modifiers::CTRL, Key::H) {
                self.chapter_nav(-1);
            }
            if i.consume_key(Modifiers::CTRL, Key::L) {
                self.chapter_nav(1);
            }

            // per-kind keys
            if focused_is_notes {
                if i.consume_key(Modifiers::NONE, Key::J)
                    || i.consume_key(Modifiers::NONE, Key::ArrowDown)
                {
                    self.notes_pane_move(1);
                }
                if i.consume_key(Modifiers::NONE, Key::K)
                    || i.consume_key(Modifiers::NONE, Key::ArrowUp)
                {
                    self.notes_pane_move(-1);
                }
                if i.consume_key(Modifiers::NONE, Key::Enter) {
                    self.notes_pane_jump();
                }
                if i.consume_key(Modifiers::NONE, Key::E) {
                    self.notes_pane_edit();
                }
                if i.consume_key(Modifiers::NONE, Key::D) {
                    self.notes_pane_delete();
                }
            } else {
                // verse cursor
                if i.consume_key(Modifiers::NONE, Key::J)
                    || i.consume_key(Modifiers::NONE, Key::ArrowDown)
                {
                    self.move_cursor(1);
                }
                if i.consume_key(Modifiers::NONE, Key::K)
                    || i.consume_key(Modifiers::NONE, Key::ArrowUp)
                {
                    self.move_cursor(-1);
                }
                // g / G: top / bottom of chapter
                if i.consume_key(Modifiers::SHIFT, Key::G) {
                    self.cursor_edge(true);
                }
                if i.consume_key(Modifiers::NONE, Key::G) {
                    self.cursor_edge(false);
                }
                if i.consume_key(Modifiers::NONE, Key::V) {
                    let chan = self.focused_channel() as usize;
                    let ch = &mut self.channels[chan];
                    ch.sel_start = match ch.sel_start {
                        Some(_) => None,
                        None => Some(ch.cursor),
                    };
                }
                if i.consume_key(Modifiers::NONE, Key::M) {
                    self.toggle_highlight(None);
                }
                if i.consume_key(Modifiers::NONE, Key::N) {
                    self.open_note_input();
                }
            }

            // page scrolling (either kind; local to the focused pane)
            if i.consume_key(Modifiers::NONE, Key::PageDown) {
                self.pending_scroll = Some(ScrollCmd::Page(1.0));
            }
            if i.consume_key(Modifiers::NONE, Key::PageUp) {
                self.pending_scroll = Some(ScrollCmd::Page(-1.0));
            }

            if i.consume_key(Modifiers::NONE, Key::Escape) {
                if self.lex_popup.is_some() {
                    self.lex_popup = None;
                } else {
                    let chan = self.focused_channel() as usize;
                    self.channels[chan].sel_start = None;
                    self.pending_delete = None;
                }
            }

            if i.consume_key(Modifiers::NONE, Key::F1) {
                self.show_help = !self.show_help;
            }
        });

        if let Some(prefix) = open_palette {
            self.palette.open_with(prefix);
        }
    }

    // ----- rendering -----------------------------------------------------------

    fn render_pane(&mut self, ui: &mut egui::Ui, id: u64, rect: Rect) {
        let focused = id == self.focus;
        let Some(pane) = self.panes.find(id) else { return };
        let kind = pane.kind.clone();
        let chan = pane.channel;
        let ch = self.channels[chan as usize];

        let accent = Color32::from_rgb(122, 162, 247);
        let stroke = if focused {
            Stroke::new(1.5, accent)
        } else {
            Stroke::new(1.0, Color32::from_gray(58))
        };
        ui.painter().rect_filled(rect, 4.0, Color32::from_gray(22));
        ui.painter().rect_stroke(rect, 4.0, stroke);

        let inner = rect.shrink(10.0);
        let mut ui = ui.child_ui(inner, egui::Layout::top_down(Align::Min));

        // header
        let (title, chip) = match &kind {
            PaneKind::Text { translation } => (
                format!("{} {}", book_name(ch.book), ch.chapter),
                format!("{} · {}", translation, chan),
            ),
            PaneKind::Notes { .. } => (
                format!("Notes — {} {}", book_name(ch.book), ch.chapter),
                format!("notes · {}", chan),
            ),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).strong().size(14.0));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let chip = if focused {
                    RichText::new(chip).strong().color(accent)
                } else {
                    RichText::new(chip).weak()
                };
                ui.label(chip.monospace());
            });
        });
        ui.add_space(4.0);

        match kind {
            PaneKind::Text { translation } => {
                self.render_text_body(&mut ui, id, focused, chan, &translation, inner)
            }
            PaneKind::Notes { selected } => {
                self.render_notes_body(&mut ui, id, focused, chan, selected, inner)
            }
        }
    }

    fn scroll_area_for(&mut self, id: u64, inner: Rect) -> egui::ScrollArea {
        let mut area = egui::ScrollArea::vertical()
            .id_source(("pane", id))
            .auto_shrink([false, false]);
        if id == self.focus {
            if let Some(cmd) = self.pending_scroll.take() {
                let cur = self.offsets.get(&id).copied().unwrap_or(0.0);
                let max = self.offsets_max.get(&id).copied().unwrap_or(f32::MAX);
                let ScrollCmd::Page(sign) = cmd;
                let delta = sign * (inner.height() - 60.0).max(60.0);
                area = area.vertical_scroll_offset((cur + delta).clamp(0.0, max));
            }
        }
        area
    }

    fn record_scroll(&mut self, id: u64, out: &egui::scroll_area::ScrollAreaOutput<()>) {
        self.offsets.insert(id, out.state.offset.y);
        let max = (out.content_size.y - out.inner_rect.height()).max(0.0);
        self.offsets_max.insert(id, max);
    }

    fn render_text_body(
        &mut self,
        ui: &mut egui::Ui,
        id: u64,
        focused: bool,
        chan: u8,
        code: &str,
        inner: Rect,
    ) {
        let ch = self.channels[chan as usize];
        let verses = self.verses_for(code, ch.book, ch.chapter);
        let anns = self.anns_for(ch.book, ch.chapter);

        let accent = Color32::from_rgb(122, 162, 247);
        let jump_hl = ch.hl;
        let scroll_to = ch.scroll_to;
        let cursor = ch.cursor;
        let (sel_lo, sel_hi) = match ch.sel_start {
            Some(s) => (s.min(cursor), s.max(cursor)),
            None => (0, 0),
        };
        let sel_active = ch.sel_start.is_some();

        // The selected verse is the sync anchor: when the focused channel's
        // cursor moves, every pane on that channel (the focused one always;
        // the others when sync is on) scrolls minimally to keep it visible.
        let follow_cursor = self.cursor_moved
            && chan == self.focused_channel()
            && (focused || self.sync);

        let tokens = self.tokens_for(code, ch.book, ch.chapter);
        let rtl = tokens.first().map(|t| is_hebrew(&t.surface)).unwrap_or(false);
        let hover_now = self.hover_strongs.clone();
        let mut hover_capture: Option<String> = None;
        let mut clicked_code: Option<String> = None;

        let area = self.scroll_area_for(id, inner);
        let out = area.show(ui, |ui| {
            if verses.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("(no text here in this translation)").weak());
            }

            let mut ti = 0usize;
            for v in verses.iter() {
                while ti < tokens.len() && tokens[ti].verse < v.verse {
                    ti += 1;
                }
                let start = ti;
                while ti < tokens.len() && tokens[ti].verse == v.verse {
                    ti += 1;
                }
                let toks = &tokens[start..ti];

                let noted = anns
                    .iter()
                    .any(|a| a.kind == "note" && a.covers(v.verse));
                let user_hl = anns
                    .iter()
                    .filter(|a| a.kind == "highlight" && a.covers(v.verse))
                    .last()
                    .map(|a| hl_fill(a.color.as_deref().unwrap_or("yellow")));
                let jump_hit =
                    matches!(jump_hl, Some((a, b)) if v.verse >= a && v.verse <= b);
                let selected = focused && sel_active && v.verse >= sel_lo && v.verse <= sel_hi;

                let fill = if selected {
                    Some(Color32::from_rgb(40, 52, 76))
                } else if let Some(c) = user_hl {
                    Some(c)
                } else if jump_hit {
                    Some(Color32::from_rgb(52, 48, 30))
                } else {
                    None
                };

                if !toks.is_empty() {
                    // word-by-word rendering (tagged original-language text)
                    let frame = egui::Frame::none()
                        .fill(fill.unwrap_or(Color32::TRANSPARENT))
                        .rounding(3.0)
                        .inner_margin(3.0);
                    let resp = frame
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 5.0);
                            let mut words = |ui: &mut egui::Ui| {
                                ui.add(Label::new(
                                    RichText::new(format!("{}", v.verse))
                                        .size(10.5)
                                        .color(Color32::from_gray(120)),
                                ));
                                if noted {
                                    ui.add(Label::new(
                                        RichText::new("●")
                                            .size(9.0)
                                            .color(Color32::from_rgb(230, 170, 100)),
                                    ));
                                }
                                for t in toks {
                                    let disp = if rtl {
                                        heb_display(&t.surface)
                                    } else {
                                        t.surface.clone()
                                    };
                                    // `.wrap(false)` is essential: in a
                                    // wrapping left-to-right layout, a wrapping
                                    // Label reports a response rect that starts
                                    // at the pane's left edge and spans the line
                                    // (egui label.rs), so painting it would fill
                                    // far beyond the word. Disabling wrap makes
                                    // the rect the exact glyph box; single words
                                    // never need to wrap internally anyway, and
                                    // the layout still wraps between words.
                                    let r = ui.add(
                                        Label::new(
                                            RichText::new(disp)
                                                .size(17.5)
                                                .color(Color32::from_gray(228)),
                                        )
                                        .wrap(false)
                                        .sense(egui::Sense::click()),
                                    );
                                    if shares(&t.strongs, &hover_now) {
                                        ui.painter().rect_filled(
                                            r.rect.expand2(egui::vec2(2.0, 1.0)),
                                            3.0,
                                            Color32::from_rgba_unmultiplied(
                                                122, 162, 247, 42,
                                            ),
                                        );
                                    }
                                    if r.hovered() {
                                        hover_capture = t.strongs.clone();
                                    }
                                    r.clone().on_hover_ui(|ui| {
                                        ui.set_max_width(320.0);
                                        if let Some(g) = &t.gloss {
                                            ui.label(RichText::new(g).strong());
                                        }
                                        if let Some(tr) = &t.translit {
                                            ui.label(RichText::new(tr).italics().weak());
                                        }
                                        if let Some(m) = &t.morph {
                                            ui.label(morph::human(m));
                                        }
                                        if let Some(s) = &t.strongs {
                                            ui.label(
                                                RichText::new(format!("{} · click for lexicon", s))
                                                    .weak()
                                                    .small(),
                                            );
                                        }
                                    });
                                    if r.clicked() {
                                        clicked_code = t
                                            .strongs
                                            .as_ref()
                                            .and_then(|s| s.split_whitespace().next())
                                            .map(String::from);
                                    }
                                }
                            };
                            if rtl {
                                ui.with_layout(
                                    egui::Layout::right_to_left(Align::TOP)
                                        .with_main_wrap(true),
                                    |ui| words(ui),
                                );
                            } else {
                                ui.horizontal_wrapped(|ui| words(ui));
                            }
                        })
                        .response;

                    if v.verse == cursor {
                        if focused {
                            let r = resp.rect;
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    egui::pos2(r.left() - 7.0, r.top()),
                                    egui::vec2(3.0, r.height()),
                                ),
                                1.0,
                                accent,
                            );
                        }
                        if follow_cursor {
                            resp.scroll_to_me(None);
                        }
                    }
                    if scroll_to == Some(v.verse) {
                        resp.scroll_to_me(Some(Align::TOP));
                    }
                    ui.add_space(3.0);
                    continue;
                }

                let mut job = LayoutJob::default();
                if noted {
                    job.append(
                        "● ",
                        0.0,
                        TextFormat {
                            font_id: FontId::proportional(9.0),
                            color: Color32::from_rgb(230, 170, 100),
                            valign: Align::TOP,
                            ..Default::default()
                        },
                    );
                }
                job.append(
                    &format!("{} ", v.verse),
                    0.0,
                    TextFormat {
                        font_id: FontId::proportional(10.5),
                        color: Color32::from_gray(120),
                        valign: Align::TOP,
                        ..Default::default()
                    },
                );
                job.append(
                    &v.text,
                    2.0,
                    TextFormat {
                        font_id: FontId::proportional(16.0),
                        color: Color32::from_gray(215),
                        ..Default::default()
                    },
                );

                let resp = match fill {
                    Some(c) => {
                        egui::Frame::none()
                            .fill(c)
                            .rounding(3.0)
                            .inner_margin(3.0)
                            .show(ui, |ui| ui.add(Label::new(job).wrap(true)))
                            .inner
                    }
                    None => ui.add(Label::new(job).wrap(true)),
                };

                if v.verse == cursor {
                    // verse cursor: accent bar in the left margin of the
                    // focused pane
                    if focused {
                        let r = resp.rect;
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                egui::pos2(r.left() - 7.0, r.top()),
                                egui::vec2(3.0, r.height()),
                            ),
                            1.0,
                            accent,
                        );
                    }
                    if follow_cursor {
                        resp.scroll_to_me(None); // minimal scroll, clamped
                    }
                }

                if scroll_to == Some(v.verse) {
                    resp.scroll_to_me(Some(Align::TOP));
                }
                ui.add_space(3.0);
            }
        });
        self.record_scroll(id, &out);
        if hover_capture.is_some() {
            self.hover_next = hover_capture;
        }
        if let Some(c) = clicked_code {
            self.open_lexicon(&c);
        }
    }

    fn render_notes_body(
        &mut self,
        ui: &mut egui::Ui,
        id: u64,
        focused: bool,
        chan: u8,
        selected: usize,
        inner: Rect,
    ) {
        let ch = self.channels[chan as usize];
        let notes = self.chapter_notes(ch.book, ch.chapter);
        let pending = self.pending_delete;

        // clamp stored selection
        if !notes.is_empty() && selected >= notes.len() {
            if let Some(p) = self.panes.find_mut(id) {
                if let PaneKind::Notes { selected } = &mut p.kind {
                    *selected = notes.len() - 1;
                }
            }
        }
        let selected = selected.min(notes.len().saturating_sub(1));

        let mut clicked: Option<usize> = None;
        let area = self.scroll_area_for(id, inner);
        let out = area.show(ui, |ui| {
            if notes.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("no notes in this chapter — press n on a verse")
                        .weak(),
                );
                return;
            }
            for (i, n) in notes.iter().enumerate() {
                let hi = n.verse_end.unwrap_or(n.verse);
                let span = if hi != n.verse {
                    format!("{}:{}-{}", n.chapter, n.verse, hi)
                } else {
                    format!("{}:{}", n.chapter, n.verse)
                };
                let mut body = n.body.replace('\n', " ");
                if body.chars().count() > 90 {
                    body = body.chars().take(90).collect::<String>() + "…";
                }
                let mut label = format!("{}  {}", span, body);
                if pending == Some(n.id) {
                    label += "   (d again to delete)";
                }
                let is_sel = focused && i == selected;
                let text = if pending == Some(n.id) {
                    RichText::new(label).color(Color32::from_rgb(230, 120, 110))
                } else {
                    RichText::new(label)
                };
                if ui.selectable_label(is_sel, text).clicked() {
                    clicked = Some(i);
                }
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new("Enter jump · e edit · d delete · j/k move")
                    .weak()
                    .small(),
            );
        });
        self.record_scroll(id, &out);

        if let Some(i) = clicked {
            if let Some(p) = self.panes.find_mut(id) {
                if let PaneKind::Notes { selected } = &mut p.kind {
                    *selected = i;
                }
            }
        }
    }

    /// The note-entry bar (top panel).
    fn show_note_input(&mut self, ctx: &egui::Context) {
        let Some(ni) = &mut self.note_input else { return };
        let mut save = false;
        let cancel = ctx.input(|i| i.key_pressed(Key::Escape));

        egui::TopBottomPanel::top("note_input").show(ctx, |ui| {
            ui.add_space(2.0);
            let hi = ni.verse_end.unwrap_or(ni.verse);
            let span = if hi != ni.verse {
                format!("{}:{}-{}", ni.chapter, ni.verse, hi)
            } else {
                format!("{}:{}", ni.chapter, ni.verse)
            };
            let what = if ni.editing.is_some() { "Edit note" } else { "Note" };
            ui.label(
                RichText::new(format!("{} @ {} {}", what, book_name(ni.book), span)).strong(),
            );
            let resp = ui.add(
                egui::TextEdit::singleline(&mut ni.text)
                    .hint_text("note text — Enter saves, Esc cancels")
                    .desired_width(f32::INFINITY)
                    .lock_focus(true),
            );
            resp.request_focus();

            // When the bar opens, place the text cursor at the end (egui
            // otherwise reuses the cursor position from the previous edit).
            if ni.place_cursor {
                let end = CCursor::new(ni.text.chars().count());
                let mut state =
                    TextEditState::load(ui.ctx(), resp.id).unwrap_or_default();
                state
                    .cursor
                    .set_char_range(Some(CCursorRange::one(end)));
                state.store(ui.ctx(), resp.id);
                ni.place_cursor = false;
            }

            if ctx.input(|i| i.key_pressed(Key::Enter)) {
                save = true;
            }
            ui.add_space(2.0);
        });

        if save {
            let ni = self.note_input.take().unwrap();
            let result = match ni.editing {
                Some(id) => self.store.update_note(id, ni.text.trim()),
                None => self
                    .store
                    .add_note_at(ni.book, ni.chapter, ni.verse, ni.verse_end, ni.text.trim())
                    .map(|_| ()),
            };
            if let Err(e) = result {
                self.status = format!("note failed: {}", e);
            }
            self.ann_cache.clear();
        } else if cancel {
            self.note_input = None;
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_keys(ctx);

        // Top bars first (they are panels): note input, or the palette.
        // Their actions must land before the panes render so scroll-to-verse
        // applies to every pane in the channel this same frame.
        if self.note_input.is_some() {
            self.show_note_input(ctx);
        } else if self.palette.open {
            if let Some(action) = self.palette.show(ctx, &self.store) {
                self.status.clear();
                self.apply(action, ctx);
            }
        }

        let fch = self.focused_channel();
        let fc = self.channels[fch as usize];
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let t = self
                    .focused_translation()
                    .unwrap_or_else(|| "notes".to_string());
                ui.label(
                    RichText::new(format!(
                        "{} {}:{} · {} · ch{}",
                        book_name(fc.book),
                        fc.chapter,
                        fc.cursor,
                        t,
                        fch
                    ))
                    .strong(),
                );
                if fc.sel_start.is_some() {
                    ui.label(RichText::new("· VISUAL").color(Color32::from_rgb(230, 170, 100)));
                }
                ui.label(RichText::new(if self.sync { "· sync" } else { "· nosync" }).weak());
                if !self.status.is_empty() {
                    ui.label(
                        RichText::new(&self.status).color(Color32::from_rgb(230, 170, 100)),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("Space palette · v select · m highlight · n note · F1 help")
                            .weak()
                            .small(),
                    );
                });
            });
        });

        egui::CentralPanel::default()
            .frame(egui::Frame::none().inner_margin(6.0).fill(Color32::from_gray(15)))
            .show(ctx, |ui| {
                if self.codes.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            "No translations ingested yet.\n\nRun:  sh data/fetch.sh\nthen the `lampstand ingest` commands in the README,\nand restart.",
                        );
                    });
                    return;
                }

                let rect = ui.max_rect();
                let mut rects = Vec::new();
                self.panes.layout(rect, &mut rects);
                self.pane_rects = rects.clone();

                if let Some(pos) = ctx.input(|i| {
                    if i.pointer.primary_pressed() {
                        i.pointer.interact_pos()
                    } else {
                        None
                    }
                }) {
                    if let Some((id, _)) = rects.iter().find(|(_, r)| r.contains(pos)) {
                        self.focus = *id;
                    }
                }

                for (id, r) in rects {
                    self.render_pane(ui, id, r);
                }
            });

        if self.show_help {
            let mut open = self.show_help;
            egui::Window::new("Lampstand keys")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.monospace(
                        "Space / Ctrl+P / :  command palette (references, /search, :commands)\n\
                         / or Ctrl+F    palette in search mode\n\
                         j / k          move verse cursor (synced panes follow it)\n\
                         g / G          cursor to top / bottom of chapter\n\
                         v              visual mode: extend selection with j/k, Esc cancels\n\
                         m              toggle highlight on cursor/selection\n\
                         n              note on cursor/selection (Enter saves)\n\
                         :hl green      recolor/create highlight (yellow green blue red purple)\n\
                         Ctrl+N / :notes  toggle the notes pane for this channel\n\
                         in notes pane: j/k move · Enter jump · e edit · d d delete\n\
                         Ctrl+Enter     new pane in the focused pane's channel  [also Alt+Shift+Enter]\n\
                         Alt+Enter      zoom: swap focused pane into master\n\
                         Ctrl+W         close pane\n\
                         Alt+j / k      focus next / previous pane\n\
                         Alt+h / l      shrink / grow master area\n\
                         Alt+i / d      more / fewer master panes\n\
                         Alt+1..9, 0    set focused pane's channel (keeps its passage)\n\
                         Ctrl+T         cycle focused pane's translation\n\
                         Ctrl+H / L     previous / next chapter\n\
                         PgUp / PgDn    page scroll (local to the pane)\n\
                         :t GRC / :t HEB  Greek / Hebrew pane (hover a word to link,\n\
                                          click for the lexicon, Esc closes it)\n\
                         :sync · :t KJV · :q",
                    );
                });
            self.show_help = open;
        }

        if let Some(p) = &self.lex_popup {
            let title = p
                .entry
                .as_ref()
                .map(|e| e.lemma.clone())
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| p.code.clone());
            let mut open = true;
            egui::Window::new(RichText::new(title).size(19.0))
                .id(egui::Id::new("lexicon_popup"))
                .open(&mut open)
                .collapsible(false)
                .default_width(430.0)
                .show(ctx, |ui| match &p.entry {
                    Some(e) => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&e.strongs).monospace().weak());
                            if !e.translit.is_empty() {
                                ui.label(RichText::new(&e.translit).italics());
                            }
                            if !e.pos.is_empty() {
                                ui.label(RichText::new(&e.pos).monospace().weak().small());
                            }
                        });
                        if !e.gloss.is_empty() {
                            ui.label(RichText::new(&e.gloss).strong());
                        }
                        ui.separator();
                        egui::ScrollArea::vertical()
                            .max_height(330.0)
                            .show(ui, |ui| {
                                ui.label(&e.definition);
                            });
                        ui.add_space(2.0);
                        ui.label(RichText::new("Esc closes").weak().small());
                    }
                    None => {
                        ui.label(format!(
                            "no lexicon entry for {} — run `lampstand ingest-lexicon` (see README)",
                            p.code
                        ));
                    }
                });
            if !open {
                self.lex_popup = None;
            }
        }

        for ch in self.channels.iter_mut() {
            ch.scroll_to = None;
        }
        self.cursor_moved = false;
        self.hover_strongs = self.hover_next.take();
    }
}

/// Load user fonts (Greek/Hebrew coverage) from ./data/fonts and
/// $XDG_DATA_HOME/lampstand/fonts, appended as fallbacks after egui's
/// defaults so the base look is unchanged.
fn install_fonts(ctx: &egui::Context) {
    use eframe::egui::{FontData, FontDefinitions, FontFamily};
    let mut dirs: Vec<PathBuf> = vec![PathBuf::from("data/fonts")];
    if let Some(parent) = Store::default_path().parent() {
        dirs.push(parent.join("fonts"));
    }
    let mut fonts = FontDefinitions::default();
    let mut added: Vec<String> = Vec::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let ok_ext = p
                .extension()
                .and_then(|x| x.to_str())
                .map(|x| x.eq_ignore_ascii_case("ttf") || x.eq_ignore_ascii_case("otf"))
                .unwrap_or(false);
            let Some(name) = p.file_stem().and_then(|s| s.to_str()).map(String::from) else {
                continue;
            };
            if !ok_ext || added.contains(&name) {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&p) {
                fonts
                    .font_data
                    .insert(name.clone(), FontData::from_owned(bytes));
                added.push(name);
            }
        }
    }
    if added.is_empty() {
        return;
    }
    for fam in [FontFamily::Proportional, FontFamily::Monospace] {
        let list = fonts.families.entry(fam).or_default();
        for n in &added {
            list.push(n.clone());
        }
    }
    ctx.set_fonts(fonts);
}

fn is_hebrew(s: &str) -> bool {
    s.chars().any(|c| ('\u{0590}'..='\u{05FF}').contains(&c))
}

/// Hebrew for display: strip pointing/cantillation (egui has no complex
/// text shaping, so marks render badly) and reverse the remaining letters
/// (egui has no bidi; inside a right-to-left layout this yields correct
/// visual order). Maqaf (־) is kept.
fn heb_display(s: &str) -> String {
    s.chars()
        .filter(|c| {
            let u = *c as u32;
            !(0x0591..=0x05C7).contains(&u) || u == 0x05BE
        })
        .rev()
        .collect()
}

/// Do two space-separated Strong's lists share a code?
fn shares(a: &Option<String>, b: &Option<String>) -> bool {
    let (Some(a), Some(b)) = (a, b) else { return false };
    a.split_whitespace()
        .any(|x| b.split_whitespace().any(|y| x == y))
}

fn main() -> Result<(), eframe::Error> {
    let mut db = Store::default_path();
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--db") {
        if let Some(p) = args.get(i + 1) {
            db = PathBuf::from(p);
        }
    }

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 860.0])
            .with_min_inner_size([640.0, 400.0])
            .with_app_id("lampstand"),
        ..Default::default()
    };
    eframe::run_native(
        "Lampstand",
        native_options,
        Box::new(move |cc| Box::new(App::new(cc, db))),
    )
}
