//! Pattern sequencer: plays a looped note pattern on the live synth from a timing thread.
//! Used by the jam session (accompaniment) and the loop station (recorded tracks).

use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::synth::Synth;

/// Ticks per quarter note.
pub const PPQ: u32 = 96;
/// General MIDI drum channel (0-based).
pub const DRUM_CH: u8 = 9;
const CC_SUSTAIN: u8 = 64;
/// Metronome sounds (GM drum map: high / low wood block).
const CLICK_ACCENT: u8 = 76;
const CLICK: u8 = 77;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    On,
    Off,
    Cc,
}

/// One event of a pattern. `val` is the velocity (notes) or the controller value (CC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ev {
    pub tick: u32,
    pub ch: u8,
    pub kind: Kind,
    pub key: u8,
    pub val: u8,
}

impl Ev {
    pub fn on(tick: u32, ch: u8, key: u8, vel: u8) -> Ev {
        Ev { tick, ch, kind: Kind::On, key, val: vel }
    }
    pub fn off(tick: u32, ch: u8, key: u8) -> Ev {
        Ev { tick, ch, kind: Kind::Off, key, val: 0 }
    }
}

/// A loop of events, sorted by tick (note-offs before note-ons at the same tick).
#[derive(Debug, Clone, Default)]
pub struct Pattern {
    pub len: u32,
    pub events: Vec<Ev>,
}

impl Pattern {
    pub fn new(len: u32, mut events: Vec<Ev>) -> Pattern {
        let len = len.max(PPQ);
        events.retain(|e| e.tick < len);
        events.sort_by_key(|e| (e.tick, e.kind != Kind::Off));
        Pattern { len, events }
    }
}

/// When a new pattern replaces the playing one.
#[derive(Debug, Clone, Copy)]
pub enum SwapAt {
    /// Immediately, keeping the position inside the loop.
    Now,
    /// At the next bar line; the new pattern starts from its beginning.
    NextBar,
}

#[derive(Debug, Clone, Copy)]
pub struct Position {
    /// Ticks since the start of playback (negative during the count-in).
    pub abs: f64,
    /// Position inside the current pattern (0 during the count-in).
    pub local: f64,
}

struct Transport {
    running: bool,
    quit: bool,
    pattern: Arc<Pattern>,
    pending: Option<(Arc<Pattern>, f64)>,
    bpm: f64,
    beats_per_bar: u32,
    metronome: bool,
    /// Absolute tick at which the current pattern started (its local tick 0).
    origin: f64,
    anchor: Instant,
    anchor_tick: f64,
    processed: f64,
    sounding: Vec<(u8, u8)>,
    muted: u16,
}

impl Transport {
    fn now_tick(&self, at: Instant) -> f64 {
        let secs = if at >= self.anchor {
            (at - self.anchor).as_secs_f64()
        } else {
            -(self.anchor - at).as_secs_f64()
        };
        self.anchor_tick + secs * self.bpm / 60.0 * PPQ as f64
    }

    fn local(&self, abs: f64) -> f64 {
        if abs < self.origin { 0.0 } else { (abs - self.origin).rem_euclid(self.pattern.len as f64) }
    }

    fn bar_ticks(&self) -> f64 {
        (self.beats_per_bar * PPQ) as f64
    }
}

struct Shared {
    t: Mutex<Transport>,
    cv: Condvar,
    synth: Arc<Synth>,
}

pub struct Sequencer {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Sequencer {
    pub fn new(synth: Arc<Synth>) -> Sequencer {
        let shared = Arc::new(Shared {
            t: Mutex::new(Transport {
                running: false,
                quit: false,
                pattern: Arc::new(Pattern::new(PPQ * 4, Vec::new())),
                pending: None,
                bpm: 100.0,
                beats_per_bar: 4,
                metronome: false,
                origin: 0.0,
                anchor: Instant::now(),
                anchor_tick: 0.0,
                processed: 0.0,
                sounding: Vec::new(),
                muted: 0,
            }),
            cv: Condvar::new(),
            synth,
        });
        let worker = shared.clone();
        let thread = std::thread::Builder::new()
            .name("sequencer".into())
            .spawn(move || run(&worker))
            .ok();
        Sequencer { shared, thread }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Transport> {
        self.shared.t.lock().unwrap()
    }

    /// Starts playback from the beginning, optionally after a count-in of whole bars.
    pub fn start(&self, count_in_bars: u32) {
        let mut t = self.lock();
        silence(&self.shared.synth, &mut t);
        t.anchor = Instant::now();
        t.anchor_tick = -(count_in_bars as f64) * t.bar_ticks();
        t.processed = t.anchor_tick;
        t.origin = 0.0;
        if let Some((p, _)) = t.pending.take() {
            t.pattern = p;
        }
        t.running = true;
        self.shared.cv.notify_all();
    }

    pub fn stop(&self) {
        let mut t = self.lock();
        t.running = false;
        if let Some((p, _)) = t.pending.take() {
            t.pattern = p;
        }
        silence(&self.shared.synth, &mut t);
    }

    pub fn set_bpm(&self, bpm: f64) {
        let mut t = self.lock();
        let now = Instant::now();
        t.anchor_tick = t.now_tick(now);
        t.anchor = now;
        t.bpm = bpm.clamp(30.0, 300.0);
    }

    pub fn set_metronome(&self, on: bool) {
        self.lock().metronome = on;
    }

    /// Mutes channels (bit n = channel n); muted channels get no new note-ons.
    pub fn set_muted(&self, mask: u16) {
        let mut t = self.lock();
        let newly = mask & !t.muted;
        t.muted = mask;
        for ch in 0..16u8 {
            if newly & (1 << ch) != 0 {
                self.shared.synth.channel_notes_off(ch);
                self.shared.synth.cc_ch(ch, CC_SUSTAIN, 0);
                t.sounding.retain(|&(c, _)| c != ch);
            }
        }
    }

    /// Replaces the pattern. With `SwapAt::Now`, events of `catch_up` that lie before the
    /// current position in this pass are started right away (e.g. a just recorded track
    /// whose first notes would otherwise be missed until the next pass).
    pub fn set_pattern(&self, pattern: Pattern, at: SwapAt, catch_up: &[Ev]) {
        let mut t = self.lock();
        let pattern = Arc::new(pattern);
        if !t.running {
            t.pattern = pattern;
            t.pending = None;
            return;
        }
        let now = t.now_tick(Instant::now()).max(t.processed);
        match at {
            SwapAt::Now => {
                let local = t.local(now);
                let old_len = t.pattern.len as f64;
                let new_len = pattern.len as f64;
                if now >= t.origin {
                    // Keep the phase inside the loop.
                    let cycle_start = now - local;
                    let phase = local % new_len;
                    t.origin = if new_len == old_len { t.origin } else { cycle_start + local - phase };
                }
                silence_notes(&self.shared.synth, &mut t);
                t.pattern = pattern;
                t.pending = None;
                let local = t.local(now);
                if now >= t.origin {
                    let synth = self.shared.synth.clone();
                    for e in catch_up {
                        let off_passed = catch_up
                            .iter()
                            .any(|o| o.kind == Kind::Off && o.ch == e.ch && o.key == e.key && o.tick > e.tick && (o.tick as f64) < local);
                        if e.kind == Kind::On && (e.tick as f64) < local && !off_passed && t.muted & (1 << e.ch) == 0 {
                            synth.note_on_ch(e.ch, e.key, e.val);
                            t.sounding.push((e.ch, e.key));
                        }
                    }
                }
            }
            SwapAt::NextBar => {
                let bar = t.bar_ticks();
                let at = if now < 0.0 { 0.0 } else { ((now / bar).floor() + 1.0) * bar };
                t.pending = Some((pattern, at));
            }
        }
    }

    pub fn position(&self) -> Option<Position> {
        let t = self.lock();
        if !t.running {
            return None;
        }
        let abs = t.now_tick(Instant::now());
        Some(Position { abs, local: t.local(abs) })
    }

    /// Converts a point in time into an absolute tick (for recording).
    pub fn tick_at(&self, at: Instant) -> f64 {
        self.lock().now_tick(at)
    }

    pub fn origin(&self) -> f64 {
        self.lock().origin
    }
}

impl Drop for Sequencer {
    fn drop(&mut self) {
        {
            let mut t = self.lock();
            t.quit = true;
            silence(&self.shared.synth, &mut t);
        }
        self.shared.cv.notify_all();
        if let Some(th) = self.thread.take() {
            let _ = th.join();
        }
    }
}

fn silence_notes(synth: &Synth, t: &mut Transport) {
    for (ch, key) in t.sounding.drain(..) {
        synth.note_off_ch(ch, key);
    }
}

fn silence(synth: &Synth, t: &mut Transport) {
    silence_notes(synth, t);
    for ch in 1..16u8 {
        synth.cc_ch(ch, CC_SUSTAIN, 0);
    }
}

fn run(shared: &Shared) {
    let mut t = shared.t.lock().unwrap();
    loop {
        if t.quit {
            return;
        }
        if !t.running {
            t = shared.cv.wait(t).unwrap();
            continue;
        }
        let now = t.now_tick(Instant::now());
        if now > t.processed {
            let from = t.processed;
            process(shared, &mut t, from, now);
            t.processed = now;
        }
        t = shared.cv.wait_timeout(t, Duration::from_millis(1)).unwrap().0;
    }
}

/// Emits everything in the absolute tick range [a, b).
fn process(shared: &Shared, t: &mut Transport, mut a: f64, b: f64) {
    const EPS: f64 = 1e-6;
    while a < b - EPS {
        // Before the pattern starts (count-in): only metronome clicks.
        if a < t.origin - EPS {
            let end = b.min(t.origin);
            clicks(shared, t, a, end, true);
            a = end;
            continue;
        }
        let len = t.pattern.len as f64;
        let local_a = (a - t.origin).rem_euclid(len);
        let cycle_end = a - local_a + len;
        let mut seg_end = b.min(cycle_end);
        let pending_at = t.pending.as_ref().map(|(_, at)| *at);
        if let Some(at) = pending_at.filter(|&at| at > a + EPS && at < seg_end) {
            seg_end = at;
        }
        let local_b = local_a + (seg_end - a);
        let pattern = t.pattern.clone();
        let start = pattern.events.partition_point(|e| (e.tick as f64) < local_a - EPS);
        for e in &pattern.events[start..] {
            if e.tick as f64 >= local_b - EPS {
                break;
            }
            emit(shared, t, e);
        }
        clicks(shared, t, a, seg_end, false);
        a = seg_end;
        if let Some(at) = pending_at.filter(|&at| (at - a).abs() < EPS || at < a) {
            let _ = at;
            if let Some((p, _)) = t.pending.take() {
                silence_notes(&shared.synth, t);
                t.pattern = p;
                t.origin = a;
            }
        }
    }
}

fn emit(shared: &Shared, t: &mut Transport, e: &Ev) {
    let synth = &shared.synth;
    match e.kind {
        Kind::On => {
            if t.muted & (1 << e.ch) != 0 {
                return;
            }
            if t.sounding.contains(&(e.ch, e.key)) {
                synth.note_off_ch(e.ch, e.key);
            } else {
                t.sounding.push((e.ch, e.key));
            }
            synth.note_on_ch(e.ch, e.key, e.val);
        }
        Kind::Off => {
            if let Some(i) = t.sounding.iter().position(|&s| s == (e.ch, e.key)) {
                t.sounding.swap_remove(i);
                synth.note_off_ch(e.ch, e.key);
            }
        }
        Kind::Cc => {
            if t.muted & (1 << e.ch) == 0 || e.val == 0 {
                synth.cc_ch(e.ch, e.key, e.val);
            }
        }
    }
}

/// Metronome clicks on every beat in [a, b) (always during the count-in).
fn clicks(shared: &Shared, t: &Transport, a: f64, b: f64, count_in: bool) {
    if !(t.metronome || count_in) {
        return;
    }
    let ppq = PPQ as f64;
    let mut beat = (a / ppq).ceil();
    while beat * ppq < b {
        let accent = (beat as i64).rem_euclid(t.beats_per_bar as i64) == 0;
        let key = if accent { CLICK_ACCENT } else { CLICK };
        shared.synth.note_off_ch(DRUM_CH, key);
        shared.synth.note_on_ch(DRUM_CH, key, if accent { 110 } else { 80 });
        beat += 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_sorting() {
        let p = Pattern::new(PPQ * 4, vec![Ev::on(10, 1, 60, 100), Ev::off(10, 1, 62), Ev::on(0, 1, 62, 90), Ev::on(999, 1, 1, 1)]);
        assert_eq!(p.events.len(), 3);
        assert_eq!(p.events[0].tick, 0);
        assert_eq!(p.events[1].kind, Kind::Off);
    }
}
