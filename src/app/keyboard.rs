//! On-screen keyboard: multi-touch and sliding over the keys (glissando).
//!
//! Slint forwards only one finger, so with the winit backend the raw touch events are
//! taken before Slint sees them: touches that start on the keyboard are handled here,
//! all others go to Slint as usual. Mouse input (and the KMS backend) arrives through
//! the keyboard's own TouchArea as `keyboard-pointer`.

use std::collections::HashMap;

use slint::winit_030::EventResult;
use slint::winit_030::winit::event::{TouchPhase, WindowEvent};

use slint::ComponentHandle;

use super::{APP, App};
use crate::{AppState, Page};

/// Finger id used for the mouse.
const MOUSE: u64 = u64::MAX;

pub struct ScreenKeyboard {
    /// Keyboard rectangle in logical window coordinates (x, y, width, height).
    rect: (f32, f32, f32, f32),
    white_notes: Vec<u8>,
    /// (position in white-key widths, note)
    black_keys: Vec<(f32, u8)>,
    /// Visible range: first white key (index from the lowest) and number of white keys.
    first_white: f32,
    white_count: f32,
    /// Fingers that started on the keyboard and the key each one holds (if any).
    fingers: HashMap<u64, Option<u8>>,
    counts: [u8; 128],
}

impl ScreenKeyboard {
    pub fn new(lowest: u8, highest: u8) -> ScreenKeyboard {
        let mut white_notes = Vec::new();
        let mut black_keys = Vec::new();
        for note in lowest..=highest {
            if matches!(note % 12, 1 | 3 | 6 | 8 | 10) {
                black_keys.push((white_notes.len() as f32 - 0.31, note));
            } else {
                white_notes.push(note);
            }
        }
        let white_count = white_notes.len() as f32;
        ScreenKeyboard {
            rect: (0.0, 0.0, 0.0, 0.0),
            white_notes,
            black_keys,
            first_white: 0.0,
            white_count,
            fingers: HashMap::new(),
            counts: [0; 128],
        }
    }

    pub fn set_rect(&mut self, x: f32, y: f32, w: f32, h: f32, first_white: f32, white_count: f32) {
        self.rect = (x, y, w, h);
        self.first_white = first_white.max(0.0);
        self.white_count = white_count.max(1.0);
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        let (rx, ry, w, h) = self.rect;
        w > 0.0 && x >= rx && x < rx + w && y >= ry && y < ry + h
    }

    /// The note under a point given relative to the keyboard (same geometry as
    /// `PianoKeyboard` in ui/widgets.slint).
    fn note_at(&self, x: f32, y: f32) -> Option<u8> {
        let (_, _, w, h) = self.rect;
        let kw = (w - 8.0) / self.white_count;
        if kw <= 0.0 {
            return None;
        }
        // Position in white-key widths from the lowest key.
        let (kx, ky) = (x - 4.0 + self.first_white * kw, y - 4.0);
        let key_h = h - 8.0;
        if ky < key_h * 0.62 {
            if let Some(&(_, note)) = self.black_keys.iter().find(|(pos, _)| kx >= pos * kw && kx < (pos + 0.62) * kw) {
                return Some(note);
            }
        }
        let i = (kx / kw).floor().clamp(0.0, self.white_notes.len() as f32 - 1.0) as usize;
        self.white_notes.get(i).copied()
    }
}

impl App {
    fn keyboard_visible(&self) -> bool {
        let busy = self.ui().is_some_and(|ui| {
            let s = ui.global::<AppState>();
            s.get_loading() || s.get_confirm_open() || s.get_save_open() || s.get_jam_picker() >= 0
        });
        let page = self.current_page();
        !busy
            && (matches!(page, Page::Play | Page::Player | Page::Jam | Page::Looper)
                || (page == Page::Trainer && self.trainer_keyboard_shown()))
    }

    fn press_note(&mut self, note: u8) {
        let c = &mut self.kb.counts[note as usize];
        *c += 1;
        if *c == 1 {
            if let Some(midi) = &self.midi {
                midi.screen_note(note, true);
            }
        }
    }

    fn release_note(&mut self, note: u8) {
        let c = &mut self.kb.counts[note as usize];
        if *c == 0 {
            return;
        }
        *c -= 1;
        if *c == 0 {
            if let Some(midi) = &self.midi {
                midi.screen_note(note, false);
            }
        }
    }

    /// A finger (or the mouse) touches, moves over or leaves the keyboard.
    /// Coordinates are relative to the keyboard.
    fn finger(&mut self, id: u64, phase: TouchPhase, x: f32, y: f32) {
        match phase {
            TouchPhase::Started | TouchPhase::Moved => {
                if phase == TouchPhase::Started {
                    self.kb.fingers.entry(id).or_insert(None);
                }
                let Some(&old) = self.kb.fingers.get(&id) else { return };
                // Sliding only plays while the finger stays on the keyboard.
                let (_, _, w, h) = self.kb.rect;
                let inside = y >= 0.0 && y < h && x >= 0.0 && x < w;
                let note = if inside { self.kb.note_at(x, y) } else { None };
                if note == old {
                    return;
                }
                self.kb.fingers.insert(id, note);
                if let Some(old) = old {
                    self.release_note(old);
                }
                if let Some(n) = note {
                    self.press_note(n);
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                if let Some(Some(old)) = self.kb.fingers.remove(&id) {
                    self.release_note(old);
                }
            }
        }
    }

    /// Releases everything held on the on-screen keyboard (page changes, dialogs).
    pub(super) fn release_screen_keys(&mut self) {
        let fingers: Vec<u8> = self.kb.fingers.drain().filter_map(|(_, n)| n).collect();
        for n in fingers {
            self.release_note(n);
        }
    }

    /// Mouse input from the keyboard's TouchArea: 0 = down, 1 = move, 2 = up.
    pub(super) fn keyboard_pointer(&mut self, kind: i32, x: f32, y: f32) {
        let phase = match kind {
            0 => TouchPhase::Started,
            1 => TouchPhase::Moved,
            _ => TouchPhase::Ended,
        };
        self.finger(MOUSE, phase, x, y);
    }

    /// Raw touch point in logical window coordinates; returns true if it was handled.
    fn touch(&mut self, id: u64, phase: TouchPhase, x: f32, y: f32) -> bool {
        let tracked = self.kb.fingers.contains_key(&id);
        let (rx, ry, _, _) = self.kb.rect;
        match phase {
            TouchPhase::Started => {
                if !self.keyboard_visible() || !self.kb.contains(x, y) {
                    return false;
                }
                self.finger(id, phase, x - rx, y - ry);
                true
            }
            // Fingers that started on the keyboard stay ours, even when they leave it.
            _ if tracked => {
                self.finger(id, phase, x - rx, y - ry);
                true
            }
            _ => false,
        }
    }
}

/// Hook for raw winit window events (see main.rs).
pub fn winit_event(window: &slint::Window, event: &WindowEvent) -> EventResult {
    let WindowEvent::Touch(t) = event else { return EventResult::Propagate };
    let scale = window.scale_factor() as f64;
    let (x, y) = ((t.location.x / scale) as f32, (t.location.y / scale) as f32);
    if t.phase == TouchPhase::Ended {
        crate::osk::tapped(x, y);
    }
    let handled = APP.with(|cell| {
        let Ok(mut app) = cell.try_borrow_mut() else { return false };
        app.as_mut().is_some_and(|app| app.touch(t.id, t.phase, x, y))
    });
    if handled { EventResult::PreventDefault } else { EventResult::Propagate }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test() {
        let mut kb = ScreenKeyboard::new(21, 108);
        // 52 white keys of 20 px + 4 px border on each side.
        kb.set_rect(0.0, 0.0, 52.0 * 20.0 + 8.0, 108.0, 0.0, 52.0);
        assert_eq!(kb.note_at(4.0 + 10.0, 100.0), Some(21)); // A0
        assert_eq!(kb.note_at(4.0 + 2.0 * 20.0 + 10.0, 100.0), Some(24)); // C1
        // C#1 sits at 2.69 white keys, upper part of the keyboard.
        assert_eq!(kb.note_at(4.0 + 2.8 * 20.0, 20.0), Some(25));
        assert_eq!(kb.note_at(4.0 + 2.8 * 20.0, 90.0), Some(24));
        // Three octaves from C3 (white key 16): the first key is C3, C#3 above it.
        kb.set_rect(0.0, 0.0, 22.0 * 20.0 + 8.0, 108.0, 16.0, 22.0);
        assert_eq!(kb.note_at(4.0 + 10.0, 100.0), Some(48));
        assert_eq!(kb.note_at(4.0 + 0.8 * 20.0, 20.0), Some(49));
    }
}
