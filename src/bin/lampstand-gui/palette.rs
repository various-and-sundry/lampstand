//! The command palette — the dmenu of the app, rendered as a bar across
//! the top of the window.
//!
//! One input box, three modes by prefix:
//!
//! * bare text  -> reference jump ("jn3.16", "rom 8:28-30"), with live
//!   parse preview;
//! * `/query`   -> incremental full-text search, arrow keys to pick a hit;
//! * `:command` -> `:new` `:zoom` `:close` `:notes` `:hl COLOR` `:t KJV`
//!   `:sync` `:help` `:q`.

use eframe::egui::{self, Color32, Key, RichText, TextEdit};
use lampstand::refparse;
use lampstand::store::{book_name, Store};

pub enum Action {
    Jump {
        book: u32,
        chapter: u32,
        verse: Option<u32>,
        verse_end: Option<u32>,
    },
    SetTranslation(String),
    NewPane,
    Zoom,
    ClosePane,
    NotesPane,
    SetHlColor(String),
    ToggleSync,
    Help,
    Quit,
}

struct Hit {
    book: u32,
    chapter: u32,
    verse: u32,
    label: String,
}

#[derive(Default)]
pub struct Palette {
    pub open: bool,
    input: String,
    selected: usize,
    hits: Vec<Hit>,
    last_query: String,
    msg: Option<String>,
}

impl Palette {
    pub fn open_with(&mut self, prefix: &str) {
        self.open = true;
        self.input = prefix.to_string();
        self.selected = 0;
        self.hits.clear();
        self.last_query.clear();
        self.msg = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, store: &Store) -> Option<Action> {
        let mut action: Option<Action> = None;
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));

        // dmenu-style bar across the top of the window
        egui::TopBottomPanel::top("cmd_palette").show(ctx, |ui| {
            ui.add_space(2.0);

            let resp = ui.add(
                TextEdit::singleline(&mut self.input)
                    .hint_text("reference · /search · :command")
                    .desired_width(f32::INFINITY)
                    .lock_focus(true),
            );
            resp.request_focus();

            let (down, up) = ctx.input(|i| {
                (
                    i.key_pressed(Key::ArrowDown),
                    i.key_pressed(Key::ArrowUp),
                )
            });
            if down {
                self.selected += 1;
            }
            if up {
                self.selected = self.selected.saturating_sub(1);
            }

            // Note: not `resp.lost_focus()` — we re-request focus every
            // frame, which cancels egui's lost-focus signal. The palette
            // is modal, so any Enter means submit.
            let entered = ctx.input(|i| i.key_pressed(Key::Enter));
            let text = self.input.trim().to_string();

            if let Some(q) = text.strip_prefix('/') {
                self.search_mode(ui, store, q, entered, &mut action);
            } else if let Some(cmd) = text.strip_prefix(':') {
                self.command_mode(ui, cmd, entered, &mut action);
            } else {
                self.reference_mode(ui, &text, entered, &mut action);
            }

            if let Some(m) = &self.msg {
                ui.label(RichText::new(m).color(Color32::from_rgb(230, 130, 120)));
            }
            ui.add_space(2.0);
        });

        if action.is_some() {
            close = true;
        }
        if close {
            self.open = false;
        }
        action
    }

    fn reference_mode(
        &mut self,
        ui: &mut egui::Ui,
        text: &str,
        entered: bool,
        action: &mut Option<Action>,
    ) {
        if text.is_empty() {
            ui.label(
                RichText::new("e.g.  jn3.16   rom 8:28-30   ps 1-3")
                    .weak()
                    .small(),
            );
            return;
        }
        match refparse::parse(text) {
            Ok(r) => {
                ui.label(
                    RichText::new(format!("→ {}", r))
                        .color(Color32::from_rgb(140, 200, 140)),
                );
                if entered {
                    *action = Some(Action::Jump {
                        book: r.book.ord,
                        chapter: r.chapter.unwrap_or(1),
                        verse: r.verse,
                        verse_end: r.end_verse,
                    });
                }
            }
            Err(e) => {
                ui.label(RichText::new(format!("{}", e)).weak().small());
                if entered {
                    self.msg = Some(format!("{}", e));
                }
            }
        }
    }

    fn search_mode(
        &mut self,
        ui: &mut egui::Ui,
        store: &Store,
        q: &str,
        entered: bool,
        action: &mut Option<Action>,
    ) {
        if q != self.last_query {
            self.last_query = q.to_string();
            self.selected = 0;
            self.hits.clear();
            if q.len() >= 2 {
                if let Ok(hits) = store.search(q, None, 12) {
                    self.hits = hits
                        .into_iter()
                        .map(|h| Hit {
                            book: h.book,
                            chapter: h.chapter,
                            verse: h.verse,
                            label: format!(
                                "{} {}:{}  [{}]  {}",
                                book_name(h.book),
                                h.chapter,
                                h.verse,
                                h.translation,
                                h.snippet.replace(">>", "").replace("<<", "")
                            ),
                        })
                        .collect();
                }
            }
        }
        if self.hits.is_empty() {
            ui.label(
                RichText::new("type to search all translations…")
                    .weak()
                    .small(),
            );
            return;
        }
        self.selected = self.selected.min(self.hits.len() - 1);
        let mut clicked: Option<usize> = None;
        for (i, h) in self.hits.iter().enumerate() {
            if ui.selectable_label(i == self.selected, &h.label).clicked() {
                clicked = Some(i);
            }
        }
        let pick = if entered { Some(self.selected) } else { clicked };
        if let Some(i) = pick {
            let h = &self.hits[i];
            *action = Some(Action::Jump {
                book: h.book,
                chapter: h.chapter,
                verse: Some(h.verse),
                verse_end: None,
            });
        }
    }

    fn command_mode(
        &mut self,
        ui: &mut egui::Ui,
        cmd: &str,
        entered: bool,
        action: &mut Option<Action>,
    ) {
        ui.label(
            RichText::new("new · zoom · close · notes · hl COLOR · t CODE · sync · help · q")
                .weak()
                .small(),
        );
        if !entered {
            return;
        }
        let mut it = cmd.split_whitespace();
        match it.next().unwrap_or("") {
            "new" | "split" | "sp" => *action = Some(Action::NewPane),
            "zoom" => *action = Some(Action::Zoom),
            "close" => *action = Some(Action::ClosePane),
            "notes" => *action = Some(Action::NotesPane),
            "sync" => *action = Some(Action::ToggleSync),
            "help" => *action = Some(Action::Help),
            "q" | "quit" => *action = Some(Action::Quit),
            "hl" | "highlight" => match it.next() {
                Some(color) => *action = Some(Action::SetHlColor(color.to_lowercase())),
                None => self.msg = Some("usage: :hl yellow|green|blue|red|purple".to_string()),
            },
            "t" | "translation" => match it.next() {
                Some(code) => *action = Some(Action::SetTranslation(code.to_uppercase())),
                None => self.msg = Some("usage: :t CODE  (see :help)".to_string()),
            },
            other => self.msg = Some(format!("unknown command ':{}'", other)),
        }
    }
}
