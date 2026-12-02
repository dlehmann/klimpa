//! MIDI input: auto-connects to the first keyboard, forwards events to the synth
//! and tracks which notes are currently sounding.

use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use midir::{Ignore, MidiInput, MidiInputConnection};

use crate::looper::{TapEvent, TapKind};
use crate::synth::Synth;

/// Receives played notes while the loop station records.
pub type Tap = Arc<Mutex<Option<Sender<TapEvent>>>>;

fn send_tap(tap: &Tap, kind: TapKind) {
    if let Some(tx) = tap.lock().unwrap().as_ref() {
        let _ = tx.send(TapEvent { at: Instant::now(), kind });
    }
}

const CLIENT_NAME: &str = "Klimpa";

#[derive(Default, Clone)]
pub struct KeyState {
    /// Sounding pitch for each physical key that is held down.
    pub held_by_key: Vec<Option<u8>>,
    /// Pitches held on the on-screen keyboard.
    pub screen_held: Vec<bool>,
    pub sustain: bool,
}

impl KeyState {
    fn new() -> KeyState {
        KeyState { held_by_key: vec![None; 128], screen_held: vec![false; 128], sustain: false }
    }

    /// Sounding pitches of all held keys, sorted and deduplicated.
    pub fn sounding(&self) -> Vec<u8> {
        let mut v: Vec<u8> = self.held_by_key.iter().flatten().copied().collect();
        v.extend((0..128u8).filter(|&p| self.screen_held[p as usize]));
        v.sort_unstable();
        v.dedup();
        v
    }
}

type Notify = Arc<dyn Fn() + Send + Sync>;

pub struct Midi {
    scanner: Option<MidiInput>,
    connection: Option<(String, MidiInputConnection<()>)>,
    synth: Arc<Synth>,
    pub keys: Arc<Mutex<KeyState>>,
    /// Total transposition in semitones (transpose + 12 * octave).
    pub shift: Arc<AtomicI32>,
    pub tap: Tap,
    /// Number of notes played so far (MIDI keyboard and on-screen keyboard).
    pub notes: Arc<AtomicU64>,
    notify: Notify,
}

impl Midi {
    pub fn new(synth: Arc<Synth>, notify: impl Fn() + Send + Sync + 'static) -> Midi {
        Midi {
            scanner: MidiInput::new(&format!("{CLIENT_NAME} scan")).ok(),
            connection: None,
            synth,
            keys: Arc::new(Mutex::new(KeyState::new())),
            shift: Arc::new(AtomicI32::new(0)),
            tap: Arc::new(Mutex::new(None)),
            notes: Arc::new(AtomicU64::new(0)),
            notify: Arc::new(notify),
        }
    }

    /// Plays a note from the on-screen keyboard (the pitch is played as shown).
    pub fn screen_note(&self, pitch: u8, down: bool) {
        let Some(slot) = self.keys.lock().unwrap().screen_held.get_mut(pitch as usize).map(|s| {
            let was = *s;
            *s = down;
            was
        }) else {
            return;
        };
        if down && !slot {
            self.notes.fetch_add(1, Ordering::Relaxed);
            self.synth.note_on(pitch, 100);
            send_tap(&self.tap, TapKind::On(pitch, 100));
        } else if !down && slot {
            self.synth.note_off(pitch);
            send_tap(&self.tap, TapKind::Off(pitch));
        }
        (self.notify)();
    }

    pub fn connected_name(&self) -> Option<&str> {
        self.connection.as_ref().map(|(n, _)| n.as_str())
    }

    /// Call periodically: handles unplugging and plugging of keyboards.
    /// Returns true if the connection state changed.
    pub fn poll(&mut self) -> bool {
        let Some(scanner) = &self.scanner else { return false };
        let names: Vec<String> = scanner
            .ports()
            .iter()
            .filter_map(|p| scanner.port_name(p).ok())
            .collect();

        if let Some((name, _)) = &self.connection {
            if names.contains(name) {
                return false;
            }
            eprintln!("MIDI device '{name}' disappeared");
            self.connection = None;
            self.synth.all_notes_off();
            *self.keys.lock().unwrap() = KeyState::new();
            (self.notify)();
            return true;
        }

        let Some(target) = names
            .iter()
            .find(|n| !n.contains("Through") && !n.contains(CLIENT_NAME))
            .cloned()
        else {
            return false;
        };
        match self.connect(&target) {
            Ok(conn) => {
                eprintln!("MIDI connected: {target}");
                self.connection = Some((target, conn));
                true
            }
            Err(e) => {
                eprintln!("MIDI connect to '{target}' failed: {e}");
                false
            }
        }
    }

    fn connect(&self, port_name: &str) -> anyhow::Result<MidiInputConnection<()>> {
        let mut input = MidiInput::new(CLIENT_NAME)?;
        input.ignore(Ignore::All);
        let port = input
            .ports()
            .into_iter()
            .find(|p| input.port_name(p).ok().as_deref() == Some(port_name))
            .ok_or_else(|| anyhow::anyhow!("port vanished"))?;

        let synth = self.synth.clone();
        let keys = self.keys.clone();
        let shift = self.shift.clone();
        let tap = self.tap.clone();
        let notes = self.notes.clone();
        let notify = self.notify.clone();
        let conn = input
            .connect(
                &port,
                "in",
                move |_ts, msg, _| {
                    if msg.first().is_some_and(|s| s & 0xF0 == 0x90) && msg.get(2).is_some_and(|&v| v > 0) {
                        notes.fetch_add(1, Ordering::Relaxed);
                    }
                    if handle_message(msg, &synth, &keys, &tap, shift.load(Ordering::Relaxed)) {
                        notify();
                    }
                },
                (),
            )
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(conn)
    }
}

/// Returns true if the visible key state changed.
fn handle_message(msg: &[u8], synth: &Synth, keys: &Mutex<KeyState>, tap: &Tap, shift: i32) -> bool {
    let Some(&status) = msg.first() else { return false };
    let data1 = msg.get(1).copied().unwrap_or(0);
    let data2 = msg.get(2).copied().unwrap_or(0);
    match status & 0xF0 {
        0x90 if data2 > 0 => {
            let pitch = data1 as i32 + shift;
            if !(0..128).contains(&pitch) {
                return false;
            }
            let pitch = pitch as u8;
            let mut k = keys.lock().unwrap();
            if let Some(old) = k.held_by_key[data1 as usize].replace(pitch) {
                synth.note_off(old);
                send_tap(tap, TapKind::Off(old));
            }
            synth.note_on(pitch, data2);
            send_tap(tap, TapKind::On(pitch, data2));
            true
        }
        0x80 | 0x90 => {
            let mut k = keys.lock().unwrap();
            if let Some(pitch) = k.held_by_key[data1 as usize].take() {
                synth.note_off(pitch);
                send_tap(tap, TapKind::Off(pitch));
                true
            } else {
                false
            }
        }
        0xB0 => {
            synth.cc(data1, data2);
            if data1 == 64 {
                keys.lock().unwrap().sustain = data2 >= 64;
                send_tap(tap, TapKind::Sustain(data2 >= 64));
                return true;
            }
            false
        }
        0xE0 => {
            synth.pitch_bend(((data2 as u16) << 7) | data1 as u16);
            false
        }
        0xD0 => {
            synth.channel_pressure(data1);
            false
        }
        _ => false,
    }
}
