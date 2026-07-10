//! DWM-style master/stack pane management.
//!
//! Panes live in a Vec in dwm's "attach order": the first `nmaster` panes
//! fill the master area (left, `mfact` of the width, stacked vertically);
//! the rest stack evenly in the right column. If there are no stack panes,
//! masters take the full width. New panes attach at the head (become
//! master), like dwm's spawn; `zoom` swaps the focused pane to the head.
//!
//! A pane is either scripture text in one translation, or the notes list
//! for its channel's current chapter.

use eframe::egui::{vec2, Rect};

#[derive(Clone)]
pub enum PaneKind {
    Text { translation: String },
    /// notes list; `selected` is the cursor within the list
    Notes { selected: usize },
}

#[derive(Clone)]
pub struct Pane {
    pub id: u64,
    pub kind: PaneKind,
    /// dwm-tag-like group: panes on the same channel show the same passage
    /// and scroll together (0-9)
    pub channel: u8,
}

impl Pane {
    pub fn translation(&self) -> Option<&str> {
        match &self.kind {
            PaneKind::Text { translation } => Some(translation),
            PaneKind::Notes { .. } => None,
        }
    }

    pub fn is_notes(&self) -> bool {
        matches!(self.kind, PaneKind::Notes { .. })
    }
}

pub struct Panes {
    pub list: Vec<Pane>,
    pub nmaster: usize,
    pub mfact: f32,
}

impl Panes {
    pub fn new(id: u64, translation: String) -> Self {
        Panes {
            list: vec![Pane {
                id,
                kind: PaneKind::Text { translation },
                channel: 0,
            }],
            nmaster: 1,
            mfact: 0.55,
        }
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn find(&self, id: u64) -> Option<&Pane> {
        self.list.iter().find(|p| p.id == id)
    }

    pub fn find_mut(&mut self, id: u64) -> Option<&mut Pane> {
        self.list.iter_mut().find(|p| p.id == id)
    }

    /// dwm spawn: new text pane attaches at the head (becomes master).
    pub fn spawn_text(&mut self, id: u64, translation: String, channel: u8) {
        self.list.insert(
            0,
            Pane {
                id,
                kind: PaneKind::Text { translation },
                channel,
            },
        );
    }

    /// Attach a pane at the tail (bottom of the stack) — used for the notes
    /// pane so it doesn't displace the reading master.
    pub fn attach_tail(&mut self, pane: Pane) {
        self.list.push(pane);
    }

    pub fn close(&mut self, id: u64) {
        if self.list.len() > 1 {
            self.list.retain(|p| p.id != id);
        }
    }

    /// dwm zoom: move pane to the head of the list (into the master area).
    /// If it already is the head master, swap with the next pane instead so
    /// repeated zooms toggle the top two.
    pub fn zoom(&mut self, id: u64) {
        let Some(i) = self.list.iter().position(|p| p.id == id) else { return };
        if i == 0 {
            if self.list.len() > 1 {
                self.list.swap(0, 1);
            }
        } else {
            let p = self.list.remove(i);
            self.list.insert(0, p);
        }
    }

    /// Next/previous pane in attach order (dwm Mod+j/k), wrapping.
    pub fn cycle(&self, from: u64, delta: i64) -> u64 {
        let n = self.list.len() as i64;
        let i = self
            .list
            .iter()
            .position(|p| p.id == from)
            .unwrap_or(0) as i64;
        let j = (i + delta).rem_euclid(n);
        self.list[j as usize].id
    }

    pub fn adjust_mfact(&mut self, delta: f32) {
        self.mfact = (self.mfact + delta).clamp(0.15, 0.85);
    }

    pub fn adjust_nmaster(&mut self, delta: i64) {
        let n = self.nmaster as i64 + delta;
        self.nmaster = n.clamp(1, self.list.len() as i64) as usize;
    }

    /// dwm tile(): compute each pane's rect.
    pub fn layout(&self, rect: Rect, out: &mut Vec<(u64, Rect)>) {
        const GAP: f32 = 5.0;
        let n = self.list.len();
        if n == 0 {
            return;
        }
        let m = self.nmaster.clamp(1, n);

        let column = |x: f32, w: f32, count: usize, panes: &[Pane], out: &mut Vec<(u64, Rect)>| {
            if count == 0 {
                return;
            }
            let h = (rect.height() - GAP * (count as f32 - 1.0)) / count as f32;
            for (i, p) in panes.iter().enumerate() {
                let y = rect.min.y + i as f32 * (h + GAP);
                out.push((
                    p.id,
                    Rect::from_min_size(eframe::egui::pos2(x, y), vec2(w, h)),
                ));
            }
        };

        if m >= n {
            column(rect.min.x, rect.width(), n, &self.list, out);
        } else {
            let mw = ((rect.width() - GAP) * self.mfact).max(0.0);
            let sx = rect.min.x + mw + GAP;
            let sw = (rect.max.x - sx).max(0.0);
            column(rect.min.x, mw, m, &self.list[..m], out);
            column(sx, sw, n - m, &self.list[m..], out);
        }
    }
}
