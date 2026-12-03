//! Statistics page: practice time per day, streak, notes and lessons.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use chrono::{Datelike, Days, Local, NaiveDate};
use slint::SharedString;

use super::{App, model};
use crate::i18n::tr;
use crate::stats::{self, Practice, Tracker, format_duration, format_streak};
use crate::{Page, StatDay};

/// How often measured practice time is written into the statistics.
const FLUSH_INTERVAL: Duration = Duration::from_secs(30);
/// Days shown in the chart.
const CHART_DAYS: u32 = 14;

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
        self.midi.as_ref().map_or(0, |m| m.notes.load(Ordering::Relaxed))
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
        self.store.save();
        self.refresh_stats();
        self.show_message(tr("Statistics reset", "Statistik zurückgesetzt"));
    }

    pub(super) fn refresh_stats(&mut self) {
        self.flush_stats();
        let german = crate::i18n::is_german();
        let p = &self.store.state.practice;
        let today = Local::now().date_naive();
        let day = stats::get(p, today);
        let week = stats::sum(p, today, 7);
        let all = stats::total(p);
        let streak = stats::streak(p, today);

        let days: Vec<StatDay> = (0..CHART_DAYS)
            .rev()
            .filter_map(|i| today.checked_sub_days(Days::new(i as u64)))
            .map(|d| stat_day(p, d, today, german))
            .collect();
        let max = days.iter().map(|d| d.minutes).fold(0.0f32, f32::max);
        // Round the scale up to whole 15 minutes (at least 30).
        let scale = ((max / 15.0).ceil() * 15.0).max(30.0);

        let lesson_count: usize = self.lib.courses.iter().map(|c| c.lessons.len()).sum();
        let done_count: usize = (0..self.lib.courses.len()).map(|i| self.course_progress(i).1).sum();

        let notes = |n: u32| {
            let s = n.to_string();
            // Thousands separator.
            let mut out = String::new();
            for (i, c) in s.chars().enumerate() {
                if i > 0 && (s.len() - i) % 3 == 0 {
                    out.push(if german { '.' } else { ',' });
                }
                out.push(c);
            }
            out
        };
        let values = [
            format_duration(day.secs, german),
            format_duration(week.secs, german),
            format_streak(streak, german),
            format_duration(all.secs, german),
        ];
        let details = [
            format!("{} {}", notes(day.notes), tr("notes", "Töne")),
            format!("{} {}", format_duration(week.play_secs, german), tr("playing", "gespielt")),
            if stats::get(p, today).secs >= 60 { tr("today included", "heute schon dabei") } else { tr("play today to continue", "heute spielen, um weiterzumachen") },
            format!("{} {}", notes(all.notes), tr("notes", "Töne")),
        ];
        let lessons = format!("{done_count} / {lesson_count}");
        let video_total = format_duration(all.video_secs, german);
        let play_total = format_duration(all.play_secs, german);
        self.with_state(|s| {
            s.set_stats_values(model(values.iter().map(SharedString::from).collect()));
            s.set_stats_details(model(details.iter().map(SharedString::from).collect()));
            s.set_stats_days(model(days));
            s.set_stats_scale(scale);
            s.set_stats_lessons(lessons.into());
            s.set_stats_play_total(play_total.into());
            s.set_stats_video_total(video_total.into());
        });
    }
}
