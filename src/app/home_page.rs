//! Home page: greeting, what to practise next and the last seven days.

use chrono::{Datelike, Days, Local, Timelike};

use super::stats_page::stat_day;
use super::{App, image_or_default, model, with_app};
use crate::i18n::{self, tr};
use crate::scales::SCALES;
use crate::stats::{self, format_duration};
use crate::trainer::LEVELS;
use crate::{AppState, Page, StatDay, greeting, library};

/// Days shown, one per white key of an octave.
const DAYS: u32 = 7;
/// Practice of at least this many minutes fills the bar of a day.
const MIN_PEAK: f32 = 15.0;

pub fn connect(s: &AppState) {
    s.on_home_open_chords(|| {
        with_app(|app: &mut App| {
            let level = app.home_next_level();
            app.navigate(Page::Trainer, true);
            app.trainer_open_level(level);
        });
    });
    s.on_home_open_scale(|| {
        with_app(|app: &mut App| {
            let scale = app.home_next_scale();
            app.navigate(Page::Scales, true);
            app.scales_open(scale);
        });
    });
}

/// The exercise after the last one with stars; once the end is reached, the weakest one.
fn next_exercise(stars: &[u8]) -> usize {
    let next = stars.iter().rposition(|&s| s > 0).map_or(0, |i| i + 1);
    if next < stars.len() {
        return next;
    }
    (0..stars.len()).min_by_key(|&i| stars[i]).unwrap_or(0)
}

impl App {
    pub(super) fn home_opened(&mut self) {
        self.flush_stats();
        self.refresh_continue();
        self.refresh_home();
    }

    fn home_next_level(&self) -> usize {
        next_exercise(&(0..LEVELS.len()).map(|i| self.level_stars(i)).collect::<Vec<_>>())
    }

    fn home_next_scale(&self) -> usize {
        let right = self.store.state.scales.right_hand;
        next_exercise(&(0..SCALES.len()).map(|i| self.scale_stars(i, right)).collect::<Vec<_>>())
    }

    /// Lesson title and the time left, e.g. "Part 2, 2:48 left".
    fn home_lesson_text(&self) -> String {
        let Some(lesson) = self.continue_target().map(|(c, l)| &self.lib.courses[c].lessons[l]) else {
            return String::new();
        };
        match self.store.state.progress.get(&lesson.key) {
            Some(p) if p.position_s > 1.0 && p.duration_s > p.position_s => {
                let left = i18n::duration(p.duration_s - p.position_s);
                format!("{}, {}", lesson.title, tr(&format!("{left} left"), &format!("noch {left}")))
            }
            _ => lesson.title.clone(),
        }
    }

    pub(super) fn refresh_home(&mut self) {
        let german = i18n::is_german();
        let german_notes = self.store.state.german_note_names;
        let now = Local::now();
        let today = now.date_naive();
        let greeting = greeting::greeting(today.ordinal(), now.hour(), &greeting::user_name(), german);

        let lesson = self.home_lesson_text();
        let course = self.continue_target().map(|(c, l)| (&self.lib.courses[c], &self.lib.courses[c].lessons[l]));
        let (image, has_image) = course.map(|(c, l)| image_or_default(if l.thumb.is_some() { &l.thumb } else { &c.image })).unwrap_or_default();
        let color = course.map_or(0, |(c, _)| library::color_for(&c.title));

        let level = self.home_next_level();
        let chord = LEVELS[level].chords[0].symbol(german_notes);
        let level_title = LEVELS[level].title;
        let chord_text = format!("Level {} · {}", level + 1, tr(level_title.0, level_title.1));
        let scale = &SCALES[self.home_next_scale()];
        let hand = if self.store.state.scales.right_hand { tr("right hand", "rechte Hand") } else { tr("left hand", "linke Hand") };
        let (tonic, scale_text) = (scale.tonic(german_notes), format!("{}, {hand}", scale.name(german_notes)));

        let p = &self.store.state.practice;
        let days: Vec<StatDay> =
            (0..DAYS).rev().map(|i| stat_day(p, today - Days::new(i as u64), today, german)).collect();
        let peak = days.iter().map(|d| d.minutes).fold(MIN_PEAK, f32::max);
        let week = format_duration(stats::sum(p, today, DAYS).secs, german);

        self.with_state(|s| {
            s.set_home_greeting(greeting.into());
            s.set_home_lesson_text(lesson.into());
            s.set_home_image(image);
            s.set_home_has_image(has_image);
            s.set_home_color(color);
            s.set_home_chord(chord.into());
            s.set_home_chord_text(chord_text.into());
            s.set_home_scale(tonic.into());
            s.set_home_scale_text(scale_text.into());
            s.set_home_days(model(days));
            s.set_home_peak(peak);
            s.set_home_week(week.into());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::next_exercise;

    #[test]
    fn next() {
        assert_eq!(next_exercise(&[0, 0, 0]), 0);
        assert_eq!(next_exercise(&[0, 3, 0]), 2);
        assert_eq!(next_exercise(&[3, 1, 2]), 1);
    }
}
