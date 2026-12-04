//! Achievements: derived from the saved statistics and learning progress.

use chrono::NaiveDate;

use crate::library::{CourseType, Library};
use crate::rhythm::RHYTHMS;
use crate::scales::SCALES;
use crate::state::State;
use crate::stats;
use crate::trainer::LEVELS;

/// Chords found faster than this count as quick.
const QUICK_CHORD_MS: u32 = 1000;
/// Length of a break (days without practice) after which coming back is rewarded.
const BREAK_DAYS: u32 = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Habit,
    Keys,
    Learning,
    /// Not revealed before it is unlocked.
    Secret,
}

pub struct Achievement {
    /// Stable key in the saved state.
    pub id: &'static str,
    pub group: Group,
    /// English and German texts.
    pub name: (&'static str, &'static str),
    pub info: (&'static str, &'static str),
    pub goal: u32,
    /// Progress towards `goal`.
    pub value: fn(&Facts) -> u32,
}

/// Everything the achievements depend on.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub streak: u32,
    pub longest_streak: u32,
    /// Most minutes practised on one day.
    pub best_day_minutes: u32,
    /// Longest break (days) that ended with practice.
    pub longest_break: u32,
    pub notes: u32,
    pub lessons_done: u32,
    pub courses_done: u32,
    /// Chord trainer levels with three stars.
    pub perfect_levels: u32,
    pub quick_chords: u32,
    /// Scales finished with both hands, and those with three stars for both.
    pub scales_done: u32,
    pub perfect_scales: u32,
    /// Rhythms with three stars.
    pub perfect_rhythms: u32,
    pub cats: u32,
}

impl Facts {
    pub fn collect(state: &State, lib: &Library, today: NaiveDate) -> Facts {
        let is_done = |key: &str| state.progress.get(key).is_some_and(|p| p.done);
        let both_hands = |min: u8| {
            let reached = |id: &str, hand: &str| state.scales.stars.get(&format!("{id}/{hand}")).is_some_and(|&s| s >= min);
            SCALES.iter().filter(|s| reached(s.id, "R") && reached(s.id, "L")).count() as u32
        };
        Facts {
            streak: stats::streak(&state.practice, today),
            longest_streak: stats::longest_streak(&state.practice),
            best_day_minutes: state.practice.values().map(|d| d.secs / 60).max().unwrap_or(0),
            longest_break: stats::longest_break(&state.practice),
            notes: stats::total(&state.practice).notes,
            lessons_done: state.progress.values().filter(|p| p.done).count() as u32,
            courses_done: lib
                .courses
                .iter()
                .filter(|c| c.kind == CourseType::Course && !c.lessons.is_empty() && c.lessons.iter().all(|l| is_done(&l.key)))
                .count() as u32,
            perfect_levels: state.trainer.stars.values().filter(|&&s| s >= 3).count() as u32,
            quick_chords: state.trainer.best_ms.values().filter(|&&ms| ms < QUICK_CHORD_MS).count() as u32,
            scales_done: both_hands(1),
            perfect_scales: both_hands(3),
            perfect_rhythms: state.rhythm.stars.values().filter(|&&s| s >= 3).count() as u32,
            cats: state.cats,
        }
    }

    /// The current streak, unless an earlier one already reached `goal`.
    fn streak_towards(&self, goal: u32) -> u32 {
        if self.longest_streak >= goal { goal } else { self.streak }
    }
}

pub const ACHIEVEMENTS: &[Achievement] = &[
    Achievement {
        id: "streak-3",
        group: Group::Habit,
        name: ("Warmed up", "Warmgespielt"),
        info: ("Practise 3 days in a row", "3 Tage in Folge üben"),
        goal: 3,
        value: |f| f.streak_towards(3),
    },
    Achievement {
        id: "streak-7",
        group: Group::Habit,
        name: ("Week's work", "Wochenwerk"),
        info: ("Practise 7 days in a row", "7 Tage in Folge üben"),
        goal: 7,
        value: |f| f.streak_towards(7),
    },
    Achievement {
        id: "streak-30",
        group: Group::Habit,
        name: ("The neighbours know you", "Die Nachbarn kennen dich"),
        info: ("Practise 30 days in a row", "30 Tage in Folge üben"),
        goal: 30,
        value: |f| f.streak_towards(30),
    },
    Achievement {
        id: "long-day",
        group: Group::Habit,
        name: ("Staying power", "Sitzfleisch"),
        info: ("Practise 60 minutes in one day", "60 Minuten an einem Tag üben"),
        goal: 60,
        value: |f| f.best_day_minutes,
    },
    Achievement {
        id: "comeback",
        group: Group::Habit,
        name: ("Da capo", "Da capo"),
        info: ("Come back after a break of two weeks", "Nach zwei Wochen Pause wieder üben"),
        goal: 1,
        value: |f| (f.longest_break >= BREAK_DAYS) as u32,
    },
    Achievement {
        id: "notes-1",
        group: Group::Keys,
        name: ("First note", "Erster Ton"),
        info: ("Play your first note", "Den ersten Ton spielen"),
        goal: 1,
        value: |f| f.notes,
    },
    Achievement {
        id: "notes-10000",
        group: Group::Keys,
        name: ("Ten thousand notes", "Zehntausend Töne"),
        info: ("Play 10,000 notes", "10.000 Töne spielen"),
        goal: 10_000,
        value: |f| f.notes,
    },
    Achievement {
        id: "notes-100000",
        group: Group::Keys,
        name: ("Call the technician", "Klaviertechniker rufen"),
        info: ("Play 100,000 notes", "100.000 Töne spielen"),
        goal: 100_000,
        value: |f| f.notes,
    },
    Achievement {
        id: "lesson",
        group: Group::Learning,
        name: ("Roll film", "Film ab"),
        info: ("Complete your first lesson", "Die erste Lektion abschließen"),
        goal: 1,
        value: |f| f.lessons_done,
    },
    Achievement {
        id: "course",
        group: Group::Learning,
        name: ("End credits", "Abspann"),
        info: ("Complete a whole course", "Einen ganzen Kurs abschließen"),
        goal: 1,
        value: |f| f.courses_done,
    },
    Achievement {
        id: "chord-levels",
        group: Group::Learning,
        name: ("Firm grip", "Griffsicher"),
        info: ("Three stars in every chord level", "Drei Sterne in jedem Akkord-Level"),
        goal: LEVELS.len() as u32,
        value: |f| f.perfect_levels,
    },
    Achievement {
        id: "quick-chord",
        group: Group::Learning,
        name: ("Quick draw", "Blitzgriff"),
        info: ("Find a chord in under a second", "Einen Akkord in unter 1 Sekunde greifen"),
        goal: 1,
        value: |f| f.quick_chords,
    },
    Achievement {
        id: "both-hands",
        group: Group::Learning,
        name: ("Ambidextrous", "Beidhänder"),
        info: ("Three stars for a scale with each hand", "Drei Sterne für eine Tonleiter mit jeder Hand"),
        goal: 1,
        value: |f| f.perfect_scales,
    },
    Achievement {
        id: "all-scales",
        group: Group::Learning,
        name: ("Scale climber", "Tonleiter-Alpinist"),
        info: ("Finish every scale with each hand", "Jede Tonleiter mit jeder Hand schaffen"),
        goal: SCALES.len() as u32,
        value: |f| f.scales_done,
    },
    Achievement {
        id: "all-rhythms",
        group: Group::Learning,
        name: ("Clockwork", "Uhrwerk"),
        info: ("Three stars for every rhythm", "Drei Sterne für jeden Rhythmus"),
        goal: RHYTHMS.len() as u32,
        value: |f| f.perfect_rhythms,
    },
    Achievement {
        id: "cat",
        group: Group::Secret,
        name: ("Kitten on the keys", "Katzenmusik"),
        info: ("Let a cat walk over the keys", "Eine Katze über die Tasten laufen lassen"),
        goal: 1,
        value: |f| f.cats,
    },
];

/// Stores newly reached achievements with today's date and returns them.
pub fn unlock(state: &mut State, lib: &Library, today: NaiveDate) -> Vec<&'static Achievement> {
    if ACHIEVEMENTS.iter().all(|a| state.achievements.contains_key(a.id)) {
        return Vec::new();
    }
    let facts = Facts::collect(state, lib, today);
    let new: Vec<_> = ACHIEVEMENTS
        .iter()
        .filter(|a| !state.achievements.contains_key(a.id) && (a.value)(&facts) >= a.goal)
        .collect();
    for a in &new {
        state.achievements.insert(a.id.to_string(), stats::day_key(today));
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::LessonProgress;
    use crate::stats::PracticeDay;

    fn date(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn ids(list: &[&Achievement]) -> Vec<&'static str> {
        list.iter().map(|a| a.id).collect()
    }

    #[test]
    fn ids_are_unique() {
        let set: std::collections::BTreeSet<_> = ACHIEVEMENTS.iter().map(|a| a.id).collect();
        assert_eq!(set.len(), ACHIEVEMENTS.len());
    }

    #[test]
    fn nothing_at_the_start() {
        assert!(unlock(&mut State::default(), &Library::default(), date("2026-12-04")).is_empty());
    }

    #[test]
    fn unlocks_once_and_survives_a_reset() {
        let mut state = State::default();
        // An old streak counts, too.
        for d in ["2026-11-01", "2026-11-02", "2026-11-03"] {
            state.practice.insert(d.into(), PracticeDay { secs: 120, notes: 10, ..Default::default() });
        }
        state.progress.insert("a".into(), LessonProgress { done: true, ..Default::default() });
        let today = date("2026-12-04");
        assert_eq!(ids(&unlock(&mut state, &Library::default(), today)), ["streak-3", "notes-1", "lesson"]);
        assert!(unlock(&mut state, &Library::default(), today).is_empty());
        state.practice.clear();
        assert!(unlock(&mut state, &Library::default(), today).is_empty());
        assert_eq!(state.achievements["streak-3"], "2026-12-04");
    }

    #[test]
    fn trainers() {
        let mut state = State::default();
        for i in 1..=LEVELS.len() {
            state.trainer.stars.insert(i.to_string(), 3);
        }
        state.trainer.best_ms.insert("C".into(), 999);
        for s in SCALES {
            state.scales.stars.insert(format!("{}/R", s.id), 3);
            state.scales.stars.insert(format!("{}/L", s.id), 1);
        }
        for r in RHYTHMS {
            state.rhythm.stars.insert(r.id.into(), 3);
        }
        let today = date("2026-12-04");
        assert_eq!(ids(&unlock(&mut state, &Library::default(), today)), ["chord-levels", "quick-chord", "all-scales", "all-rhythms"]);
        state.scales.stars.insert("C/L".into(), 3);
        assert_eq!(ids(&unlock(&mut state, &Library::default(), today)), ["both-hands"]);
    }
}
