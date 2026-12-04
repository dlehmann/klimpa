//! Statistics page: practice time per day, streak, notes and lessons.

use std::cmp::Ordering;
use std::sync::atomic;
use std::time::{Duration, Instant};

use chrono::{Datelike, Days, Local, NaiveDate};
use slint::SharedString;

use super::{App, model};
use crate::i18n::{thousands, tr};
use crate::stats::{self, Practice, Tracker, format_duration, format_streak};
use crate::{Page, StatDay};

/// How often measured practice time is written into the statistics.
const FLUSH_INTERVAL: Duration = Duration::from_secs(30);

/// One day of the practice charts.
pub(super) fn stat_day(practice: &Practice, day: NaiveDate, today: NaiveDate, german: bool) -> StatDay {
    let weekdays = if german { ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"] } else { ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] };
    let s = stats::get(practice, day);
    StatDay {
        label: weekdays[day.weekday().num_days_from_monday() as usize].into(),
        date: day.format("%d.%m.").to_string().into(),
        minutes: s.secs as f32 / 60.0,
        // Part of the bar spent with lesson videos (the rest is free playing).
        video_minutes: (s.secs.saturating_sub(s.play_secs).min(s.video_secs)) as f32 / 60.0,
        today: day == today,
    }
}

/// Practice time compared to the week before: a highlighted gain and the text after it.
fn compare_weeks(week: u32, before: u32, german: bool) -> (String, String) {
    let (week, before) = (week / 60, before / 60);
    let diff = format_duration(week.abs_diff(before) * 60, german);
    let than = if german { "zur Vorwoche" } else { "on the week before" };
    match week.cmp(&before) {
        Ordering::Greater => (format!("+{diff}"), than.to_string()),
        Ordering::Less => (String::new(), format!("−{diff} {than}")),
        Ordering::Equal => (String::new(), if german { "wie in der Vorwoche" } else { "same as the week before" }.to_string()),
    }
}

pub struct StatsSession {
    tracker: Tracker,
    last_flush: Instant,
}

impl StatsSession {
    pub fn new(notes_total: u64) -> StatsSession {
        let now = Instant::now();
        StatsSession { tracker: Tracker::new(notes_total, now), last_flush: now }
    }
}

impl App {
    fn notes_total(&self) -> u64 {
        self.midi.as_ref().map_or(0, |m| m.notes.load(atomic::Ordering::Relaxed))
    }

    /// Called from the UI timer: measures practice time.
    pub(super) fn tick_stats(&mut self) {
        let notes = self.notes_total();
        let video = self.playing.as_ref().and_then(|p| p.player.as_ref()).is_some_and(|p| p.is_playing());
        self.stats.tracker.tick(notes, video, Instant::now());
        if self.stats.last_flush.elapsed() >= FLUSH_INTERVAL {
            self.flush_stats();
            match self.current_page() {
                Page::Stats => self.refresh_stats(),
                Page::Home => self.refresh_home(),
                _ => {}
            }
        }
    }

    /// Writes the measured practice time into the state.
    pub(super) fn flush_stats(&mut self) {
        self.stats.last_flush = Instant::now();
        let today = Local::now().date_naive();
        if self.stats.tracker.flush(&mut self.store.state.practice, today) {
            self.dirty = true;
        }
    }

    pub(super) fn reset_stats(&mut self) {
        self.stats.tracker.reset();
        self.store.state.practice.clear();
        self.chart_opened();
        self.store.save();
        self.refresh_stats();
        self.show_message(tr("Statistics reset", "Statistik zurückgesetzt"));
    }

    /// The tile with the current streak.
    pub(super) fn refresh_streak(&self) {
        let p = &self.store.state.practice;
        let today = Local::now().date_naive();
        let streak = format_streak(stats::streak(p, today), crate::i18n::is_german());
        let detail = if stats::get(p, today).secs >= 60 {
            tr("today included", "inklusive heute")
        } else {
            tr("play today to continue", "heute spielen, um weiterzumachen")
        };
        self.with_state(|s| {
            s.set_streak(streak.into());
            s.set_streak_detail(detail.into());
        });
    }

    pub(super) fn refresh_stats(&mut self) {
        self.flush_stats();
        self.refresh_achievements();
        self.refresh_chart();
        self.refresh_streak();
        let german = crate::i18n::is_german();
        let p = &self.store.state.practice;
        let today = Local::now().date_naive();
        let day = stats::get(p, today);
        let week = stats::sum(p, today, 7);
        let before = stats::sum(p, today - Days::new(7), 7);
        let all = stats::total(p);
        let streak = stats::streak(p, today);
        let longest = stats::longest_streak(p);

        let (gain, comparison) = compare_weeks(week.secs, before.secs, german);
        let values = [
            format_duration(day.secs, german),
            format_duration(week.secs, german),
            format_streak(longest, german),
            format_duration(all.secs, german),
        ];
        let details = [
            format!(
                "{} {} · {} {}",
                format_duration(day.play_secs, german),
                tr("playing", "gespielt"),
                format_duration(day.video_secs, german),
                tr("lessons", "Lektionen")
            ),
            comparison,
            if streak > 0 && streak == longest { tr("still going", "läuft gerade") } else { tr("your record", "dein Rekord") },
            format!("{} {}", thousands(all.notes), tr("notes", "Töne")),
        ];
        let video_total = format_duration(all.video_secs, german);
        let play_total = format_duration(all.play_secs, german);
        self.with_state(|s| {
            s.set_stats_values(model(values.iter().map(SharedString::from).collect()));
            s.set_stats_gain(gain.into());
            s.set_stats_details(model(details.iter().map(SharedString::from).collect()));
            s.set_stats_play_total(play_total.into());
            s.set_stats_video_total(video_total.into());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weeks_are_compared() {
        let of = |week: u32, before: u32| compare_weeks(week * 60, before * 60, true);
        assert_eq!(of(275, 198), ("+1 Std 17 Min".into(), "zur Vorwoche".into()));
        assert_eq!(of(20, 55), (String::new(), "−35 Min zur Vorwoche".into()));
        assert_eq!(of(20, 20), (String::new(), "wie in der Vorwoche".into()));
    }
}
