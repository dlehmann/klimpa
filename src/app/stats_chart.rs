//! Practice time chart of the statistics page: all days as bars, or a calendar year.

use chrono::{Datelike, Days, Local, NaiveDate};
use slint::SharedString;

use super::stats_page::stat_day;
use super::{App, model, with_app};
use crate::i18n::{is_german, thousands, tr};
use crate::stats::{self, PracticeDay, Practice, format_duration};
use crate::{AppState, StatDay, StatLine};

/// Days visible at once in the bar chart.
const VISIBLE_DAYS: usize = 14;

const MONTHS_DE: [&str; 12] = ["Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez"];
const MONTHS_EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

#[derive(Default)]
pub struct ChartSession {
    /// First visible day of the bar chart; `None` = the latest days.
    first: Option<usize>,
    /// Shown calendar year; `None` = the current one.
    year: Option<i32>,
    /// Day with an open tooltip.
    picked: Option<NaiveDate>,
}

pub fn connect(s: &AppState) {
    s.on_stats_scrolled(|first| {
        with_app(|app: &mut App| {
            app.chart.first = usize::try_from(first).ok();
            if app.chart.first.is_none() && app.chart.picked.take().is_some() {
                app.refresh_year();
            }
            app.refresh_chart_range();
        });
    });
    s.on_stats_step_year(|delta| {
        with_app(|app: &mut App| {
            let this = Local::now().year();
            let first = first_day(&app.store.state.practice, Local::now().date_naive()).year();
            app.chart.year = Some((app.chart.year.unwrap_or(this) + delta).clamp(first, this));
            app.chart.picked = None;
            app.refresh_year();
        });
    });
    s.on_stats_pick_day(|index| {
        with_app(|app: &mut App| {
            let start = chart_start(&app.store.state.practice, Local::now().date_naive());
            let day = u64::try_from(index).ok().map(|i| start + Days::new(i));
            app.chart.picked = if day == app.chart.picked { None } else { day };
            app.refresh_year();
        });
    });
    s.on_stats_pick(|cell| {
        with_app(|app: &mut App| {
            let year = app.chart.year.unwrap_or(Local::now().year());
            let day = u64::try_from(cell).ok().and_then(|c| grid_start(year).checked_add_days(Days::new(c)));
            let valid = day.filter(|d| d.year() == year && *d <= Local::now().date_naive());
            app.chart.picked = if valid == app.chart.picked { None } else { valid };
            app.refresh_year();
        });
    });
}

/// First day with practice, or today.
fn first_day(practice: &Practice, today: NaiveDate) -> NaiveDate {
    practice.keys().find_map(|k| k.parse().ok()).unwrap_or(today).min(today)
}

/// All days of the bar chart: from the first practice on, but at least the visible ones.
fn chart_start(practice: &Practice, today: NaiveDate) -> NaiveDate {
    first_day(practice, today).min(today - Days::new(VISIBLE_DAYS as u64 - 1))
}

/// The Monday on or before January 1st: the first cell of the year.
fn grid_start(year: i32) -> NaiveDate {
    let d = NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or_default();
    d - Days::new(d.weekday().num_days_from_monday() as u64)
}

/// Shade of a day: 0 = no practice … 4 = 40 minutes or more.
fn level(day: &PracticeDay) -> i32 {
    match day.secs / 60 {
        0 => 0,
        1..10 => 1,
        10..20 => 2,
        20..40 => 3,
        _ => 4,
    }
}

/// "4. Dez" or "Dec 4".
fn day_month(d: NaiveDate) -> String {
    let m = d.month0() as usize;
    if is_german() { format!("{}. {}", d.day(), MONTHS_DE[m]) } else { format!("{} {}", MONTHS_EN[m], d.day()) }
}

impl App {
    pub(super) fn chart_opened(&mut self) {
        self.chart = ChartSession::default();
    }

    /// For the snapshot tour: opens the tooltip of today.
    pub(super) fn chart_demo(&mut self) {
        self.chart.picked = Some(Local::now().date_naive());
        self.refresh_year();
    }

    pub(super) fn refresh_chart(&mut self) {
        let today = Local::now().date_naive();
        let practice = &self.store.state.practice;
        let days: Vec<StatDay> = chart_start(practice, today)
            .iter_days()
            .take_while(|d| *d <= today)
            .map(|d| stat_day(practice, d, today, is_german()))
            .collect();
        self.with_state(|s| s.set_stats_days(model(days)));
        self.refresh_chart_range();
        self.refresh_year();
    }

    /// Title and scale for the days that are visible at the moment.
    fn refresh_chart_range(&self) {
        let today = Local::now().date_naive();
        let practice = &self.store.state.practice;
        let latest = today - Days::new(VISIBLE_DAYS as u64 - 1);
        let from = match self.chart.first {
            Some(i) => (chart_start(practice, today) + Days::new(i as u64)).min(latest),
            None => latest,
        };
        let to = from + Days::new(VISIBLE_DAYS as u64 - 1);
        let max = from.iter_days().take(VISIBLE_DAYS).map(|d| stats::get(practice, d).secs).max().unwrap_or(0) as f32 / 60.0;
        // Round the scale up to whole 15 minutes (at least 30), with room for the number above the bar.
        let scale = ((max * 1.13 / 15.0).ceil() * 15.0).max(30.0);
        let year = if to.year() == today.year() { String::new() } else { format!(" {}", to.year()) };
        let range = format!("{} – {}{year}", day_month(from), day_month(to)).to_uppercase();
        self.with_state(|s| {
            s.set_stats_range(range.into());
            s.set_stats_past(from < latest);
            s.set_stats_scale(scale);
        });
    }

    fn refresh_year(&self) {
        let german = is_german();
        let today = Local::now().date_naive();
        let practice = &self.store.state.practice;
        let year = self.chart.year.unwrap_or(today.year());
        let start = grid_start(year);
        let days: Vec<NaiveDate> = start.iter_days().take_while(|d| d.year() <= year).collect();
        // -2 = other year, -1 = still to come.
        let cells: Vec<i32> = days
            .iter()
            .map(|&d| if d.year() != year { -2 } else if d > today { -1 } else { level(&stats::get(practice, d)) })
            .collect();
        // Every month is named above the week with its first day.
        let months: Vec<SharedString> = days
            .chunks(7)
            .map(|week| {
                let first = week.iter().find(|d| d.day() == 1 && d.year() == year);
                first.map_or(SharedString::new(), |d| (if german { MONTHS_DE } else { MONTHS_EN })[d.month0() as usize].into())
            })
            .collect();
        let practised: Vec<u32> = days.iter().filter(|d| d.year() == year).map(|&d| stats::get(practice, d).secs).filter(|&s| s >= 60).collect();
        let total = format_duration(practised.iter().sum(), german);
        let summary = match (practised.len(), german) {
            (0, _) => tr("No practice this year", "In diesem Jahr nicht geübt"),
            (1, true) => format!("An 1 Tag geübt, zusammen {total}"),
            (n, true) => format!("An {n} Tagen geübt, zusammen {total}"),
            (1, false) => format!("Practised on 1 day, {total} in total"),
            (n, false) => format!("Practised on {n} days, {total} in total"),
        };
        let index = |d: NaiveDate| (d - start).num_days() as i32;
        let (title, lines) = self.chart.picked.map(|d| self.day_details(d)).unwrap_or_default();
        self.with_state(|s| {
            s.set_stats_year(year.to_string().into());
            s.set_stats_year_prev(year > first_day(practice, today).year());
            s.set_stats_year_next(year < today.year());
            s.set_stats_cells(model(cells));
            s.set_stats_months(model(months));
            s.set_stats_year_summary(summary.into());
            s.set_stats_today_cell(if year == today.year() { index(today) } else { -1 });
            s.set_stats_tip_title(title.into());
            s.set_stats_tip_lines(model(lines));
            s.set_stats_tip_cell(self.chart.picked.map_or(-1, index));
            s.set_stats_tip_day(self.chart.picked.map_or(-1, |d| (d - chart_start(practice, today)).num_days() as i32));
        });
    }

    /// Title and lines of the tooltip.
    fn day_details(&self, d: NaiveDate) -> (String, Vec<StatLine>) {
        let german = is_german();
        let weekdays = if german {
            ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"]
        } else {
            ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"]
        };
        let title = format!("{}, {}", weekdays[d.weekday().num_days_from_monday() as usize], day_month(d));
        let p = stats::get(&self.store.state.practice, d);
        let line = |label: String, value: String| StatLine { label: label.into(), value: value.into() };
        if p.secs == 0 && p.notes == 0 {
            return (title, vec![line(tr("No practice", "Nicht geübt"), String::new())]);
        }
        let mut lines = vec![
            line(tr("Practice time", "Übungszeit"), format_duration(p.secs, german)),
            line(tr("Played", "Gespielt"), format_duration(p.play_secs, german)),
        ];
        if p.video_secs > 0 {
            lines.push(line(tr("Lessons watched", "Lektionen geschaut"), format_duration(p.video_secs, german)));
        }
        lines.push(line(tr("Notes", "Töne"), thousands(p.notes)));
        (title, lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn year_starts_on_monday() {
        assert_eq!(grid_start(2026), date("2025-12-29"));
        assert_eq!(grid_start(2024), date("2024-01-01"));
    }

    #[test]
    fn chart_has_at_least_the_visible_days() {
        let mut p = Practice::new();
        let today = date("2026-12-04");
        assert_eq!(chart_start(&p, today), date("2026-11-21"));
        p.insert("2026-12-03".into(), PracticeDay::default());
        assert_eq!(chart_start(&p, today), date("2026-11-21"));
        p.insert("2025-08-01".into(), PracticeDay::default());
        assert_eq!(chart_start(&p, today), date("2025-08-01"));
    }

    #[test]
    fn shades() {
        let of = |minutes: u32| level(&PracticeDay { secs: minutes * 60, ..Default::default() });
        assert_eq!([0, 1, 9, 10, 20, 39, 40].map(of), [0, 1, 1, 2, 3, 3, 4]);
    }
}
