//! Easter egg: a cat on the keyboard leaves paw prints on the play page.

use std::time::{Duration, Instant};

use super::App;
use crate::chord;

/// How long the paw prints take to cross the keyboard and fade (see `PawPrints` in app.slint).
const WALK_TIME: Duration = Duration::from_secs(5);

impl App {
    pub(super) fn watch_for_cat(&mut self, sounding: &[u8]) {
        if self.cat_until.is_some() {
            return;
        }
        let Some(note) = chord::detect_cat(sounding) else { return };
        let key = self.key_rows[note as usize].and_then(|row| slint::Model::row_data(&*self.keys_model, row));
        let Some(key) = key else { return };
        self.cat_until = Some(Instant::now() + WALK_TIME);
        self.store.state.cats += 1;
        self.dirty = true;
        self.with_state(|s| {
            s.set_cat_from(key.pos);
            s.set_cat(true);
        });
    }

    pub(super) fn tick_cat(&mut self) {
        if self.cat_until.is_some_and(|t| Instant::now() > t) {
            self.cat_until = None;
            self.with_state(|s| s.set_cat(false));
        }
    }
}
