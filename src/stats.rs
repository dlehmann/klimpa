//! Practice statistics: time spent playing and watching lessons, per day.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use chrono::{Days, NaiveDate};
use serde::{Deserialize, Serialize};

/// Playing counts as practice until this long after the last note.
const IDLE: Duration = Duration::from_secs(20);
/// Longer gaps between ticks (e.g. after suspend) are not counted.
const MAX_STEP: f64 = 1.0;
/// A day counts for the streak with at least this much practice.
const STREAK_MIN_SECS: u32 = 60;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PracticeDay {
    /// Seconds of practice (playing or watching a lesson).
    pub secs: u32,
    /// Seconds with notes being played.
    pub play_secs: u32,
    /// Seconds with a lesson video running.
    pub video_secs: u32,
    /// Notes played.
    pub notes: u32,
}

impl PracticeDay {
    fn add(&mut self, other: &PracticeDay) {
        self.secs += other.secs;
        self.play_secs += other.play_secs;
        self.video_secs += other.video_secs;
        self.notes += other.notes;
    }
}

/// Practice per day, keyed by ISO date ("2026-12-02").
pub type Practice = BTreeMap<String, PracticeDay>;

pub fn day_key(day: NaiveDate) -> String {
    day.format("%Y-%m-%d").to_string()
}

pub fn get(practice: &Practice, day: NaiveDate) -> PracticeDay {
    practice.get(&day_key(day)).cloned().unwrap_or_default()
}

/// Sum of the `days` days up to and including `last`.
pub fn sum(practice: &Practice, last: NaiveDate, days: u32) -> PracticeDay {
    let mut total = PracticeDay::default();
    for i in 0..days {
        if let Some(d) = last.checked_sub_days(Days::new(i as u64)) {
            total.add(&get(practice, d));
        }
    }
    total
}

pub fn total(practice: &Practice) -> PracticeDay {
    let mut total = PracticeDay::default();
    for d in practice.values() {
        total.add(d);
    }
    total
}

/// Days in a row with practice, ending today (or yesterday if nothing happened today yet).
pub fn streak(practice: &Practice, today: NaiveDate) -> u32 {
    let active = |d: NaiveDate| get(practice, d).secs >= STREAK_MIN_SECS;
    let mut day = if active(today) { today } else { today - Days::new(1) };
    let mut n = 0;
    while active(day) {
        n += 1;
        day = day - Days::new(1);
    }
    n
}

/// Days with enough practice for the streak, oldest first.
fn active_days(practice: &Practice) -> Vec<NaiveDate> {
    practice
        .iter()
        .filter(|(_, d)| d.secs >= STREAK_MIN_SECS)
        .filter_map(|(key, _)| key.parse().ok())
        .collect()
}

/// Most days in a row with practice, ever.
pub fn longest_streak(practice: &Practice) -> u32 {
    let (mut best, mut run, mut last) = (0, 0, None);
    for day in active_days(practice) {
        run = if last.is_some_and(|l: NaiveDate| (day - l).num_days() == 1) { run + 1 } else { 1 };
        best = best.max(run);
        last = Some(day);
    }
    best
}

/// Most days without practice between two days with practice.
pub fn longest_break(practice: &Practice) -> u32 {
    active_days(practice).windows(2).map(|w| ((w[1] - w[0]).num_days() - 1) as u32).max().unwrap_or(0)
}

/// Measures practice time between flushes into the stored statistics.
pub struct Tracker {
    last_notes: u64,
    last_note_at: Option<Instant>,
    last_tick: Instant,
    secs: f64,
    play_secs: f64,
    video_secs: f64,
    notes: u64,
}

impl Tracker {
    pub fn new(notes_total: u64, now: Instant) -> Tracker {
        Tracker {
            last_notes: notes_total,
            last_note_at: None,
            last_tick: now,
            secs: 0.0,
            play_secs: 0.0,
            video_secs: 0.0,
            notes: 0,
        }
    }

    /// Called regularly with the total number of notes played and whether a lesson runs.
    pub fn tick(&mut self, notes_total: u64, video_playing: bool, now: Instant) {
        let step = now.saturating_duration_since(self.last_tick).as_secs_f64().min(MAX_STEP);
        self.last_tick = now;
        if notes_total > self.last_notes {
            self.notes += notes_total - self.last_notes;
            self.last_note_at = Some(now);
        }
        self.last_notes = notes_total;
        let playing = self.last_note_at.is_some_and(|t| now.saturating_duration_since(t) <= IDLE);
        if playing {
            self.play_secs += step;
        }
        if video_playing {
            self.video_secs += step;
        }
        if playing || video_playing {
            self.secs += step;
        }
    }

    /// Adds the measured whole seconds to `day`; returns true if anything changed.
    pub fn flush(&mut self, practice: &mut Practice, day: NaiveDate) -> bool {
        let take = |v: &mut f64| {
            let whole = v.floor();
            *v -= whole;
            whole as u32
        };
        let add = PracticeDay {
            secs: take(&mut self.secs),
            play_secs: take(&mut self.play_secs),
            video_secs: take(&mut self.video_secs),
            notes: std::mem::take(&mut self.notes) as u32,
        };
        if add == PracticeDay::default() {
            return false;
        }
        practice.entry(day_key(day)).or_default().add(&add);
        true
    }

    /// Forgets everything measured since the last flush.
    pub fn reset(&mut self) {
        self.secs = 0.0;
        self.play_secs = 0.0;
        self.video_secs = 0.0;
        self.notes = 0;
        self.last_note_at = None;
    }
}

/// "25 Min" / "1 Std 5 Min" (German) or "25 min" / "1 h 5 min".
pub fn format_duration(secs: u32, german: bool) -> String {
    let minutes = secs / 60;
    let (h, m) = (minutes / 60, minutes % 60);
    let (hu, mu) = if german { ("Std", "Min") } else { ("h", "min") };
    match (h, m) {
        (0, m) => format!("{m} {mu}"),
        (h, 0) => format!("{h} {hu}"),
        (h, m) => format!("{h} {hu} {m} {mu}"),
    }
}

/// Length of a streak, e.g. "4 days".
pub fn format_streak(days: u32, german: bool) -> String {
    match (days, german) {
        (1, true) => "1 Tag".to_string(),
        (n, true) => format!("{n} Tage"),
        (1, false) => "1 day".to_string(),
        (n, false) => format!("{n} days"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn tracker_counts_play_and_idle() {
        let t0 = Instant::now();
        let mut t = Tracker::new(0, t0);
        let mut now = t0;
        // One note, then 30 s of ticks: 20 s count as playing.
        for i in 0..120 {
            now += Duration::from_millis(250);
            t.tick(if i == 0 { 1 } else { 1 }, false, now);
        }
        let mut p = Practice::new();
        assert!(t.flush(&mut p, date("2026-12-02")));
        let d = get(&p, date("2026-12-02"));
        assert_eq!(d.notes, 1);
        assert!((19..=20).contains(&d.play_secs), "{d:?}");
        assert_eq!(d.secs, d.play_secs);
        assert!(!t.flush(&mut p, date("2026-12-02")));
    }

    #[test]
    fn tracker_counts_video_once() {
        let t0 = Instant::now();
        let mut t = Tracker::new(0, t0);
        let mut now = t0;
        for _ in 0..40 {
            now += Duration::from_millis(250);
            t.tick(0, true, now);
        }
        let mut p = Practice::new();
        t.flush(&mut p, date("2026-12-02"));
        let d = get(&p, date("2026-12-02"));
        assert_eq!((d.secs, d.video_secs, d.play_secs), (10, 10, 0));
    }

    #[test]
    fn streak_and_sums() {
        let mut p = Practice::new();
        for (d, secs) in [("2026-11-28", 600), ("2026-11-30", 120), ("2026-12-01", 300), ("2026-12-02", 30)] {
            p.insert(d.into(), PracticeDay { secs, ..Default::default() });
        }
        // Today has only 30 s: the streak counts up to yesterday.
        assert_eq!(streak(&p, date("2026-12-02")), 2);
        assert_eq!(streak(&p, date("2026-12-04")), 0);
        assert_eq!(sum(&p, date("2026-12-02"), 3).secs, 450);
        assert_eq!(total(&p).secs, 1050);
        assert_eq!(longest_streak(&p), 2);
        assert_eq!(longest_break(&p), 1);
        p.insert("2026-12-17".into(), PracticeDay { secs: 60, ..Default::default() });
        // The 30 s on December 2nd do not end the break.
        assert_eq!(longest_break(&p), 15);
    }

    #[test]
    fn durations() {
        assert_eq!(format_duration(59, true), "0 Min");
        assert_eq!(format_duration(25 * 60, true), "25 Min");
        assert_eq!(format_duration(3600, false), "1 h");
        assert_eq!(format_duration(3900, true), "1 Std 5 Min");
    }
}
