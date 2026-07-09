//! Lampstand GUI — phase 2 shell (master/stack layout, channels).
//!
//! Panes are grouped into channels 0-9 (dwm tags, roughly): panes on the
//! same channel show the same passage and scroll together; different
//! channels are independent. Jumps from the palette act on the focused
//! pane's channel. A pane switching onto an unused channel brings its
//! current passage with it.

mod palette;
mod panes;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use eframe::egui::{
    self, Align, Color32, FontId, Key, Label, Modifiers, Rect, RichText, Stroke,
};
use eframe::egui::text::{LayoutJob, TextFormat};

use lampstand::books;
use lampstand::refparse::Reference;
use lampstand::store::{book_name, Store, VerseRow};

use palette::{Action, Palette};
use panes::Panes;

const ALT_SHIFT: Modifiers = Modifiers {
    ctrl: false,
    shift: true,
    alt: true,
    mac_cmd: false,
    command: false,
};

/// Positive = scroll down.
enum ScrollCmd {
    Lines(f32),
    Page(f32),
}

#[derive(Clone, Copy)]
struct Channel {
    /// false until a pane lands here; a fresh channel copies the passage of
    /// the pane that first switches onto it
    used: bool,
    book: u32,
    chapter: u32,
    /// highlighted verse range from the last jump
    hl: Option<(u32, u32)>,
    /// scroll panes of this channel to this verse this frame
    scroll_to: Option<u32>,
    /// top visible verse of the focused pane (sync target)
    anchor: Option<u32>,
}

impl Default for Channel {
    fn default() -> Self {
        Channel {
            used: false,
            book: 43, // John
            chapter: 1,
            hl: None,
            scroll_to: None,
            anchor: None,
        }
    }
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
    /// scroll offset per pane id (explicit, so keyboard scrolling does not
    /// depend on egui's hover-based scroll routing)
    offsets: HashMap<u64, f32>,

    palette: Palette,
    sync: bool,
    pending_scroll: Option<ScrollCmd>,
    show_help: bool,
    status: String,
}

impl App {
    fn new(_cc: &eframe::CreationContext<'_>, db: PathBuf) -> Self {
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
            offsets: HashMap::new(),
            palette: Palette::default(),
            sync: true,
            pending_scroll: None,
            show_help: false,
            status: String::new(),
        }
    }

    fn focused_pane(&self) -> Option<&panes::Pane> {
        self.panes.find(self.focus)
    }

    fn focused_channel(&self) -> u8 {
        self.focused_pane().map(|p| p.channel).unwrap_or(0)
    }

    fn focused_translation(&self) -> String {
        self.focused_pane()
            .map(|p| p.translation.clone())
            .unwrap_or_default()
    }

    /// Jump the focused pane's channel.
    fn jump(&mut self, book: u32, chapter: u32, verse: Option<u32>, verse_end: Option<u32>) {
        let ch = &mut self.channels[self.focused_channel() as usize];
        ch.used = true;
        ch.book = book;
        ch.chapter = chapter.max(1);
        ch.hl = verse.map(|v| (v, verse_end.unwrap_or(v)));
        ch.scroll_to = Some(verse.unwrap_or(1));
        ch.anchor = None;
    }

    fn chapter_nav(&mut self, delta: i64) {
        let code = self.focused_translation();
        let Some(tid) = self.tids.get(&code).copied() else { return };
        let ch = self.channels[self.focused_channel() as usize];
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

    /// dwm spawn: new pane becomes master, inheriting the focused pane's
    /// channel and translation.
    fn do_spawn(&mut self) {
        self.next_id += 1;
        let (t, ch) = self
            .focused_pane()
            .map(|p| (p.translation.clone(), p.channel))
            .unwrap_or_else(|| (self.codes.first().cloned().unwrap_or_default(), 0));
        self.panes.spawn(self.next_id, t, ch);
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
        if let Some(p) = self.panes.find_mut(self.focus) {
            let i = self
                .codes
                .iter()
                .position(|c| *c == p.translation)
                .unwrap_or(0);
            p.translation = self.codes[(i + 1) % self.codes.len()].clone();
        }
    }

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
                        p.translation = code;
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
            Action::ToggleSync => self.sync = !self.sync,
            Action::Help => self.show_help = true,
            Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        if self.palette.open {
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

            // palette
            if i.consume_key(Modifiers::CTRL, Key::P) || i.consume_key(Modifiers::NONE, Key::G)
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

            // scrolling (focused pane; positive = down)
            if i.consume_key(Modifiers::NONE, Key::J)
                || i.consume_key(Modifiers::NONE, Key::ArrowDown)
            {
                self.pending_scroll = Some(ScrollCmd::Lines(64.0));
            }
            if i.consume_key(Modifiers::NONE, Key::K)
                || i.consume_key(Modifiers::NONE, Key::ArrowUp)
            {
                self.pending_scroll = Some(ScrollCmd::Lines(-64.0));
            }
            if i.consume_key(Modifiers::NONE, Key::PageDown)
                || i.consume_key(Modifiers::NONE, Key::Space)
            {
                self.pending_scroll = Some(ScrollCmd::Page(1.0));
            }
            if i.consume_key(Modifiers::NONE, Key::PageUp) {
                self.pending_scroll = Some(ScrollCmd::Page(-1.0));
            }

            if i.consume_key(Modifiers::NONE, Key::F1) {
                self.show_help = !self.show_help;
            }
        });

        if let Some(prefix) = open_palette {
            self.palette.open_with(prefix);
        }
    }

    fn render_pane(&mut self, ui: &mut egui::Ui, id: u64, rect: Rect) {
        let focused = id == self.focus;
        let Some(pane) = self.panes.find(id) else { return };
        let code = pane.translation.clone();
        let chan = pane.channel;
        let ch = self.channels[chan as usize];
        let verses = self.verses_for(&code, ch.book, ch.chapter);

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
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} {}", book_name(ch.book), ch.chapter))
                    .strong()
                    .size(14.0),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let chip = format!("{} · {}", code, chan);
                let chip = if focused {
                    RichText::new(chip).strong().color(accent)
                } else {
                    RichText::new(chip).weak()
                };
                ui.label(chip.monospace());
            });
        });
        ui.add_space(4.0);

        // body
        let hl = ch.hl;
        let scroll_to = ch.scroll_to;
        let follow = self.sync && !focused;
        let anchor = ch.anchor;
        let mut new_anchor: Option<u32> = None;

        let mut area = egui::ScrollArea::vertical()
            .id_source(("pane", id))
            .auto_shrink([false, false]);

        // keyboard scrolling: explicit offsets, independent of mouse hover
        if focused {
            if let Some(cmd) = self.pending_scroll.take() {
                let cur = self.offsets.get(&id).copied().unwrap_or(0.0);
                let delta = match cmd {
                    ScrollCmd::Lines(d) => d,
                    ScrollCmd::Page(sign) => sign * (inner.height() - 60.0).max(60.0),
                };
                area = area.vertical_scroll_offset((cur + delta).max(0.0));
            }
        }

        let out = area.show(&mut ui, |ui| {
            if verses.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("(no text here in this translation)").weak());
            }

            let mut rows: Vec<(u32, egui::Response)> = Vec::with_capacity(verses.len());
            for v in verses.iter() {
                let highlighted = matches!(hl, Some((a, b)) if v.verse >= a && v.verse <= b);

                let mut job = LayoutJob::default();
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

                let resp = if highlighted {
                    egui::Frame::none()
                        .fill(Color32::from_rgb(58, 52, 26))
                        .rounding(3.0)
                        .inner_margin(3.0)
                        .show(ui, |ui| ui.add(Label::new(job).wrap(true)))
                        .inner
                } else {
                    ui.add(Label::new(job).wrap(true))
                };

                if scroll_to == Some(v.verse) {
                    resp.scroll_to_me(Some(Align::TOP));
                }
                rows.push((v.verse, resp));
                ui.add_space(3.0);
            }

            // top visible verse (sync target within the channel)
            let top_y = ui.clip_rect().top() + 4.0;
            let top = rows
                .iter()
                .find(|(_, r)| r.rect.bottom() > top_y)
                .map(|(v, _)| *v);

            if focused {
                new_anchor = top;
            } else if follow && scroll_to.is_none() {
                if let (Some(a), Some(t)) = (anchor, top) {
                    if a != t {
                        if let Some((_, r)) = rows.iter().find(|(v, _)| *v == a) {
                            r.scroll_to_me(Some(Align::TOP));
                        }
                    }
                }
            }
        });
        self.offsets.insert(id, out.state.offset.y);

        if focused {
            self.channels[chan as usize].anchor = new_anchor;
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_keys(ctx);

        // Palette first: it is a top panel (dmenu-style bar), and its
        // actions must land before the panes render so scroll-to-verse
        // applies to every pane in the channel this same frame.
        if self.palette.open {
            if let Some(action) = self.palette.show(ctx, &self.store) {
                self.status.clear();
                self.apply(action, ctx);
            }
        }

        let fch = self.focused_channel();
        let fc = self.channels[fch as usize];
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} {} · {} · ch{}",
                        book_name(fc.book),
                        fc.chapter,
                        self.focused_translation(),
                        fch
                    ))
                    .strong(),
                );
                ui.label(RichText::new(if self.sync { "· sync" } else { "· nosync" }).weak());
                if !self.status.is_empty() {
                    ui.label(
                        RichText::new(&self.status).color(Color32::from_rgb(230, 170, 100)),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("g palette · Ctrl+Enter new pane · Alt+j/k focus · F1 help")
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
                        "g / Ctrl+P / :  command palette (references, /search, :commands)\n\
                         / or Ctrl+F    palette in search mode\n\
                         Ctrl+Enter     new pane in the focused pane's channel  [also Alt+Shift+Enter]\n\
                         Alt+Enter      zoom: swap focused pane into master\n\
                         Ctrl+W         close pane\n\
                         Alt+j / k      focus next / previous pane\n\
                         Alt+h / l      shrink / grow master area\n\
                         Alt+i / d      more / fewer master panes\n\
                         Alt+1..9, 0    set focused pane's channel\n\
                         Ctrl+T         cycle focused pane's translation\n\
                         Ctrl+H / L     previous / next chapter\n\
                         j k, arrows    scroll · Space/PgUp/PgDn page\n\
                         :sync          toggle linked scrolling\n\
                         :t KJV         set focused pane's translation\n\
                         :q             quit\n\
                         \n\
                         Panes on the same channel show the same passage and\n\
                         scroll together; other channels are independent. A\n\
                         pane moved to an unused channel keeps its passage.",
                    );
                });
            self.show_help = open;
        }

        for ch in self.channels.iter_mut() {
            ch.scroll_to = None;
        }
    }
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
