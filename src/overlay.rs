//! The layer-shell overlay: a full-screen surface on the compositor's overlay layer that takes the keyboard,
//! draws a State into a shared-memory buffer and feeds it key presses. Talks to Wayland directly.

use crate::render::{self, Fonts};
use crate::state::State;
use smithay_client_toolkit::reexports::client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_seat, wl_shm, wl_surface},
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::calloop::{
        EventLoop,
        timer::{TimeoutAction, Timer},
    },
    reexports::calloop_wayland_source::WaylandSource,
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::time::Duration;
use tiny_skia::Pixmap;

struct Overlay {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    shm: Shm,
    layer: LayerSurface,
    pool: SlotPool,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    state: State<'static>,
    fonts: Fonts,
    width: u32,
    height: u32,
    configured: bool,
    exit: bool,
    /// Keys fed in by HINTS_KEYS, for demos and recordings.
    script: VecDeque<(&'static str, Option<char>)>,
}

/// HINTS_KEYS="a s Return": a script of key presses fed to the overlay one by one every HINTS_KEY_DELAY
/// milliseconds (default 800), as if typed. Special keys by name (Escape, Return, Tab, BackSpace, space), anything
/// else is typed character by character, so a label like "sh" can be written as is. Meant for screen recordings
/// and for trying the overlay without a keyboard.
fn parse_script(keys: &str) -> VecDeque<(&'static str, Option<char>)> {
    let mut script = VecDeque::new();
    for token in keys.split_whitespace() {
        match token {
            "Escape" => script.push_back(("Escape", None)),
            "Return" => script.push_back(("Return", None)),
            "Tab" => script.push_back(("Tab", None)),
            "BackSpace" => script.push_back(("BackSpace", None)),
            "space" => script.push_back(("space", None)),
            _ => script.extend(
                token
                    .chars()
                    .filter(char::is_ascii_graphic)
                    .map(|c| ("", Some(c))),
            ),
        }
    }
    script
}

/// Show the overlay for `state` until a key ends it. The state is closed on the way out.
pub fn run(state: State<'static>) -> Result<(), String> {
    let fonts = Fonts::load()?;
    let conn = Connection::connect_to_env()
        .map_err(|e| format!("cannot connect to the Wayland compositor: {e}"))?;
    let (globals, queue) =
        registry_queue_init(&conn).map_err(|e| format!("Wayland registry: {e}"))?;
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh)
        .map_err(|_| "the compositor has no wl_compositor".to_string())?;
    let layer_shell = LayerShell::bind(&globals, &qh)
        .map_err(|_| "the compositor does not support wlr-layer-shell".to_string())?;
    let shm = Shm::bind(&globals, &qh).map_err(|_| "the compositor has no wl_shm".to_string())?;

    let surface = compositor.create_surface(&qh);
    let layer = layer_shell.create_layer_surface(&qh, surface, Layer::Overlay, Some("hints"), None);
    layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
    layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    layer.set_exclusive_zone(-1);
    layer.set_size(0, 0);
    layer.commit(); // the compositor answers with the size to draw at

    let pool = SlotPool::new(1366 * 768 * 4, &shm).map_err(|e| format!("shared memory: {e}"))?;
    let script = std::env::var("HINTS_KEYS")
        .map(|k| parse_script(&k))
        .unwrap_or_default();
    let delay = Duration::from_millis(
        std::env::var("HINTS_KEY_DELAY")
            .ok()
            .and_then(|d| d.parse().ok())
            .unwrap_or(800),
    );
    let mut overlay = Overlay {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        shm,
        layer,
        pool,
        keyboard: None,
        state,
        fonts,
        width: 0,
        height: 0,
        configured: false,
        exit: false,
        script,
    };
    let result = (|| {
        let mut event_loop: EventLoop<Overlay> =
            EventLoop::try_new().map_err(|e| format!("event loop: {e}"))?;
        WaylandSource::new(conn.clone(), queue)
            .insert(event_loop.handle())
            .map_err(|e| format!("event loop: {e}"))?;
        if !overlay.script.is_empty() {
            event_loop
                .handle()
                .insert_source(
                    Timer::from_duration(delay * 2),
                    move |_, _, o: &mut Overlay| match o.script.pop_front() {
                        Some((name, ch)) => {
                            o.key(name, ch);
                            TimeoutAction::ToDuration(delay)
                        }
                        None => TimeoutAction::Drop,
                    },
                )
                .map_err(|e| format!("event loop: {e}"))?;
        }
        while !overlay.exit {
            event_loop
                .dispatch(None, &mut overlay)
                .map_err(|e| format!("Wayland: {e}"))?;
        }
        Ok(())
    })();
    overlay.state.close();
    result
}

impl Overlay {
    fn key(&mut self, name: &str, ch: Option<char>) {
        if std::env::var_os("HINTS_DEBUG").is_some() {
            eprintln!("key: name={name:?} char={ch:?}");
        }
        if self.state.key(name, ch) {
            self.exit = true;
        } else {
            self.draw();
        }
    }

    fn draw(&mut self) {
        let (w, h) = (self.width.max(1), self.height.max(1));
        let Some(mut pm) = Pixmap::new(w, h) else {
            return;
        };
        render::draw(&mut pm, &self.fonts, &self.state);
        let Ok((buffer, canvas)) =
            self.pool
                .create_buffer(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Argb8888)
        else {
            return;
        };
        render::to_argb8888(&pm, canvas);
        self.layer
            .wl_surface()
            .damage_buffer(0, 0, w as i32, h as i32);
        if buffer.attach_to(self.layer.wl_surface()).is_ok() {
            self.layer.commit();
        }
    }
}

fn key_name(sym: Keysym) -> &'static str {
    match sym {
        Keysym::Escape => "Escape",
        Keysym::space => "space",
        Keysym::Return | Keysym::KP_Enter => "Return",
        Keysym::BackSpace => "BackSpace",
        Keysym::Tab | Keysym::ISO_Left_Tab => "Tab",
        _ => "",
    }
}

/// A key press as State wants it: the key's name if it is one of the special keys, and its character if it has a
/// printable ASCII one (what the keyboard layout and modifiers make of it).
pub fn classify(sym: Keysym, utf8: Option<&str>) -> (&'static str, Option<char>) {
    (
        key_name(sym),
        utf8.and_then(|s| s.chars().next())
            .filter(char::is_ascii_graphic),
    )
}

impl KeyboardHandler for Overlay {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        let (name, ch) = classify(event.keysym, event.utf8.as_deref());
        self.key(name, ch);
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
    }
}

impl LayerShellHandler for Overlay {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.exit = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        self.width = NonZeroU32::new(configure.new_size.0).map_or(1366, NonZeroU32::get);
        self.height = NonZeroU32::new(configure.new_size.1).map_or(768, NonZeroU32::get);
        self.configured = true;
        self.draw();
    }
}

impl CompositorHandler for Overlay {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Overlay {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl SeatHandler for Overlay {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seat_state.get_keyboard(qh, &seat, None).ok();
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard
            && let Some(k) = self.keyboard.take()
        {
            k.release();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl ShmHandler for Overlay {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

delegate_registry!(Overlay);

impl ProvidesRegistryState for Overlay {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

delegate_dispatch2!(Overlay);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_parses_names_and_characters() {
        let keys: Vec<_> = parse_script("a  Return / Tab sh").into_iter().collect();
        assert_eq!(
            keys,
            [
                ("", Some('a')),
                ("Return", None),
                ("", Some('/')),
                ("Tab", None),
                ("", Some('s')),
                ("", Some('h'))
            ]
        );
        assert!(parse_script("   ").is_empty());
    }

    #[test]
    fn letters_digits_and_punctuation_are_characters() {
        assert_eq!(classify(Keysym::a, Some("a")), ("", Some('a')));
        assert_eq!(classify(Keysym::A, Some("A")), ("", Some('A')));
        assert_eq!(classify(Keysym::_5, Some("5")), ("", Some('5')));
        assert_eq!(classify(Keysym::slash, Some("/")), ("", Some('/')));
    }

    #[test]
    fn special_keys_have_names_and_no_character() {
        assert_eq!(classify(Keysym::Escape, Some("\u{1b}")), ("Escape", None));
        assert_eq!(classify(Keysym::Return, Some("\r")), ("Return", None));
        assert_eq!(classify(Keysym::KP_Enter, Some("\r")), ("Return", None));
        assert_eq!(
            classify(Keysym::BackSpace, Some("\u{8}")),
            ("BackSpace", None)
        );
        assert_eq!(classify(Keysym::Tab, Some("\t")), ("Tab", None));
        assert_eq!(classify(Keysym::ISO_Left_Tab, None), ("Tab", None));
        assert_eq!(classify(Keysym::space, Some(" ")), ("space", None)); // a space is not a label character
    }

    #[test]
    fn keys_without_text_or_non_ascii_text_have_neither() {
        assert_eq!(classify(Keysym::Shift_L, None), ("", None));
        assert_eq!(classify(Keysym::Left, None), ("", None));
        assert_eq!(classify(Keysym::eacute, Some("é")), ("", None));
    }
}
