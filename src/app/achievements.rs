//! Achievements: unlocking, the notification and the list on the statistics page.

use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate};

use super::{App, model};
use crate::AchievementCard;
use crate::achievements::{self, ACHIEVEMENTS, Facts, Group};
use crate::i18n::{thousands, tr};

/// How long the notification stays visible.
const NOTICE_TIME: Duration = Duration::from_secs(6);

impl App {
    /// Called regularly: unlocks what was reached and hides an old notification.
    pub(super) fn tick_achievements(&mut self) {
        if self.achievement_until.is_some_and(|t| Instant::now() > t) {
            self.achievement_until = None;
            self.with_state(|s| s.set_achievement_open(false));
        }
        let new = achievements::unlock(&mut self.store.state, &self.lib, Local::now().date_naive());
        if new.is_empty() {
            return;
        }
        self.store.save();
        let names: Vec<String> = new.iter().map(|a| tr(a.name.0, a.name.1)).collect();
        self.achievement_notice(&names);
        self.refresh_achievements();
    }

    pub(super) fn achievement_notice(&mut self, names: &[String]) {
        let title = match names.len() {
            1 => tr("Achievement unlocked", "Erfolg freigeschaltet"),
            n => format!("{n} {}", tr("achievements unlocked", "Erfolge freigeschaltet")),
        };
        // Many at once (e.g. on the first start) would not fit.
        let mut text = names.iter().take(3).cloned().collect::<Vec<_>>().join(" · ");
        if names.len() > 3 {
            text.push_str(" …");
        }
        self.with_state(|s| {
            s.set_achievement_title(title.into());
            s.set_achievement_text(text.into());
            s.set_achievement_open(true);
        });
        self.achievement_until = Some(Instant::now() + NOTICE_TIME);
    }

    pub(super) fn refresh_achievements(&self) {
        let state = &self.store.state;
        let facts = Facts::collect(state, &self.lib, Local::now().date_naive());
        let cards: Vec<AchievementCard> = ACHIEVEMENTS
            .iter()
            .map(|a| {
                let unlocked = state.achievements.get(a.id);
                let value = (a.value)(&facts).min(a.goal);
                let status = match unlocked {
                    Some(day) => NaiveDate::parse_from_str(day, "%Y-%m-%d").map_or_else(|_| day.clone(), |d| d.format("%d.%m.%Y").to_string()),
                    None if a.goal > 1 => format!("{} / {}", thousands(value), thousands(a.goal)),
                    None => String::new(),
                };
                let (name, info) = if a.group == Group::Secret && unlocked.is_none() {
                    ("???".to_string(), tr("Secret achievement", "Geheimer Erfolg"))
                } else {
                    (tr(a.name.0, a.name.1), tr(a.info.0, a.info.1))
                };
                AchievementCard {
                    name: name.into(),
                    info: info.into(),
                    status: status.into(),
                    group: match a.group {
                        Group::Habit => 0,
                        Group::Keys => 1,
                        Group::Learning => 2,
                        Group::Secret => 3,
                    },
                    unlocked: unlocked.is_some(),
                    progress: value as f32 / a.goal as f32,
                    show_progress: unlocked.is_none() && a.goal > 1,
                }
            })
            .collect();
        let summary = format!("{} / {}", cards.iter().filter(|c| c.unlocked).count(), cards.len());
        self.with_state(|s| {
            s.set_achievements(model(cards));
            s.set_achievements_summary(summary.into());
        });
    }
}
