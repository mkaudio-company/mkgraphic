//! View module for window and view management.
//!
//! This module provides the View abstraction which represents a drawable surface
//! and handles user input events.

use crate::element::context::{BasicContext, Context};
use crate::element::{ElementPtr, ViewLimits};
use crate::support::canvas::Canvas;
use crate::support::point::{Extent, Point};
use crate::support::rect::Rect;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

/// Mouse button kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButtonKind {
    Left,
    Middle,
    Right,
}

/// Mouse button state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButtonState {
    Pressed,
    Released,
}

/// Mouse button event information.
#[derive(Debug, Clone, Copy)]
pub struct MouseButton {
    pub down: bool,
    pub click_count: i32,
    pub button: MouseButtonKind,
    pub modifiers: i32,
    pub pos: Point,
}

impl MouseButton {
    /// Creates a new mouse button event.
    pub fn new(down: bool, button: MouseButtonKind, pos: Point) -> Self {
        Self {
            down,
            click_count: 1,
            button,
            modifiers: 0,
            pos,
        }
    }
}

/// Key codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    // Letters
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,

    // Numbers
    Key0,
    Key1,
    Key2,
    Key3,
    Key4,
    Key5,
    Key6,
    Key7,
    Key8,
    Key9,

    // Function keys
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,

    // Navigation
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,

    // Editing
    Backspace,
    Delete,
    Insert,
    Enter,
    Tab,
    Escape,
    Space,

    // Modifiers
    Shift,
    Control,
    Alt,
    Super,
    LeftShift,
    RightShift,
    LeftControl,
    RightControl,
    LeftAlt,
    RightAlt,
    LeftSuper,
    RightSuper,

    // Other
    CapsLock,
    NumLock,
    ScrollLock,
    PrintScreen,
    Pause,
    Menu,

    Unknown,
}

/// Key action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    Press,
    Release,
    Repeat,
}

/// Key event information.
#[derive(Debug, Clone, Copy)]
pub struct KeyInfo {
    pub key: KeyCode,
    pub action: KeyAction,
    pub modifiers: i32,
}

/// Text input information.
#[derive(Debug, Clone, Copy)]
pub struct TextInfo {
    pub codepoint: char,
    pub modifiers: i32,
}

/// Cursor tracking status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorTracking {
    Entering,
    Hovering,
    Leaving,
}

/// Cursor type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorType {
    #[default]
    Arrow,
    IBeam,
    CrossHair,
    Hand,
    HResize,
    VResize,
}

/// Drop event information.
#[derive(Debug, Clone)]
pub struct DropInfo {
    pub where_: Point,
    pub data: HashMap<String, String>,
}

impl DropInfo {
    /// Creates a new drop info.
    pub fn new(pos: Point) -> Self {
        Self {
            where_: pos,
            data: HashMap::new(),
        }
    }
}

/// Modifier key flags.
pub mod modifiers {
    pub const SHIFT: i32 = 1 << 0;
    pub const CONTROL: i32 = 1 << 1;
    pub const ALT: i32 = 1 << 2;
    pub const SUPER: i32 = 1 << 3;
    pub const CAPS_LOCK: i32 = 1 << 4;
    pub const NUM_LOCK: i32 = 1 << 5;

    /// Platform-specific action modifier (Cmd on macOS, Ctrl on Windows/Linux).
    #[cfg(target_os = "macos")]
    pub const ACTION: i32 = SUPER;
    #[cfg(not(target_os = "macos"))]
    pub const ACTION: i32 = CONTROL;
}

/// Base view trait for platform-specific implementations.
pub trait BaseView {
    /// Draws the view content.
    fn draw(&mut self, canvas: &mut Canvas);

    /// Handles mouse click events.
    fn click(&mut self, btn: MouseButton);

    /// Handles mouse drag events.
    fn drag(&mut self, btn: MouseButton);

    /// Handles cursor movement events.
    fn cursor(&mut self, p: Point, status: CursorTracking);

    /// Handles scroll events.
    fn scroll(&mut self, dir: Point, p: Point);

    /// Handles key events.
    fn key(&mut self, k: KeyInfo) -> bool;

    /// Handles text input events.
    fn text(&mut self, info: TextInfo) -> bool;

    /// Called when the view gains focus.
    fn begin_focus(&mut self);

    /// Called when the view loses focus.
    fn end_focus(&mut self);

    /// Handles drop tracking events.
    fn track_drop(&mut self, info: &DropInfo, status: CursorTracking);

    /// Handles drop events.
    fn drop(&mut self, info: &DropInfo) -> bool;

    /// Called periodically for idle processing.
    fn poll(&mut self);
}

/// The main view struct that manages the UI content.
pub struct View {
    bounds: Rect,
    cursor_pos: Point,
    scale: f32,
    content: Option<ElementPtr>,
    is_focus: bool,
    redraw_after: Cell<Option<Duration>>,
}

impl View {
    /// Creates a new view with the given size.
    pub fn new(size: Extent) -> Self {
        Self {
            bounds: Rect::from_origin_size(Point::zero(), size),
            cursor_pos: Point::zero(),
            scale: 1.0,
            content: None,
            is_focus: false,
            redraw_after: Cell::new(None),
        }
    }

    /// Asks for the window to be redrawn after `delay`, for an element that
    /// changes without any further event. Only has an effect while an element
    /// handles an event.
    pub fn request_redraw_after(&self, delay: Duration) {
        let earlier = self.redraw_after.get().map_or(delay, |d| d.min(delay));
        self.redraw_after.set(Some(earlier));
    }

    /// Returns the request made with
    /// [`request_redraw_after`](Self::request_redraw_after), and forgets it.
    pub(crate) fn take_redraw_request(&self) -> Option<Duration> {
        self.redraw_after.take()
    }

    /// Returns the view bounds.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Returns the view size.
    pub fn size(&self) -> Extent {
        self.bounds.size()
    }

    /// Sets the view size.
    pub fn set_size(&mut self, size: Extent) {
        self.bounds = Rect::from_origin_size(Point::zero(), size);
    }

    /// Returns the current cursor position.
    pub fn cursor_pos(&self) -> Point {
        self.cursor_pos
    }

    /// Returns the current scale factor.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Sets the scale factor.
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale;
    }

    /// Sets the view content.
    pub fn set_content(&mut self, content: ElementPtr) {
        self.content = Some(content);
    }

    /// Returns the content element.
    pub fn content(&self) -> Option<&ElementPtr> {
        self.content.as_ref()
    }

    /// Returns the view limits based on content.
    pub fn limits(&self) -> ViewLimits {
        self.content
            .as_ref()
            .zip(Canvas::new(1, 1))
            .map_or(ViewLimits::full(), |(content, canvas)| {
                content.limits(&BasicContext::new(self, &RefCell::new(canvas)))
            })
    }

    /// Returns whether the view has focus.
    pub fn has_focus(&self) -> bool {
        self.is_focus
    }

    /// Triggers a refresh of the entire view.
    pub fn refresh(&self) {
        // Platform-specific implementation would trigger redraw
    }

    /// Triggers a refresh of a specific area.
    pub fn refresh_area(&self, area: Rect) {
        // Platform-specific implementation would trigger partial redraw
    }
}

impl View {
    /// Passes an event to the content.
    fn dispatch<R>(&self, f: impl FnOnce(&ElementPtr, &Context) -> R) -> Option<R> {
        let content = self.content.as_ref()?;
        let canvas = RefCell::new(Canvas::new(1, 1)?);
        Some(f(content, &Context::new(self, &canvas, self.bounds)))
    }
}

impl BaseView for View {
    fn draw(&mut self, canvas: &mut Canvas) {
        if let Some(content) = &self.content {
            crate::host::draw_content(canvas, content, self);
        }
    }

    fn click(&mut self, btn: MouseButton) {
        self.dispatch(|content, ctx| {
            if btn.down {
                content.clear_focus();
            }
            content.handle_click(ctx, btn)
        });
    }

    fn drag(&mut self, btn: MouseButton) {
        self.dispatch(|content, ctx| content.handle_drag(ctx, btn));
    }

    fn cursor(&mut self, p: Point, status: CursorTracking) {
        self.cursor_pos = p;
        self.dispatch(|content, ctx| content.handle_cursor(ctx, p, status));
    }

    fn scroll(&mut self, dir: Point, p: Point) {
        self.dispatch(|content, ctx| content.handle_scroll(ctx, dir, p));
    }

    fn key(&mut self, k: KeyInfo) -> bool {
        self.dispatch(|content, ctx| content.handle_key(ctx, k))
            .unwrap_or(false)
    }

    fn text(&mut self, info: TextInfo) -> bool {
        self.dispatch(|content, ctx| content.handle_text(ctx, info))
            .unwrap_or(false)
    }

    fn begin_focus(&mut self) {
        self.is_focus = true;
    }

    fn end_focus(&mut self) {
        self.is_focus = false;
    }

    // Elements only take drops through `&mut self`, which shared content does
    // not allow.
    fn track_drop(&mut self, _info: &DropInfo, _status: CursorTracking) {}

    fn drop(&mut self, _info: &DropInfo) -> bool {
        false
    }

    fn poll(&mut self) {}
}

/// Gets the clipboard contents.
pub fn clipboard() -> String {
    crate::host::get_clipboard()
}

/// Sets the clipboard contents.
pub fn set_clipboard(text: &str) {
    crate::host::set_clipboard(text);
}

/// Sets the cursor type.
pub fn set_cursor(cursor: CursorType) {
    crate::host::set_cursor(cursor);
}

/// Returns the scroll direction preference (1.0 or -1.0).
pub fn scroll_direction() -> Point {
    Point::new(1.0, 1.0)
}
