//! Screen keyboard of GNOME for the text fields.
//!
//! GNOME Shell only opens its screen keyboard when a client enables text input *again* while
//! it is already enabled (GTK does so on every tap), and its delete key needs to know the text
//! around the cursor. winit does neither, so a second text input object on the same Wayland
//! connection adds both. Typed text still arrives through winit.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use slint::platform::{Key, WindowEvent};
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use slint::{ComponentHandle, SharedString};
use wayland_backend::client::Backend;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, delegate_noop};
use wayland_protocols::wp::text_input::zv3::client::{zwp_text_input_manager_v3, zwp_text_input_v3};

use crate::{AppWindow, TextFocus};

/// Without a tick for this long no field has the focus any more.
const FOCUS_TIMEOUT: Duration = Duration::from_millis(300);

/// Bytes to delete before and after the cursor.
type Deletion = (u32, u32);

#[derive(Default)]
struct Events {
    pending: Deletion,
    deletions: Vec<Deletion>,
}

impl Dispatch<zwp_text_input_v3::ZwpTextInputV3, ()> for Events {
    fn event(
        state: &mut Self,
        _: &zwp_text_input_v3::ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_text_input_v3::Event::DeleteSurroundingText { before_length, after_length } => {
                state.pending = (before_length, after_length);
            }
            zwp_text_input_v3::Event::Done { .. } => {
                let deletion = std::mem::take(&mut state.pending);
                if deletion != (0, 0) {
                    state.deletions.push(deletion);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Events {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Events: ignore wl_seat::WlSeat);
delegate_noop!(Events: ignore zwp_text_input_manager_v3::ZwpTextInputManagerV3);

struct TextInput {
    connection: Connection,
    queue: EventQueue<Events>,
    events: Events,
    object: zwp_text_input_v3::ZwpTextInputV3,
}

impl TextInput {
    /// `None` if this is not a GNOME Wayland session.
    fn new(window: &slint::Window) -> Option<TextInput> {
        if !std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("GNOME")) {
            return None;
        }
        let display = window.with_winit_window(|w| match w.display_handle().ok()?.as_raw() {
            RawDisplayHandle::Wayland(h) => Some(h.display),
            _ => None,
        })??;
        // SAFETY: the display belongs to winit and lives as long as the event loop, and this
        // object is only used from callbacks of that event loop.
        let backend = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<Events>(&connection).ok()?;
        let qh = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ()).ok()?;
        let manager: zwp_text_input_manager_v3::ZwpTextInputManagerV3 = globals.bind(&qh, 1..=1, ()).ok()?;
        let object = manager.get_text_input(&seat, &qh, ());
        Some(TextInput { connection, queue, events: Events::default(), object })
    }

    /// Sends the text around the cursor; `show` also opens the screen keyboard.
    fn send(&self, field: &Field, show: bool) {
        if show {
            self.object.enable();
        }
        self.object.set_surrounding_text(field.text.to_string(), field.cursor, field.anchor);
        self.object.commit();
        let _ = self.connection.flush();
    }
}

#[derive(Clone, Default, PartialEq)]
struct Field {
    text: SharedString,
    cursor: i32,
    anchor: i32,
    /// x, y, width, height
    area: [f32; 4],
}

impl Field {
    /// How often backspace has to be pressed for a deletion.
    fn backspaces(&self, (before, _): Deletion) -> usize {
        if self.cursor != self.anchor {
            return 1; // deletes the selection
        }
        let end = self.cursor.max(0) as usize;
        let start = end.saturating_sub(before as usize);
        self.text.get(start..end).map_or(1, |s| s.chars().count())
    }
}

#[derive(Default)]
struct Osk {
    /// Created when a text field gets the focus for the first time.
    input: Option<Option<TextInput>>,
    field: Field,
    last_tick: Option<Instant>,
}

thread_local! {
    static OSK: RefCell<Osk> = RefCell::default();
}

pub fn connect(ui: &AppWindow) {
    let weak = ui.as_weak();
    ui.global::<TextFocus>().on_tick(move |text, cursor, anchor, x, y, w, h| {
        let Some(ui) = weak.upgrade() else { return };
        let field = Field { text, cursor, anchor, area: [x, y, w, h] };
        let backspaces = OSK.with_borrow_mut(|osk| osk.tick(ui.window(), field));
        for _ in 0..backspaces {
            let text: SharedString = Key::Backspace.into();
            ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            ui.window().dispatch_event(WindowEvent::KeyReleased { text });
        }
    });
}

/// A finger was lifted: tapping the focused field opens the keyboard again after it was closed.
pub fn tapped(x: f32, y: f32) {
    OSK.with_borrow(|osk| {
        let [left, top, width, height] = osk.field.area;
        let inside = (left..left + width).contains(&x) && (top..top + height).contains(&y);
        if let (true, true, Some(Some(input))) = (inside, osk.focused(), &osk.input) {
            input.send(&osk.field, true);
        }
    });
}

impl Osk {
    fn focused(&self) -> bool {
        self.last_tick.is_some_and(|t| t.elapsed() < FOCUS_TIMEOUT)
    }

    /// Returns how often backspace has to be pressed.
    fn tick(&mut self, window: &slint::Window, field: Field) -> usize {
        let newly_focused = !self.focused() || self.field.area != field.area;
        self.last_tick = Some(Instant::now());
        let Some(input) = self.input.get_or_insert_with(|| TextInput::new(window)) else { return 0 };
        if newly_focused || self.field != field {
            input.send(&field, newly_focused);
        }
        self.field = field;
        let _ = input.queue.dispatch_pending(&mut input.events);
        input.events.deletions.drain(..).map(|d| self.field.backspaces(d)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deletions() {
        let mut f = Field { text: "Für".into(), cursor: 4, anchor: 4, area: [0.0; 4] };
        assert_eq!(f.backspaces((1, 0)), 1);
        assert_eq!(f.backspaces((3, 0)), 2); // "ü" has two bytes
        assert_eq!(f.backspaces((9, 0)), 3);
        f.anchor = 0;
        assert_eq!(f.backspaces((4, 0)), 1);
    }
}
