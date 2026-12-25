//! Linux platform implementation.
//!
//! This module provides the Linux-specific implementation using X11
//! through the x11rb crate.
//!
//! X11 has no scale factor for each window. The one used here is that of the
//! whole desktop, from the `Xft.dpi` resource or else from `GDK_SCALE`, as it
//! was when the app started.
//!
//! Text input follows the keyboard layout, but there is no support for dead
//! keys and input methods.

#![cfg(target_os = "linux")]

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::os::unix::io::AsRawFd;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection};
use x11rb::properties::{WmSizeHints, WmSizeHintsSpecification};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME};
use xkeysym::{key, Keysym};

use super::{ClickCounter, CloseBehavior, WindowPosition, WindowStyle};
use crate::element::context::Context;
use crate::element::ElementPtr;
use crate::support::canvas::Canvas;
use crate::support::point::{Extent, Point};
use crate::view::{
    CursorTracking, CursorType, KeyAction, KeyCode, KeyInfo, MouseButton, MouseButtonKind,
    TextInfo, View,
};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD,
        INCR,
        MKGRAPHIC_CLIPBOARD,
        TARGETS,
        UTF8_STRING,
        WM_DELETE_WINDOW,
        WM_PROTOCOLS,
        _MOTIF_WM_HINTS,
        _NET_WM_NAME,
    }
}

/// How long to wait for another program to hand over the clipboard.
const CLIPBOARD_TIMEOUT: Duration = Duration::from_secs(1);

/// The keyboard layout: the symbols on each key.
#[derive(Default)]
struct Keyboard {
    first_keycode: u8,
    symbols_per_key: usize,
    symbols: Vec<u32>,
}

impl Keyboard {
    fn load(conn: &RustConnection) -> Option<Self> {
        let first_keycode = conn.setup().min_keycode;
        let count = conn.setup().max_keycode - first_keycode + 1;
        let cookie = conn.get_keyboard_mapping(first_keycode, count).ok()?;
        let reply = cookie.reply().ok()?;
        Some(Self {
            first_keycode,
            symbols_per_key: reply.keysyms_per_keycode.into(),
            symbols: reply.keysyms,
        })
    }

    /// Returns the symbols on a key: two for each group (plain, with shift),
    /// where the third pair has those of the first group with AltGr.
    fn symbols(&self, keycode: u8) -> &[u32] {
        let index = usize::from(keycode.saturating_sub(self.first_keycode));
        self.symbols
            .chunks_exact(self.symbols_per_key.max(1))
            .nth(index)
            .unwrap_or_default()
    }

    /// Returns the symbol that a key press enters with the given modifiers.
    fn symbol(&self, keycode: u8, state: u16) -> Keysym {
        let symbols = self.symbols(keycode);
        let symbol = |index: usize| {
            let raw = symbols.get(index).copied().unwrap_or_default();
            (raw != key::NoSymbol).then(|| Keysym::new(raw))
        };

        let shift = state & u16::from(KeyButMask::SHIFT) != 0;
        let lock = state & u16::from(KeyButMask::LOCK) != 0;
        let num_lock = state & u16::from(KeyButMask::MOD2) != 0;
        let alt_gr = state & u16::from(KeyButMask::MOD5) != 0;
        // XKB puts the active group here.
        let second_group = (state >> 13) & 3 == 1;

        let pair = match (alt_gr, second_group) {
            (true, _) if symbol(4).is_some() => 4,
            (_, true) if symbol(2).is_some() => 2,
            _ => 0,
        };
        let plain = symbol(pair).unwrap_or(Keysym::new(key::NoSymbol));
        let shifted = symbol(pair + 1);
        if shifted.is_some_and(|shifted| shifted.is_keypad_key()) {
            return shifted.filter(|_| num_lock != shift).unwrap_or(plain);
        }
        let letter = plain.key_char().filter(|c| c.is_alphabetic());
        if shift != (lock && letter.is_some()) {
            // A letter may be listed without its upper case.
            let upper = letter.map(|c| Keysym::from_char(c.to_uppercase().next().unwrap_or(c)));
            return shifted.or(upper).unwrap_or(plain);
        }
        plain
    }

    /// Returns the character that a key press enters, if any.
    fn character(&self, keycode: u8, state: u16) -> Option<char> {
        // These make it a shortcut instead.
        let shortcut = u16::from(KeyButMask::CONTROL | KeyButMask::MOD1 | KeyButMask::MOD4);
        if state & shortcut != 0 {
            return None;
        }
        let symbol = self.symbol(keycode, state);
        symbol.key_char().filter(|c| !c.is_control())
    }

    /// Returns what a key is called, for shortcuts.
    fn key(&self, keycode: u8) -> KeyCode {
        let symbols = self.symbols(keycode).iter();
        symbols
            .map(|&symbol| key_for_symbol(symbol))
            .find(|&key| key != KeyCode::Unknown)
            // Such as a letter key of a layout without Latin letters.
            .unwrap_or_else(|| translate_key(keycode))
    }
}

/// Translates a symbol on a key to our KeyCode enum.
fn key_for_symbol(symbol: u32) -> KeyCode {
    use KeyCode::*;

    const LETTERS: [KeyCode; 26] = [
        A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    ];
    const DIGITS: [KeyCode; 10] = [Key0, Key1, Key2, Key3, Key4, Key5, Key6, Key7, Key8, Key9];
    const FUNCTIONS: [KeyCode; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];

    match symbol {
        key::a..=key::z => LETTERS[(symbol - key::a) as usize],
        key::A..=key::Z => LETTERS[(symbol - key::A) as usize],
        key::_0..=key::_9 => DIGITS[(symbol - key::_0) as usize],
        key::F1..=key::F12 => FUNCTIONS[(symbol - key::F1) as usize],
        key::Up | key::KP_Up => Up,
        key::Down | key::KP_Down => Down,
        key::Left | key::KP_Left => Left,
        key::Right | key::KP_Right => Right,
        key::Home | key::KP_Home => Home,
        key::End | key::KP_End => End,
        key::Page_Up | key::KP_Page_Up => PageUp,
        key::Page_Down | key::KP_Page_Down => PageDown,
        key::BackSpace => Backspace,
        key::Delete | key::KP_Delete => Delete,
        key::Insert | key::KP_Insert => Insert,
        key::Return | key::KP_Enter => Enter,
        key::Tab | key::ISO_Left_Tab => Tab,
        key::Escape => Escape,
        key::space => Space,
        key::Shift_L => LeftShift,
        key::Shift_R => RightShift,
        key::Control_L => LeftControl,
        key::Control_R => RightControl,
        key::Alt_L => LeftAlt,
        key::Alt_R | key::ISO_Level3_Shift => RightAlt,
        key::Super_L => LeftSuper,
        key::Super_R => RightSuper,
        key::Caps_Lock => CapsLock,
        key::Num_Lock => NumLock,
        key::Scroll_Lock => ScrollLock,
        key::Print => PrintScreen,
        key::Pause => Pause,
        key::Menu => Menu,
        _ => Unknown,
    }
}

/// Returns the scale factor of the desktop.
fn desktop_scale(conn: &RustConnection) -> f32 {
    let dpi = x11rb::resource_manager::new_from_default(conn)
        .ok()
        .and_then(|resources| resources.get_value::<f32>("Xft.dpi", "").ok().flatten());
    let gdk_scale = || std::env::var("GDK_SCALE").ok()?.parse::<f32>().ok();
    let scale = dpi.map(|dpi| dpi / 96.0).or_else(gdk_scale);
    scale
        .filter(|scale| scale.is_finite())
        .map_or(1.0, |scale| scale.clamp(0.5, 8.0))
}

/// Translates an X11 keycode to our KeyCode enum by the position of the key, as
/// labelled on a US keyboard.
fn translate_key(keycode: u8) -> KeyCode {
    match keycode {
        9 => KeyCode::Escape,
        10..=19 => {
            // 1-0 keys
            let idx = keycode - 10;
            match idx {
                0 => KeyCode::Key1,
                1 => KeyCode::Key2,
                2 => KeyCode::Key3,
                3 => KeyCode::Key4,
                4 => KeyCode::Key5,
                5 => KeyCode::Key6,
                6 => KeyCode::Key7,
                7 => KeyCode::Key8,
                8 => KeyCode::Key9,
                9 => KeyCode::Key0,
                _ => KeyCode::Unknown,
            }
        }
        22 => KeyCode::Backspace,
        23 => KeyCode::Tab,
        24 => KeyCode::Q,
        25 => KeyCode::W,
        26 => KeyCode::E,
        27 => KeyCode::R,
        28 => KeyCode::T,
        29 => KeyCode::Y,
        30 => KeyCode::U,
        31 => KeyCode::I,
        32 => KeyCode::O,
        33 => KeyCode::P,
        36 => KeyCode::Enter,
        37 => KeyCode::LeftControl,
        38 => KeyCode::A,
        39 => KeyCode::S,
        40 => KeyCode::D,
        41 => KeyCode::F,
        42 => KeyCode::G,
        43 => KeyCode::H,
        44 => KeyCode::J,
        45 => KeyCode::K,
        46 => KeyCode::L,
        50 => KeyCode::LeftShift,
        52 => KeyCode::Z,
        53 => KeyCode::X,
        54 => KeyCode::C,
        55 => KeyCode::V,
        56 => KeyCode::B,
        57 => KeyCode::N,
        58 => KeyCode::M,
        62 => KeyCode::RightShift,
        64 => KeyCode::LeftAlt,
        65 => KeyCode::Space,
        66 => KeyCode::CapsLock,
        67..=76 => {
            // F1-F10
            let idx = keycode - 67;
            match idx {
                0 => KeyCode::F1,
                1 => KeyCode::F2,
                2 => KeyCode::F3,
                3 => KeyCode::F4,
                4 => KeyCode::F5,
                5 => KeyCode::F6,
                6 => KeyCode::F7,
                7 => KeyCode::F8,
                8 => KeyCode::F9,
                9 => KeyCode::F10,
                _ => KeyCode::Unknown,
            }
        }
        95 => KeyCode::F11,
        96 => KeyCode::F12,
        105 => KeyCode::RightControl,
        108 => KeyCode::RightAlt,
        110 => KeyCode::Home,
        111 => KeyCode::Up,
        112 => KeyCode::PageUp,
        113 => KeyCode::Left,
        114 => KeyCode::Right,
        115 => KeyCode::End,
        116 => KeyCode::Down,
        117 => KeyCode::PageDown,
        118 => KeyCode::Insert,
        119 => KeyCode::Delete,
        133 => KeyCode::LeftSuper,
        134 => KeyCode::RightSuper,
        _ => KeyCode::Unknown,
    }
}

/// Translates X11 modifier state to our modifier bitmask.
fn translate_modifiers(state: u16) -> i32 {
    use crate::view::modifiers;

    let mut mods = 0i32;

    if state & 0x01 != 0 {
        // Shift
        mods |= modifiers::SHIFT;
    }
    if state & 0x04 != 0 {
        // Control
        mods |= modifiers::CONTROL;
    }
    if state & 0x08 != 0 {
        // Mod1 (Alt)
        mods |= modifiers::ALT;
    }
    if state & 0x40 != 0 {
        // Mod4 (Super)
        mods |= modifiers::SUPER;
    }
    if state & 0x02 != 0 {
        // Lock (Caps Lock)
        mods |= modifiers::CAPS_LOCK;
    }
    if state & 0x10 != 0 {
        // Mod2 (Num Lock)
        mods |= modifiers::NUM_LOCK;
    }

    mods
}

/// Per-window state. Unlike the Windows backend (which stashes this on the
/// `HWND` via `GWLP_USERDATA`), X11 has no per-window user-data slot, and
/// the event loop is centralized on `LinuxApp` rather than a per-window
/// callback - so `LinuxApp` keeps a registry of these keyed by X window ID,
/// and each `LinuxWindow` also holds its own `Rc` clone directly.
struct WindowState {
    canvas: RefCell<Option<Canvas>>,
    content: RefCell<Option<ElementPtr>>,
    /// Size in points.
    size: Cell<Extent>,
    /// Pixels per point.
    scale: f32,
    placement: Cell<Placement>,
    on_focus: RefCell<Option<Rc<dyn Fn()>>>,
    clicks: ClickCounter,
    /// Whether the mouse cursor is over the window.
    hovering: Cell<bool>,
    gc: Gcontext,
    depth: u8,
    bits_per_pixel: u8,
    msb_first: bool,
}

/// What the window manager is told about the size and position of a window, in
/// points.
#[derive(Clone, Copy)]
struct Placement {
    resizable: bool,
    min_size: Option<Extent>,
    max_size: Option<Extent>,
    position: Option<Point>,
}

/// Converts a length in points to pixels.
fn to_pixels(length: f32, scale: f32) -> i32 {
    (length * scale).round() as i32
}

/// Tells the window manager about the size and position of a window.
fn send_size_hints(conn: &RustConnection, xid: Window, state: &WindowState) {
    let placement = state.placement.get();
    let pixels = |size: Extent| {
        let [x, y] = [size.x, size.y].map(|length| to_pixels(length, state.scale).max(1));
        (x, y)
    };
    let fixed = (!placement.resizable).then(|| state.size.get());
    let hints = WmSizeHints {
        position: placement.position.map(|p| {
            let [x, y] = [p.x, p.y].map(|length| to_pixels(length, state.scale));
            (WmSizeHintsSpecification::ProgramSpecified, x, y)
        }),
        min_size: fixed.or(placement.min_size).map(pixels),
        max_size: fixed.or(placement.max_size).map(pixels),
        ..Default::default()
    };
    let _ = hints.set_normal_hints(conn, xid);
}

/// Renders `state`'s content and blits it to `xid`.
fn paint(conn: &RustConnection, xid: Window, state: &WindowState) {
    let Ok(cookie) = conn.get_geometry(xid) else {
        return;
    };
    let Ok(geom) = cookie.reply() else {
        return;
    };
    let width = (geom.width as u32).max(1);
    let height = (geom.height as u32).max(1);

    let scale = state.scale;
    let logical_size = Extent::new(width as f32 / scale, height as f32 / scale);
    state.size.set(logical_size);

    {
        let mut canvas_opt = state.canvas.borrow_mut();
        let needs_new = match &*canvas_opt {
            Some(c) => c.width() != width || c.height() != height,
            None => true,
        };
        if needs_new {
            *canvas_opt = Canvas::new(width, height);
        }
    }

    let mut canvas_opt = state.canvas.borrow_mut();
    let Some(ref mut canvas) = *canvas_opt else {
        return;
    };

    super::render_content(canvas, state.content.borrow().as_ref(), logical_size, scale);

    blit_to_window(conn, xid, state, canvas, width, height);
}

/// Converts `canvas`'s premultiplied RGBA into the depth/byte-order the X
/// server expects and sends it via `PutImage`, in row-chunks sized to stay
/// under the server's `maximum_request_length` (a single request can only
/// carry so many bytes; a tall/large window's image may need several).
///
/// Assumes the common case of a standard TrueColor visual (red/green/blue
/// occupying the top three bytes in server byte order) rather than parsing
/// the root visual's actual channel masks - true on effectively every
/// modern Linux desktop, but not guaranteed by the X protocol itself.
fn blit_to_window(
    conn: &RustConnection,
    xid: Window,
    state: &WindowState,
    canvas: &Canvas,
    width: u32,
    height: u32,
) {
    let bytes_per_pixel = ((state.bits_per_pixel as usize) / 8).max(1);
    let src = canvas.pixmap().data();

    let mut packed = vec![0u8; width as usize * height as usize * bytes_per_pixel];
    for (i, px) in src.as_chunks::<4>().0.iter().enumerate() {
        let (r, g, b) = (px[0], px[1], px[2]);
        let out = &mut packed[i * bytes_per_pixel..(i + 1) * bytes_per_pixel];
        if state.msb_first {
            if bytes_per_pixel >= 4 {
                out[bytes_per_pixel - 3] = r;
                out[bytes_per_pixel - 2] = g;
                out[bytes_per_pixel - 1] = b;
            } else if bytes_per_pixel == 3 {
                out[0] = r;
                out[1] = g;
                out[2] = b;
            }
        } else if bytes_per_pixel >= 3 {
            out[0] = b;
            out[1] = g;
            out[2] = r;
        }
    }

    let row_bytes = width as usize * bytes_per_pixel;
    if row_bytes == 0 {
        return;
    }
    // Conservative allowance for the PutImage request header itself so
    // chunking stays comfortably under the limit rather than exactly at it.
    let max_request_bytes = (conn.setup().maximum_request_length as usize) * 4;
    let max_rows_per_request = (max_request_bytes.saturating_sub(64) / row_bytes).max(1);

    let mut y = 0u32;
    while y < height {
        let rows = (max_rows_per_request as u32).min(height - y);
        let start = y as usize * row_bytes;
        let end = start + rows as usize * row_bytes;
        let _ = conn.put_image(
            ImageFormat::Z_PIXMAP,
            xid,
            state.gc,
            width as u16,
            rows as u16,
            0,
            y as i16,
            0,
            state.depth,
            &packed[start..end],
        );
        y += rows;
    }
    let _ = conn.flush();
}

/// One registered [`LinuxApp::schedule_timer`]/`schedule_once` callback.
struct TimerEntry {
    next_fire: Instant,
    /// `Some(interval)` if repeating, `None` for a one-shot timer.
    interval: Option<Duration>,
    callback: Box<dyn FnMut()>,
    cancelled: Rc<Cell<bool>>,
}

/// A handle to a [`LinuxApp::schedule_timer`] callback. Dropping this (or
/// calling [`Self::cancel`]) stops future firings - mirrors `Timer` on
/// macOS/Windows, just without needing any OS-level timer object, since the
/// run loop below checks `cancelled` itself every iteration.
pub struct LinuxTimer {
    cancelled: Rc<Cell<bool>>,
}

impl LinuxTimer {
    pub fn cancel(&self) {
        self.cancelled.set(true);
    }
}

impl Drop for LinuxTimer {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// The connection/registry state shared between `LinuxApp` and every
/// `LinuxWindow`. Held behind `Rc` and stashed in `CURRENT_APP` so that
/// `LinuxWindow::new(title, size)` can reach it without needing an `&App`
/// parameter - keeping the cross-platform `Window::new` signature the same
/// on Linux as on macOS/Windows (neither of which ties window creation to a
/// specific app instance either; macOS just needs a `MainThreadMarker`,
/// Windows needs nothing app-specific at all).
struct LinuxAppInner {
    conn: Arc<RustConnection>,
    screen_num: usize,
    windows: RefCell<HashMap<Window, Rc<WindowState>>>,
    timers: RefCell<Vec<TimerEntry>>,
    quit_on_last_window_closed: Cell<bool>,
    atoms: Atoms,
    keyboard: RefCell<Keyboard>,
    scale: f32,
    /// A window that is never shown, which owns the clipboard.
    clipboard_window: Window,
    /// The text that this app has put on the clipboard, while it is there.
    clipboard: RefCell<Option<String>>,
    /// Events that arrived while waiting for the clipboard.
    pending: RefCell<VecDeque<Event>>,
}

impl LinuxAppInner {
    fn connect() -> Option<Self> {
        let (conn, screen_num) = RustConnection::connect(None).ok()?;
        let atoms = Atoms::new(&conn).ok()?.reply().ok()?;
        let clipboard_window = conn.generate_id().ok()?;
        conn.create_window(
            0,
            clipboard_window,
            conn.setup().roots[screen_num].root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::default().event_mask(EventMask::PROPERTY_CHANGE),
        )
        .ok()?;
        Some(Self {
            screen_num,
            windows: RefCell::new(HashMap::new()),
            timers: RefCell::new(Vec::new()),
            quit_on_last_window_closed: Cell::new(true),
            atoms,
            keyboard: RefCell::new(Keyboard::load(&conn)?),
            scale: desktop_scale(&conn),
            clipboard_window,
            clipboard: RefCell::new(None),
            pending: RefCell::new(VecDeque::new()),
            conn: Arc::new(conn),
        })
    }

    fn window(&self, xid: Window) -> Option<Rc<WindowState>> {
        self.windows.borrow().get(&xid).cloned()
    }

    fn schedule(
        &self,
        interval: Duration,
        repeats: bool,
        callback: impl FnMut() + 'static,
    ) -> Rc<Cell<bool>> {
        let cancelled = Rc::new(Cell::new(false));
        self.timers.borrow_mut().push(TimerEntry {
            next_fire: Instant::now() + interval,
            interval: repeats.then_some(interval),
            callback: Box::new(callback),
            cancelled: cancelled.clone(),
        });
        cancelled
    }

    /// Passes an event to the content of a window. Repaints the window if `f`
    /// returns true.
    fn dispatch(
        &self,
        xid: Window,
        state: &Rc<WindowState>,
        f: impl FnOnce(&ElementPtr, &Context) -> bool,
    ) {
        let Some((redraw, later)) = super::dispatch(&state.content, state.size.get(), f) else {
            return;
        };
        if redraw {
            paint(&self.conn, xid, state);
        }
        if let Some(delay) = later {
            let (conn, window) = (self.conn.clone(), Rc::downgrade(state));
            self.schedule(delay, false, move || {
                if let Some(state) = window.upgrade() {
                    paint(&conn, xid, &state);
                }
            });
        }
    }

    /// Blocks until there is something to read from the server or `timeout`
    /// has passed. Returns whether there is.
    fn wait_readable(&self, timeout: Option<Duration>) -> bool {
        let fd = self.conn.stream().as_raw_fd();
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let timeout_ms = match timeout {
            // Rounded up, to not wake up just before a timer is due.
            Some(d) => i32::try_from(d.as_micros().div_ceil(1000)).unwrap_or(i32::MAX),
            None => -1,
        };
        let ret = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
        ret > 0 && (pfd.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR)) != 0
    }

    /// Waits for an event that `f` returns something for. The others are
    /// handled later.
    fn wait_for<T>(&self, deadline: Instant, mut f: impl FnMut(&Event) -> Option<T>) -> Option<T> {
        self.conn.flush().ok()?;
        loop {
            while let Some(event) = self.conn.poll_for_event().ok()? {
                if let Some(result) = f(&event) {
                    return Some(result);
                }
                self.pending.borrow_mut().push_back(event);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            self.wait_readable(Some(left));
        }
    }

    /// Reads and deletes the property that the clipboard is handed over in.
    fn take_clipboard_property(&self) -> Option<GetPropertyReply> {
        let (conn, window) = (&self.conn, self.clipboard_window);
        let property = self.atoms.MKGRAPHIC_CLIPBOARD;
        let cookie = conn.get_property(true, window, property, AtomEnum::ANY, 0, u32::MAX / 4);
        cookie.ok()?.reply().ok()
    }

    fn read_clipboard(&self) -> Option<String> {
        if let Some(text) = self.clipboard.borrow().clone() {
            return Some(text);
        }

        let (atoms, window) = (&self.atoms, self.clipboard_window);
        let deadline = Instant::now() + CLIPBOARD_TIMEOUT;
        self.take_clipboard_property()?;
        self.conn
            .convert_selection(
                window,
                atoms.CLIPBOARD,
                atoms.UTF8_STRING,
                atoms.MKGRAPHIC_CLIPBOARD,
                CURRENT_TIME,
            )
            .ok()?;
        let property = self.wait_for(deadline, |event| match event {
            Event::SelectionNotify(e) if e.requestor == window => Some(e.property),
            _ => None,
        })?;
        if property == x11rb::NONE {
            return None;
        }

        // Each part is announced once the previous one has been deleted. The
        // announcement of the first property comes before the reply.
        let first = self.take_clipboard_property()?;
        if first.type_ != atoms.INCR {
            return Some(String::from_utf8_lossy(&first.value).into_owned());
        }
        let mut bytes = Vec::new();
        loop {
            let deadline = Instant::now() + CLIPBOARD_TIMEOUT;
            self.wait_for(deadline, |event| match event {
                Event::PropertyNotify(e)
                    if e.window == window
                        && e.atom == atoms.MKGRAPHIC_CLIPBOARD
                        && e.state == Property::NEW_VALUE =>
                {
                    Some(())
                }
                _ => None,
            })?;
            let part = self.take_clipboard_property()?;
            if part.type_ == x11rb::NONE {
                continue;
            }
            if part.value.is_empty() {
                return Some(String::from_utf8_lossy(&bytes).into_owned());
            }
            bytes.extend(part.value);
        }
    }

    fn write_clipboard(&self, text: &str) {
        let owner = self.clipboard_window;
        let selection = self.atoms.CLIPBOARD;
        let _ = self
            .conn
            .set_selection_owner(owner, selection, CURRENT_TIME);
        let _ = self.conn.flush();
        *self.clipboard.borrow_mut() = Some(text.to_owned());
    }

    /// Hands over the clipboard to another program.
    fn answer_selection_request(&self, e: &SelectionRequestEvent) {
        let (conn, atoms) = (&self.conn, &self.atoms);
        // Very old programs leave out the property.
        let property = if e.property == x11rb::NONE {
            e.target
        } else {
            e.property
        };
        let clipboard = self.clipboard.borrow();
        let text = clipboard
            .as_ref()
            .filter(|_| e.selection == atoms.CLIPBOARD);
        let sent = text.is_some_and(|text| {
            if e.target == atoms.TARGETS {
                let targets = [atoms.TARGETS, atoms.UTF8_STRING];
                return conn
                    .change_property32(
                        PropMode::REPLACE,
                        e.requestor,
                        property,
                        AtomEnum::ATOM,
                        &targets,
                    )
                    .is_ok();
            }
            if e.target != atoms.UTF8_STRING {
                return false;
            }
            // In pieces, as the size of a request is limited.
            let size = conn.maximum_request_bytes().saturating_sub(64).max(1024);
            let _ = conn.change_property8(
                PropMode::REPLACE,
                e.requestor,
                property,
                atoms.UTF8_STRING,
                &[],
            );
            text.as_bytes().chunks(size).all(|part| {
                conn.change_property8(
                    PropMode::APPEND,
                    e.requestor,
                    property,
                    atoms.UTF8_STRING,
                    part,
                )
                .is_ok()
            })
        });
        let answer = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: e.time,
            requestor: e.requestor,
            selection: e.selection,
            target: e.target,
            property: if sent { property } else { x11rb::NONE },
        };
        let _ = conn.send_event(false, e.requestor, EventMask::NO_EVENT, answer);
        let _ = conn.flush();
    }
}

fn current_app() -> Option<Rc<LinuxAppInner>> {
    CURRENT_APP.with(|cell| cell.borrow().clone())
}

/// Reads the clipboard's text, see [`super::get_clipboard`].
pub fn get_clipboard() -> String {
    current_app()
        .and_then(|app| app.read_clipboard())
        .unwrap_or_default()
}

/// Replaces the contents of the clipboard, see [`super::set_clipboard`].
pub fn set_clipboard(text: &str) {
    if let Some(app) = current_app() {
        app.write_clipboard(text);
    }
}

/// Sets the cursor type, in all windows.
pub fn set_cursor(cursor: CursorType) {
    let Some(app) = current_app() else {
        return;
    };
    // Glyphs of the standard cursor font.
    let glyph: u16 = match cursor {
        CursorType::Arrow => 68,
        CursorType::IBeam => 152,
        CursorType::CrossHair => 34,
        CursorType::Hand => 60,
        CursorType::HResize => 108,
        CursorType::VResize => 116,
    };
    let conn = &app.conn;
    let (Ok(font), Ok(id)) = (conn.generate_id(), conn.generate_id()) else {
        return;
    };
    let _ = conn.open_font(font, b"cursor");
    let max = u16::MAX;
    let _ = conn.create_glyph_cursor(id, font, font, glyph, glyph + 1, 0, 0, 0, max, max, max);
    let aux = ChangeWindowAttributesAux::default().cursor(id);
    for &window in app.windows.borrow().keys() {
        let _ = conn.change_window_attributes(window, &aux);
    }
    // The windows keep using it.
    let _ = conn.free_cursor(id);
    let _ = conn.close_font(font);
    let _ = conn.flush();
}

thread_local! {
    static CURRENT_APP: RefCell<Option<Rc<LinuxAppInner>>> = const { RefCell::new(None) };
}

/// Linux/X11 application wrapper.
pub struct LinuxApp {
    inner: Rc<LinuxAppInner>,
    running: bool,
}

impl LinuxApp {
    /// Creates a new Linux application.
    pub fn new() -> Option<Self> {
        let inner = Rc::new(LinuxAppInner::connect()?);
        CURRENT_APP.with(|cell| *cell.borrow_mut() = Some(inner.clone()));
        Some(Self {
            inner,
            running: false,
        })
    }

    /// Returns the connection.
    pub fn connection(&self) -> &Arc<RustConnection> {
        &self.inner.conn
    }

    /// Returns the screen number.
    pub fn screen_num(&self) -> usize {
        self.inner.screen_num
    }

    /// Schedules `callback` to run on this thread's event loop: every
    /// `interval_secs` seconds if `repeats`, or once otherwise. Since the
    /// event loop is our own code (unlike a native message pump), timers
    /// are just entries checked each iteration against a `poll()` timeout,
    /// with no OS-level timer object involved at all.
    pub fn schedule_timer(
        &self,
        interval_secs: f64,
        repeats: bool,
        callback: impl FnMut() + 'static,
    ) -> LinuxTimer {
        let interval = Duration::from_secs_f64(interval_secs.max(0.0));
        LinuxTimer {
            cancelled: self.inner.schedule(interval, repeats, callback),
        }
    }

    /// Runs the application event loop.
    pub fn run(&mut self) {
        self.running = true;

        while self.running {
            // Requests that a callback made are sent at the latest now.
            if self.inner.conn.flush().is_err() {
                self.running = false;
                break;
            }
            // Events may already have been read while waiting for a reply.
            match self.next_event() {
                Ok(Some(event)) => {
                    self.handle_event(event);
                    while self.running {
                        match self.next_event() {
                            Ok(Some(event)) => self.handle_event(event),
                            Ok(None) => break,
                            Err(_) => self.running = false,
                        }
                    }
                }
                Ok(None) => {
                    self.inner.wait_readable(self.next_timer_timeout());
                }
                Err(_) => self.running = false,
            }
            self.fire_due_timers();
        }
    }

    fn next_event(&self) -> Result<Option<Event>, x11rb::errors::ConnectionError> {
        if let Some(event) = self.inner.pending.borrow_mut().pop_front() {
            return Ok(Some(event));
        }
        self.inner.conn.poll_for_event()
    }

    /// Stops the application.
    pub fn stop(&mut self) {
        self.running = false;
    }

    /// See [`super::CloseBehavior`] and [`super::App::set_close_behavior`].
    ///
    /// X11 has no equivalent of macOS's Dock-icon reopen gesture, so only
    /// the "don't quit when the last window closes" half of
    /// `CloseBehavior::KeepRunning` is honored here; the `rebuild` closure
    /// is intentionally never called.
    pub fn set_close_behavior(&self, behavior: CloseBehavior) {
        let quit_on_last_window_closed = match behavior {
            CloseBehavior::QuitApp => true,
            CloseBehavior::KeepRunning(_) => false,
        };
        self.inner
            .quit_on_last_window_closed
            .set(quit_on_last_window_closed);
    }

    /// Time until the earliest live timer should fire, or `None` if there
    /// are none - used as the `poll()` timeout so the loop wakes up in time
    /// to service timers even with no X activity at all.
    fn next_timer_timeout(&self) -> Option<Duration> {
        let now = Instant::now();
        self.inner
            .timers
            .borrow()
            .iter()
            .filter(|t| !t.cancelled.get())
            .map(|t| t.next_fire.saturating_duration_since(now))
            .min()
    }

    /// Fires every timer whose deadline has passed, rescheduling repeating
    /// ones. Extracts due entries out of `self.timers` before invoking their
    /// callbacks (rather than iterating while borrowed) so a callback that
    /// itself calls `schedule_timer`/`schedule_once` - a very likely thing
    /// for a repeating timer's own callback to do - doesn't hit a `RefCell`
    /// double-borrow panic.
    fn fire_due_timers(&self) {
        let now = Instant::now();
        let due = {
            let mut timers = self.inner.timers.borrow_mut();
            timers.retain(|t| !t.cancelled.get());
            let (due, remaining): (Vec<_>, Vec<_>) = std::mem::take(&mut *timers)
                .into_iter()
                .partition(|t| t.next_fire <= now);
            *timers = remaining;
            due
        };

        for mut entry in due {
            if entry.cancelled.get() {
                continue;
            }
            (entry.callback)();
            if !entry.cancelled.get() {
                if let Some(interval) = entry.interval {
                    entry.next_fire = Instant::now() + interval;
                    self.inner.timers.borrow_mut().push(entry);
                }
            }
        }
    }

    fn handle_event(&mut self, event: Event) {
        let app = self.inner.clone();
        match event {
            Event::Expose(e) if e.count == 0 => {
                if let Some(state) = app.window(e.window) {
                    paint(&app.conn, e.window, &state);
                }
            }
            Event::ConfigureNotify(e) => {
                // Repaint eagerly rather than waiting for a separate Expose,
                // since not every window manager reliably sends one after a
                // resize.
                if let Some(state) = app.window(e.window) {
                    paint(&app.conn, e.window, &state);
                }
            }
            Event::ButtonPress(e) => self.handle_button(e, true),
            Event::ButtonRelease(e) => self.handle_button(e, false),
            Event::MotionNotify(e) => {
                let Some(state) = app.window(e.event) else {
                    return;
                };
                let pos = event_position(&state, e.event_x, e.event_y);
                let held = |mask: KeyButMask| u16::from(e.state) & u16::from(mask) != 0;
                let button = if held(KeyButMask::BUTTON1) {
                    MouseButtonKind::Left
                } else if held(KeyButMask::BUTTON2) {
                    MouseButtonKind::Middle
                } else if held(KeyButMask::BUTTON3) {
                    MouseButtonKind::Right
                } else {
                    let status = if state.hovering.replace(true) {
                        CursorTracking::Hovering
                    } else {
                        CursorTracking::Entering
                    };
                    app.dispatch(e.event, &state, |content, ctx| {
                        content.handle_cursor(ctx, pos, status)
                    });
                    return;
                };
                let btn = MouseButton {
                    down: true,
                    click_count: 1,
                    button,
                    modifiers: translate_modifiers(u16::from(e.state)),
                    pos,
                };
                app.dispatch(e.event, &state, |content, ctx| {
                    content.handle_drag(ctx, btn);
                    true
                });
            }
            Event::LeaveNotify(e) => {
                let Some(state) = app.window(e.event) else {
                    return;
                };
                if state.hovering.replace(false) {
                    let pos = event_position(&state, e.event_x, e.event_y);
                    app.dispatch(e.event, &state, |content, ctx| {
                        content.handle_cursor(ctx, pos, CursorTracking::Leaving)
                    });
                }
            }
            Event::FocusIn(e) if e.detail != NotifyDetail::POINTER => {
                let callback = app
                    .window(e.event)
                    .and_then(|state| state.on_focus.borrow().clone());
                if let Some(callback) = callback {
                    callback();
                }
            }
            Event::KeyPress(e) => self.handle_key(e, true),
            Event::KeyRelease(e) => self.handle_key(e, false),
            Event::MappingNotify(e) if e.request != Mapping::POINTER => {
                if let Some(keyboard) = Keyboard::load(&app.conn) {
                    *app.keyboard.borrow_mut() = keyboard;
                }
            }
            Event::SelectionRequest(e) => app.answer_selection_request(&e),
            Event::SelectionClear(e) if e.selection == app.atoms.CLIPBOARD => {
                *app.clipboard.borrow_mut() = None;
            }
            // The close button of the window.
            Event::ClientMessage(e)
                if e.type_ == app.atoms.WM_PROTOCOLS
                    && e.data.as_data32()[0] == app.atoms.WM_DELETE_WINDOW =>
            {
                let _ = app.conn.destroy_window(e.window);
            }
            Event::DestroyNotify(e) => {
                app.windows.borrow_mut().remove(&e.window);
                if app.windows.borrow().is_empty() && app.quit_on_last_window_closed.get() {
                    self.running = false;
                }
            }
            _ => {}
        }
    }

    fn handle_button(&self, e: ButtonPressEvent, down: bool) {
        let app = &self.inner;
        let Some(state) = app.window(e.event) else {
            return;
        };
        let pos = event_position(&state, e.event_x, e.event_y);

        // X11 represents the scroll wheel as button presses (4/5 = vertical,
        // 6/7 = horizontal) rather than a distinct event.
        let button = match e.detail {
            4..=7 => {
                let dir = match e.detail {
                    4 => Point::new(0.0, 1.0),
                    5 => Point::new(0.0, -1.0),
                    6 => Point::new(1.0, 0.0),
                    _ => Point::new(-1.0, 0.0),
                };
                if down {
                    app.dispatch(e.event, &state, |content, ctx| {
                        content.handle_scroll(ctx, dir, pos)
                    });
                }
                return;
            }
            1 => MouseButtonKind::Left,
            2 => MouseButtonKind::Middle,
            3 => MouseButtonKind::Right,
            // Back, forward and the like.
            _ => return,
        };
        let btn = MouseButton {
            down,
            click_count: state.clicks.count(button, down, pos, Instant::now()),
            button,
            modifiers: translate_modifiers(u16::from(e.state)),
            pos,
        };
        app.dispatch(e.event, &state, |content, ctx| {
            if down {
                content.clear_focus();
            }
            content.handle_click(ctx, btn);
            true
        });
    }

    fn handle_key(&self, e: KeyPressEvent, down: bool) {
        let app = &self.inner;
        let Some(state) = app.window(e.event) else {
            return;
        };
        let raw_state = u16::from(e.state);
        let modifiers = translate_modifiers(raw_state);
        let (key, character) = {
            let keyboard = app.keyboard.borrow();
            let character = keyboard.character(e.detail, raw_state);
            (keyboard.key(e.detail), character.filter(|_| down))
        };
        let key_info = KeyInfo {
            key,
            action: if down {
                KeyAction::Press
            } else {
                KeyAction::Release
            },
            modifiers,
        };
        app.dispatch(e.event, &state, |content, ctx| {
            let handled = content.handle_key(ctx, key_info);
            let entered = character.is_some_and(|codepoint| {
                let info = TextInfo {
                    codepoint,
                    modifiers,
                };
                content.handle_text(ctx, info)
            });
            handled || entered
        });
    }
}

/// Converts the position of an event to points.
fn event_position(state: &WindowState, x: i16, y: i16) -> Point {
    Point::new(f32::from(x) / state.scale, f32::from(y) / state.scale)
}

/// Linux/X11 window wrapper.
pub struct LinuxWindow {
    conn: Arc<RustConnection>,
    window: Window,
    view: Option<View>,
    state: Rc<WindowState>,
    app: Rc<LinuxAppInner>,
}

/// Returns the value of `_MOTIF_WM_HINTS` for a style, which window managers
/// take the buttons and the border of a window from.
fn motif_hints(style: WindowStyle) -> [u32; 5] {
    const HAS_FUNCTIONS: u32 = 1;
    const HAS_DECORATIONS: u32 = 2;
    const RESIZE: u32 = 1 << 1;
    const MOVE: u32 = 1 << 2;
    const MINIMIZE: u32 = 1 << 3;
    const MAXIMIZE: u32 = 1 << 4;
    const CLOSE: u32 = 1 << 5;

    let mut functions = MOVE;
    for (allowed, function) in [
        (style.resizable, RESIZE | MAXIMIZE),
        (style.miniaturizable, MINIMIZE),
        (style.closable, CLOSE),
    ] {
        if allowed {
            functions |= function;
        }
    }
    let decorations = u32::from(!style.borderless);
    [
        HAS_FUNCTIONS | HAS_DECORATIONS,
        functions,
        decorations,
        0,
        0,
    ]
}

impl LinuxWindow {
    /// Creates a new Linux window. Requires an [`LinuxApp`] to already have
    /// been created on this thread (it registers the X11 connection used
    /// here via a thread-local when constructed) - matching every other
    /// `Window::new` caller's expectation of creating the `App` first.
    pub fn new(title: &str, size: Extent) -> Option<Self> {
        Self::new_with_style(title, size, WindowStyle::default())
    }

    /// Creates a new Linux window with the given style, see [`Self::new`].
    pub fn new_with_style(title: &str, size: Extent, style: WindowStyle) -> Option<Self> {
        let inner = current_app()?;
        let scale = inner.scale;
        let conn = inner.conn.clone();
        let screen = &conn.setup().roots[inner.screen_num];
        let depth = screen.root_depth;

        let bits_per_pixel = conn
            .setup()
            .pixmap_formats
            .iter()
            .find(|f| f.depth == depth)
            .map(|f| f.bits_per_pixel)
            .unwrap_or(32);
        let msb_first = conn.setup().image_byte_order == ImageOrder::MSB_FIRST;

        let window = conn.generate_id().ok()?;

        let values = CreateWindowAux::default()
            .background_pixel(screen.white_pixel)
            .event_mask(
                EventMask::EXPOSURE
                    | EventMask::STRUCTURE_NOTIFY
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::POINTER_MOTION
                    | EventMask::KEY_PRESS
                    | EventMask::KEY_RELEASE
                    | EventMask::ENTER_WINDOW
                    | EventMask::LEAVE_WINDOW
                    | EventMask::FOCUS_CHANGE,
            );

        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            window,
            screen.root,
            0,
            0,
            to_pixels(size.x, scale).clamp(1, u16::MAX.into()) as u16,
            to_pixels(size.y, scale).clamp(1, u16::MAX.into()) as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &values,
        )
        .ok()?;

        // Ask to be told about the close button, rather than being killed.
        let atoms = &inner.atoms;
        conn.change_property32(
            PropMode::REPLACE,
            window,
            atoms.WM_PROTOCOLS,
            AtomEnum::ATOM,
            &[atoms.WM_DELETE_WINDOW],
        )
        .ok()?;
        conn.change_property32(
            PropMode::REPLACE,
            window,
            atoms._MOTIF_WM_HINTS,
            atoms._MOTIF_WM_HINTS,
            &motif_hints(style),
        )
        .ok()?;

        let gc = conn.generate_id().ok()?;
        conn.create_gc(gc, window, &CreateGCAux::default()).ok()?;

        conn.flush().ok()?;

        let state = Rc::new(WindowState {
            canvas: RefCell::new(None),
            content: RefCell::new(None),
            size: Cell::new(size),
            scale,
            placement: Cell::new(Placement {
                resizable: style.resizable,
                min_size: None,
                max_size: None,
                position: None,
            }),
            on_focus: RefCell::new(None),
            clicks: ClickCounter::default(),
            hovering: Cell::new(false),
            gc,
            depth,
            bits_per_pixel,
            msb_first,
        });
        inner.windows.borrow_mut().insert(window, state.clone());
        send_size_hints(&conn, window, &state);

        let this = Self {
            conn,
            window,
            view: Some(View::new(size)),
            state,
            app: inner,
        };
        this.set_title(title);
        Some(this)
    }

    /// Returns whether the window is shown.
    pub fn is_visible(&self) -> bool {
        self.conn
            .get_window_attributes(self.window)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|attributes| attributes.map_state != MapState::UNMAPPED)
    }

    /// Shows the window.
    pub fn show(&self) {
        let _ = self.conn.map_window(self.window);
        let _ = self.conn.flush();
    }

    /// Hides the window.
    pub fn hide(&self) {
        let _ = self.conn.unmap_window(self.window);
        let _ = self.conn.flush();
    }

    /// Closes the window.
    pub fn close(&self) {
        let _ = self.conn.destroy_window(self.window);
        let _ = self.conn.flush();
    }

    /// Sets the window title.
    pub fn set_title(&self, title: &str) {
        let _ = self.conn.change_property8(
            PropMode::REPLACE,
            self.window,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            title.as_bytes(),
        );
        let _ = self.conn.change_property8(
            PropMode::REPLACE,
            self.window,
            self.app.atoms._NET_WM_NAME,
            self.app.atoms.UTF8_STRING,
            title.as_bytes(),
        );
        let _ = self.conn.flush();
    }

    /// Sets the window size.
    pub fn set_size(&self, size: Extent) {
        self.state.size.set(size);
        // Otherwise the old size would still be the only one allowed.
        send_size_hints(&self.conn, self.window, &self.state);
        let scale = self.state.scale;
        let aux = ConfigureWindowAux::default()
            .width(to_pixels(size.x, scale).max(1) as u32)
            .height(to_pixels(size.y, scale).max(1) as u32);
        let _ = self.conn.configure_window(self.window, &aux);
        let _ = self.conn.flush();
    }

    /// Sets the smallest and the largest size, in points, that the window can
    /// be resized to.
    pub fn set_size_limits(&self, min: Option<Extent>, max: Option<Extent>) {
        let mut placement = self.state.placement.get();
        placement.min_size = min.or(placement.min_size);
        placement.max_size = max.or(placement.max_size);
        self.state.placement.set(placement);
        send_size_hints(&self.conn, self.window, &self.state);
        let _ = self.conn.flush();
    }

    /// Moves the top left corner of the window to `position`, in points, or
    /// centers the window.
    pub fn set_position(&self, position: WindowPosition) {
        let center = WindowPosition::center();
        let scale = self.state.scale;
        let position = if (position.x, position.y) == (center.x, center.y) {
            let screen = &self.conn.setup().roots[self.app.screen_num];
            let size = self.state.size.get();
            Point::new(
                ((f32::from(screen.width_in_pixels) / scale - size.x) / 2.0).max(0.0),
                ((f32::from(screen.height_in_pixels) / scale - size.y) / 2.0).max(0.0),
            )
        } else {
            Point::new(position.x as f32, position.y as f32)
        };
        let mut placement = self.state.placement.get();
        placement.position = Some(position);
        self.state.placement.set(placement);
        send_size_hints(&self.conn, self.window, &self.state);
        let aux = ConfigureWindowAux::default()
            .x(to_pixels(position.x, scale))
            .y(to_pixels(position.y, scale));
        let _ = self.conn.configure_window(self.window, &aux);
        let _ = self.conn.flush();
    }

    /// Calls `callback` whenever this window gets the keyboard input.
    pub fn on_focus(&self, callback: impl Fn() + 'static) {
        *self.state.on_focus.borrow_mut() = Some(Rc::new(callback));
    }

    /// Sets the window content.
    pub fn set_content(&self, content: ElementPtr) {
        *self.state.content.borrow_mut() = Some(content);
        paint(&self.conn, self.window, &self.state);
    }

    /// Triggers a redraw.
    pub fn refresh(&self) {
        paint(&self.conn, self.window, &self.state);
    }

    /// Returns the raw X window ID (as a pointer-sized value, matching the
    /// convention used for `WindowHandle` elsewhere), for embedding
    /// externally-managed native content into this window instead of using
    /// mkgraphic's own element tree for it.
    pub fn native_window_handle(&self) -> *mut std::ffi::c_void {
        self.window as usize as *mut std::ffi::c_void
    }

    /// Returns the window ID.
    pub fn window_id(&self) -> Window {
        self.window
    }

    /// Returns a reference to the view.
    pub fn view(&self) -> Option<&View> {
        self.view.as_ref()
    }

    /// Returns a mutable reference to the view.
    pub fn view_mut(&mut self) -> Option<&mut View> {
        self.view.as_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::button::ToggleButton;
    use crate::element::share;
    use crate::element::text_box::TextBox;

    /// A German key for `q`, one for `2` and one for `ä`, and a Russian one
    /// for `ф` with `a` in the first group.
    fn keyboard() -> Keyboard {
        let none = key::NoSymbol;
        Keyboard {
            first_keycode: 8,
            symbols_per_key: 6,
            symbols: [
                [key::q, key::Q, none, none, key::at, none],
                [key::_2, key::quotedbl, none, none, key::twosuperior, none],
                [key::adiaeresis, key::Adiaeresis, none, none, none, none],
                [
                    key::a,
                    key::A,
                    key::Cyrillic_ef,
                    key::Cyrillic_EF,
                    none,
                    none,
                ],
                [key::KP_Home, key::KP_7, none, none, none, none],
            ]
            .concat(),
        }
    }

    #[test]
    fn text_follows_the_keyboard_layout() {
        let keyboard = keyboard();
        let (shift, lock, control, num, alt_gr) = (0x01, 0x02, 0x04, 0x10, 0x80);
        let second_group = 1 << 13;

        assert_eq!(keyboard.character(8, 0), Some('q'));
        assert_eq!(keyboard.character(8, shift), Some('Q'));
        assert_eq!(keyboard.character(8, alt_gr), Some('@'));
        assert_eq!(keyboard.character(8, control), None);
        assert_eq!(keyboard.character(9, shift), Some('"'));
        assert_eq!(keyboard.character(9, lock), Some('2'));
        assert_eq!(keyboard.character(10, lock), Some('Ä'));
        assert_eq!(keyboard.character(10, lock | shift), Some('ä'));
        assert_eq!(keyboard.character(11, second_group), Some('ф'));
        assert_eq!(keyboard.character(11, second_group | shift), Some('Ф'));
        assert_eq!(keyboard.character(12, num), Some('7'));
        assert_eq!(keyboard.character(12, 0), None);
    }

    #[test]
    fn keys_are_named_after_their_latin_symbol() {
        let keyboard = keyboard();
        assert_eq!(keyboard.key(8), KeyCode::Q);
        assert_eq!(keyboard.key(9), KeyCode::Key2);
        assert_eq!(keyboard.key(11), KeyCode::A);
        assert_eq!(keyboard.key(12), KeyCode::Home);
        // Not in the layout, so by position.
        assert_eq!(keyboard.key(36), KeyCode::Enter);
    }

    /// Runs the app until nothing has happened for a moment.
    fn settle(app: &mut LinuxApp) {
        loop {
            let mut idle = true;
            while let Ok(Some(event)) = app.next_event() {
                app.handle_event(event);
                idle = false;
            }
            // As in `run`, requests that a handler made are sent now.
            app.inner.conn.flush().unwrap();
            if !app.inner.wait_readable(Some(Duration::from_millis(100))) && idle {
                break;
            }
        }
    }

    // Needs an X server, such as `xvfb-run cargo test`.
    #[test]
    fn a_window_takes_its_style_and_events() {
        let Some(mut app) = LinuxApp::new() else {
            eprintln!("skipping: no X server");
            return;
        };
        let style = WindowStyle {
            resizable: false,
            ..Default::default()
        };
        let size = Extent::new(200.0, 100.0);
        let window = LinuxWindow::new_with_style("Tést", size, style).unwrap();
        window.set_position(WindowPosition::new(30, 40));
        window.show();
        settle(&mut app);

        let (conn, xid) = (app.inner.conn.clone(), window.window_id());
        let scale = window.state.scale;
        let geometry = conn.get_geometry(xid).unwrap().reply().unwrap();
        assert_eq!(i32::from(geometry.width), to_pixels(200.0, scale));
        assert_eq!(i32::from(geometry.x), to_pixels(30.0, scale));
        let hints = WmSizeHints::get_normal_hints(&*conn, xid).unwrap();
        let hints = hints.reply().unwrap().unwrap();
        assert_eq!(hints.min_size, hints.max_size);
        assert!(hints.min_size.is_some());

        // A click on the content.
        let button = Arc::new(ToggleButton::new("On"));
        window.set_content(button.clone());
        let screen = conn.setup().roots[app.inner.screen_num].root;
        for (kind, mask) in [
            (BUTTON_PRESS_EVENT, EventMask::BUTTON_PRESS),
            (BUTTON_RELEASE_EVENT, EventMask::BUTTON_RELEASE),
        ] {
            let event = ButtonPressEvent {
                response_type: kind,
                detail: 1,
                sequence: 0,
                time: CURRENT_TIME,
                root: screen,
                event: xid,
                child: x11rb::NONE,
                root_x: 0,
                root_y: 0,
                event_x: 5,
                event_y: 5,
                state: KeyButMask::default(),
                same_screen: true,
            };
            conn.send_event(false, xid, mask, event).unwrap();
        }
        conn.flush().unwrap();
        settle(&mut app);
        assert!(button.value());

        // The close button.
        window.set_content(share(TextBox::new()));
        let atoms = &app.inner.atoms;
        let data = [atoms.WM_DELETE_WINDOW, 0, 0, 0, 0];
        let message = ClientMessageEvent::new(32, xid, atoms.WM_PROTOCOLS, data);
        conn.send_event(false, xid, EventMask::NO_EVENT, message)
            .unwrap();
        conn.flush().unwrap();
        app.running = true;
        settle(&mut app);
        assert!(!app.running, "the last window was closed");
    }

    // Two connections, as if from two programs.
    #[test]
    fn the_clipboard_reaches_other_programs() {
        let Some(app) = LinuxApp::new() else {
            eprintln!("skipping: no X server");
            return;
        };
        // Larger than a single request can be.
        let text = "Grüße, 안녕 ".repeat(100_000);
        set_clipboard(&text);
        assert_eq!(get_clipboard(), text);

        let expected = text.clone();
        let reader = std::thread::spawn(move || {
            let _app = LinuxApp::new().unwrap();
            get_clipboard() == expected
        });
        while !reader.is_finished() {
            app.inner.wait_readable(Some(Duration::from_millis(5)));
            while let Ok(Some(event)) = app.next_event() {
                if let Event::SelectionRequest(e) = event {
                    app.inner.answer_selection_request(&e);
                }
            }
        }
        assert!(reader.join().unwrap());
    }
}
