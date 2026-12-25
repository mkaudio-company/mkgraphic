//! Host module for platform-specific implementations.
//!
//! This module provides the platform abstraction layer for creating windows
//! and running the application event loop.

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "macos")]
use self::macos as platform;
#[cfg(target_os = "macos")]
pub use macos::{choose_file_to_open, choose_file_to_save, choose_folder, MacOSApp, MacOSWindow};

#[cfg(target_os = "windows")]
use self::windows as platform;
#[cfg(target_os = "windows")]
pub use self::windows::{WindowsApp, WindowsTimer, WindowsWindow};

#[cfg(target_os = "linux")]
use self::linux as platform;
#[cfg(target_os = "linux")]
pub use self::linux::{LinuxApp, LinuxTimer, LinuxWindow};

#[cfg(any(target_os = "windows", target_os = "linux", test))]
use std::cell::Cell;
use std::cell::RefCell;
use std::time::Duration;
#[cfg(any(target_os = "windows", target_os = "linux", test))]
use std::time::Instant;

use crate::element::context::Context;
use crate::element::ElementPtr;
use crate::support::canvas::Canvas;
use crate::support::color::Color;
use crate::support::point::Extent;
#[cfg(any(target_os = "windows", target_os = "linux", test))]
use crate::support::point::Point;
use crate::support::rect::Rect;
#[cfg(any(target_os = "windows", target_os = "linux", test))]
use crate::view::MouseButtonKind;
use crate::view::{CursorType, View};

#[cfg(target_os = "macos")]
use objc2_foundation::MainThreadMarker;

/// The time and distance (in points) within which clicks count as one
/// multiple click.
#[cfg(any(target_os = "windows", target_os = "linux", test))]
const MULTI_CLICK: (Duration, f32) = (Duration::from_millis(500), 4.0);

/// Counts double and triple clicks, for systems that don't.
#[cfg(any(target_os = "windows", target_os = "linux", test))]
#[derive(Default)]
struct ClickCounter(Cell<Option<(Instant, Point, MouseButtonKind, i32)>>);

#[cfg(any(target_os = "windows", target_os = "linux", test))]
impl ClickCounter {
    /// Returns the number of clicks for a button that was pressed (`down`) or
    /// released at `pos`.
    fn count(&self, button: MouseButtonKind, down: bool, pos: Point, now: Instant) -> i32 {
        let last = self.0.get().filter(|last| last.2 == button);
        if !down {
            return last.map_or(1, |last| last.3);
        }
        let count = match last {
            Some((time, p, _, count))
                if now.duration_since(time) <= MULTI_CLICK.0
                    && (p.x - pos.x).abs().max((p.y - pos.y).abs()) <= MULTI_CLICK.1 =>
            {
                count + 1
            }
            _ => 1,
        };
        self.0.set(Some((now, pos, button, count)));
        count
    }
}

/// Passes an event to the content of a window with the given size in points.
///
/// Returns the result of `f`, and after what time an element wants to be
/// redrawn even if nothing else happens. The content is not borrowed during
/// the call, since it may well set another one.
fn dispatch<R>(
    content: &RefCell<Option<ElementPtr>>,
    size: Extent,
    f: impl FnOnce(&ElementPtr, &Context) -> R,
) -> Option<(R, Option<Duration>)> {
    let content = content.borrow().clone()?;
    // Elements need a canvas to measure text, but don't draw with it here.
    let canvas = RefCell::new(Canvas::new(1, 1)?);
    let view = View::new(size);
    let bounds = Rect::new(0.0, 0.0, size.x, size.y);
    let result = f(&content, &Context::new(&view, &canvas, bounds));
    Some((result, view.take_redraw_request()))
}

/// Draws the content of a window with the given size in points, at `scale`
/// pixels per point.
fn render_content(canvas: &mut Canvas, content: Option<&ElementPtr>, size: Extent, scale: f32) {
    // Clear with dark background
    canvas.clear(Color::new(0.2, 0.2, 0.2, 1.0));

    // Establish the HiDPI base scale so element drawing (which
    // operates entirely in logical points) rasterizes across the
    // full physical pixel resolution of the canvas.
    canvas.reset_transform();
    canvas.scale(scale, scale);

    let Some(content) = content else {
        return;
    };
    let mut view = View::new(size);
    view.set_scale(scale);
    draw_content(canvas, content, &view);
}

/// Draws `content` over what is on the canvas, in the bounds of `view`.
pub(crate) fn draw_content(canvas: &mut Canvas, content: &ElementPtr, view: &View) {
    let Some(placeholder) = Canvas::new(1, 1) else {
        return;
    };

    // The context needs the canvas in a RefCell: take it out, draw, then put
    // it back.
    let canvas_cell = RefCell::new(std::mem::replace(canvas, placeholder));
    let ctx = Context::new(view, &canvas_cell, view.bounds());

    // Draw the content element, then every overlay (an expanded dropdown
    // popup, etc.) in a genuinely separate second pass over the *whole* tree
    // -- not embedded in `draw` itself, which was a real bug for any overlay
    // nested more than one level deep (see the comment at
    // `element::composite::Children::draw_overlay`).
    content.draw(&ctx);
    content.draw_overlay(&ctx);

    *canvas = canvas_cell.into_inner();
}

/// Reads the system clipboard's plain-text contents, or an empty string
/// if it holds none (empty, or a non-text item).
///
/// On Linux, this needs an [`App`] on the current thread.
pub fn get_clipboard() -> String {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        platform::get_clipboard()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        String::new()
    }
}

/// Writes `text` to the system clipboard, replacing its previous
/// contents.
///
/// On Linux, this needs an [`App`] on the current thread, and programs can
/// only paste the text for as long as that runs.
pub fn set_clipboard(text: &str) {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    platform::set_clipboard(text);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let _ = text;
}

/// Sets the shape of the mouse cursor.
pub fn set_cursor(cursor: CursorType) {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    platform::set_cursor(cursor);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let _ = cursor;
}

/// Window position.
#[derive(Debug, Clone, Copy)]
pub struct WindowPosition {
    pub x: i32,
    pub y: i32,
}

impl WindowPosition {
    /// Creates a new window position.
    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// Center the window on screen.
    pub fn center() -> Self {
        Self { x: -1, y: -1 } // Sentinel value for centering
    }
}

impl Default for WindowPosition {
    fn default() -> Self {
        Self::center()
    }
}

/// Window style flags.
#[derive(Debug, Clone, Copy)]
pub struct WindowStyle {
    pub closable: bool,
    pub miniaturizable: bool,
    pub resizable: bool,
    pub borderless: bool,
}

impl Default for WindowStyle {
    fn default() -> Self {
        Self {
            closable: true,
            miniaturizable: true,
            resizable: true,
            borderless: false,
        }
    }
}

impl WindowStyle {
    /// Creates a borderless window style.
    pub fn borderless() -> Self {
        Self {
            closable: false,
            miniaturizable: false,
            resizable: false,
            borderless: true,
        }
    }
}

/// Window handle type (platform-specific).
pub type WindowHandle = *mut std::ffi::c_void;

/// View handle type (platform-specific).
pub type ViewHandle = *mut std::ffi::c_void;

/// Window builder for creating windows with various options.
pub struct WindowBuilder {
    title: String,
    size: Extent,
    position: WindowPosition,
    style: WindowStyle,
    min_size: Option<Extent>,
    max_size: Option<Extent>,
}

impl WindowBuilder {
    /// Creates a new window builder with the given title and size.
    pub fn new(title: impl Into<String>, size: Extent) -> Self {
        Self {
            title: title.into(),
            size,
            position: WindowPosition::default(),
            style: WindowStyle::default(),
            min_size: None,
            max_size: None,
        }
    }

    /// Sets the window position.
    pub fn position(mut self, pos: WindowPosition) -> Self {
        self.position = pos;
        self
    }

    /// Sets the window style.
    pub fn style(mut self, style: WindowStyle) -> Self {
        self.style = style;
        self
    }

    /// Sets the minimum size.
    pub fn min_size(mut self, size: Extent) -> Self {
        self.min_size = Some(size);
        self
    }

    /// Sets the maximum size.
    pub fn max_size(mut self, size: Extent) -> Self {
        self.max_size = Some(size);
        self
    }

    /// Builds the window.
    pub fn build(self) -> Window {
        Window::new_with_options(self)
    }
}

/// A platform window.
pub struct Window {
    title: String,
    size: Extent,
    position: WindowPosition,
    style: WindowStyle,
    view: View,
    handle: Option<WindowHandle>,
    #[cfg(target_os = "macos")]
    macos_window: Option<MacOSWindow>,
    #[cfg(target_os = "windows")]
    windows_window: Option<WindowsWindow>,
    #[cfg(target_os = "linux")]
    linux_window: Option<LinuxWindow>,
}

impl Window {
    /// Creates a new window with the given title and size.
    pub fn new(title: impl Into<String>, size: Extent) -> Self {
        let title_str = title.into();

        #[cfg(target_os = "macos")]
        let macos_window =
            { MainThreadMarker::new().map(|mtm| MacOSWindow::new(&title_str, size, mtm)) };
        #[cfg(target_os = "windows")]
        let windows_window = WindowsWindow::new(&title_str, size);
        #[cfg(target_os = "linux")]
        let linux_window = LinuxWindow::new(&title_str, size);

        Self {
            title: title_str,
            size,
            position: WindowPosition::default(),
            style: WindowStyle::default(),
            view: View::new(size),
            handle: None,
            #[cfg(target_os = "macos")]
            macos_window,
            #[cfg(target_os = "windows")]
            windows_window,
            #[cfg(target_os = "linux")]
            linux_window,
        }
    }

    /// Creates a new window with the given options.
    fn new_with_options(builder: WindowBuilder) -> Self {
        #[cfg(target_os = "macos")]
        let macos_window = {
            MainThreadMarker::new().map(|mtm| {
                let window =
                    MacOSWindow::new_with_style(&builder.title, builder.size, builder.style, mtm);
                window.set_size_limits(builder.min_size, builder.max_size);
                window.set_position(builder.position);
                window
            })
        };
        #[cfg(target_os = "windows")]
        let windows_window =
            WindowsWindow::new_with_style(&builder.title, builder.size, builder.style).inspect(
                |window| {
                    window.set_size_limits(builder.min_size, builder.max_size);
                    window.set_position(builder.position);
                },
            );
        #[cfg(target_os = "linux")]
        let linux_window = LinuxWindow::new_with_style(&builder.title, builder.size, builder.style)
            .inspect(|window| {
                window.set_size_limits(builder.min_size, builder.max_size);
                window.set_position(builder.position);
            });

        Self {
            title: builder.title,
            size: builder.size,
            position: builder.position,
            style: builder.style,
            view: View::new(builder.size),
            handle: None,
            #[cfg(target_os = "macos")]
            macos_window,
            #[cfg(target_os = "windows")]
            windows_window,
            #[cfg(target_os = "linux")]
            linux_window,
        }
    }

    /// Returns the window title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Sets the window title.
    pub fn set_title(&mut self, title: impl Into<String>) {
        self.title = title.into();
        #[cfg(target_os = "macos")]
        if let Some(ref win) = self.macos_window {
            win.set_title(&self.title);
        }
        #[cfg(target_os = "windows")]
        if let Some(ref win) = self.windows_window {
            win.set_title(&self.title);
        }
        #[cfg(target_os = "linux")]
        if let Some(ref win) = self.linux_window {
            win.set_title(&self.title);
        }
    }

    /// Returns the window size.
    pub fn size(&self) -> Extent {
        self.size
    }

    /// Sets the window size.
    pub fn set_size(&mut self, size: Extent) {
        self.size = size;
        self.view.set_size(size);
        #[cfg(target_os = "macos")]
        if let Some(ref win) = self.macos_window {
            win.set_size(size);
        }
        #[cfg(target_os = "windows")]
        if let Some(ref win) = self.windows_window {
            win.set_size(size);
        }
        #[cfg(target_os = "linux")]
        if let Some(ref win) = self.linux_window {
            win.set_size(size);
        }
    }

    /// Returns the window position.
    pub fn position(&self) -> WindowPosition {
        self.position
    }

    /// Sets the position of the top left corner of the window on the screen.
    ///
    /// Under Wayland, the compositor may place it elsewhere.
    pub fn set_position(&mut self, pos: WindowPosition) {
        self.position = pos;
        #[cfg(target_os = "macos")]
        if let Some(ref win) = self.macos_window {
            win.set_position(pos);
        }
        #[cfg(target_os = "windows")]
        if let Some(ref win) = self.windows_window {
            win.set_position(pos);
        }
        #[cfg(target_os = "linux")]
        if let Some(ref win) = self.linux_window {
            win.set_position(pos);
        }
    }

    /// Returns a reference to the view.
    pub fn view(&self) -> &View {
        &self.view
    }

    /// Returns a mutable reference to the view.
    pub fn view_mut(&mut self) -> &mut View {
        &mut self.view
    }

    /// Sets the window content.
    pub fn set_content(&mut self, content: ElementPtr) {
        self.view.set_content(content.clone());
        #[cfg(target_os = "macos")]
        if let Some(ref win) = self.macos_window {
            win.set_content(content.clone());
        }
        #[cfg(target_os = "windows")]
        if let Some(ref win) = self.windows_window {
            win.set_content(content.clone());
        }
        #[cfg(target_os = "linux")]
        if let Some(ref win) = self.linux_window {
            win.set_content(content);
        }
    }

    /// Calls `callback` whenever this window becomes the active one, which
    /// gets the keyboard input. Replaces the previous callback.
    pub fn on_focus(&self, callback: impl Fn() + 'static) {
        #[cfg(target_os = "macos")]
        if let Some(ref win) = self.macos_window {
            win.on_focus(callback);
        }
        #[cfg(target_os = "windows")]
        if let Some(ref win) = self.windows_window {
            win.on_focus(callback);
        }
        #[cfg(target_os = "linux")]
        if let Some(ref win) = self.linux_window {
            win.on_focus(callback);
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        let _ = callback;
    }

    /// Shows the window.
    pub fn show(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(ref win) = self.macos_window {
            win.show();
        }
        #[cfg(target_os = "windows")]
        if let Some(ref win) = self.windows_window {
            win.show();
        }
        #[cfg(target_os = "linux")]
        if let Some(ref win) = self.linux_window {
            win.show();
        }
    }

    /// Hides the window.
    pub fn hide(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(ref win) = self.macos_window {
            win.hide();
        }
        #[cfg(target_os = "windows")]
        if let Some(ref win) = self.windows_window {
            win.hide();
        }
        #[cfg(target_os = "linux")]
        if let Some(ref win) = self.linux_window {
            win.hide();
        }
    }

    /// Closes the window.
    pub fn close(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(ref win) = self.macos_window {
            win.close();
        }
        #[cfg(target_os = "windows")]
        if let Some(ref win) = self.windows_window {
            win.close();
        }
        #[cfg(target_os = "linux")]
        if let Some(ref win) = self.linux_window {
            win.close();
        }
    }

    /// Returns whether the window is visible.
    pub fn is_visible(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.macos_window
                .as_ref()
                .is_some_and(|window| window.is_visible())
        }
        #[cfg(target_os = "windows")]
        {
            self.windows_window
                .as_ref()
                .is_some_and(|window| window.is_visible())
        }
        #[cfg(target_os = "linux")]
        {
            self.linux_window
                .as_ref()
                .is_some_and(|window| window.is_visible())
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            false
        }
    }

    /// Triggers a refresh of the window.
    pub fn refresh(&self) {
        self.view.refresh();
        // `View::refresh` above is a platform-agnostic no-op stub; the
        // macOS backend's actual `setNeedsDisplay` call lives on
        // `MacOSWindow` instead, same as every other method here that
        // forwards to it. Without this, nothing calling `Window::refresh`
        // (e.g. a timer callback updating a widget's text outside of any
        // mouse/key event) ever produced a visible repaint -- confirmed by
        // running the `timer` example and observing the status bar's text
        // freeze after whatever the first incidental repaint happened to
        // catch.
        #[cfg(target_os = "macos")]
        if let Some(ref win) = self.macos_window {
            win.refresh();
        }
        #[cfg(target_os = "windows")]
        if let Some(ref win) = self.windows_window {
            win.refresh();
        }
        #[cfg(target_os = "linux")]
        if let Some(ref win) = self.linux_window {
            win.refresh();
        }
    }

    /// Returns the platform native window handle (macOS: `NSWindow*`,
    /// Windows: `HWND`, Linux: X11 window ID), for embedding
    /// externally-managed content into the window instead of using
    /// mkgraphic's own element tree for it.
    pub fn handle(&self) -> Option<WindowHandle> {
        #[cfg(target_os = "macos")]
        {
            self.macos_window
                .as_ref()
                .map(|window| window.native_window_handle())
        }
        #[cfg(target_os = "windows")]
        {
            self.windows_window
                .as_ref()
                .map(|window| window.native_window_handle())
        }
        #[cfg(target_os = "linux")]
        {
            self.linux_window
                .as_ref()
                .map(|window| window.native_window_handle())
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            self.handle
        }
    }
}

/// What happens when the app's window is closed (the red button, not
/// `Window::hide`/`App::stop`).
///
/// Neither behavior was previously available at all: closing the window
/// left the app running with no window and no way to get one back (the
/// default AppKit behavior for an app with no delegate), which looked
/// exactly like a hung/broken app from the Dock -- clicking its icon did
/// nothing since there was nothing telling AppKit how to respond.
pub enum CloseBehavior {
    /// Quit the whole app, matching a typical single-window utility.
    QuitApp,
    /// Keep the app running with no visible windows. When the OS asks the
    /// app to "reopen" with none visible (e.g. the user clicks its Dock
    /// icon), `rebuild` is called to construct a fresh window, which the
    /// app then shows and keeps alive for as long as it keeps running.
    KeepRunning(Box<dyn Fn() -> Window>),
}

/// The application.
pub struct App {
    running: bool,
    #[cfg(target_os = "macos")]
    macos_app: Option<MacOSApp>,
    #[cfg(target_os = "windows")]
    windows_app: Option<WindowsApp>,
    #[cfg(target_os = "linux")]
    linux_app: Option<LinuxApp>,
}

impl App {
    /// Creates a new application.
    pub fn new() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self {
                running: false,
                macos_app: MacOSApp::new(),
            }
        }
        #[cfg(target_os = "windows")]
        {
            Self {
                running: false,
                windows_app: WindowsApp::new(),
            }
        }
        #[cfg(target_os = "linux")]
        {
            Self {
                running: false,
                linux_app: LinuxApp::new(),
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Self { running: false }
        }
    }

    /// Runs the application event loop.
    pub fn run(&mut self) {
        self.running = true;
        #[cfg(target_os = "macos")]
        {
            if let Some(ref app) = self.macos_app {
                app.run();
            }
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(ref app) = self.windows_app {
                app.run();
            }
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(ref mut app) = self.linux_app {
                app.run();
            }
        }
    }

    /// Stops the application.
    pub fn stop(&mut self) {
        self.running = false;
        #[cfg(target_os = "macos")]
        {
            if let Some(ref app) = self.macos_app {
                app.stop();
            }
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(ref app) = self.windows_app {
                app.stop();
            }
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(ref mut app) = self.linux_app {
                app.stop();
            }
        }
    }

    /// Returns whether the application is running.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Returns the main thread marker (macOS only).
    #[cfg(target_os = "macos")]
    pub fn main_thread_marker(&self) -> Option<MainThreadMarker> {
        MainThreadMarker::new()
    }

    /// Configures what happens when the app's window is closed (see
    /// [`CloseBehavior`]). Call before [`Self::run`].
    ///
    /// Covers macOS, Windows, and Linux/X11, but only macOS can honor the
    /// `KeepRunning` closure's rebuild -- it's wired to
    /// `applicationShouldHandleReopen:hasVisibleWindows:`, triggered by
    /// clicking the Dock icon. Windows and Linux have no equivalent native
    /// gesture, so on those platforms `KeepRunning` only suppresses quitting
    /// when the last window closes; the rebuild closure is never invoked.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn set_close_behavior(&self, behavior: CloseBehavior) {
        #[cfg(target_os = "macos")]
        if let Some(ref app) = self.macos_app {
            app.set_close_behavior(behavior);
        }
        #[cfg(target_os = "windows")]
        if let Some(ref app) = self.windows_app {
            app.set_close_behavior(behavior);
        }
        #[cfg(target_os = "linux")]
        if let Some(ref app) = self.linux_app {
            app.set_close_behavior(behavior);
        }
    }

    /// Schedules `callback` to run repeatedly on the main thread every
    /// `interval_secs` seconds, for as long as the returned [`Timer`] is
    /// kept alive (dropping it stops the callback -- see [`Timer`]'s own
    /// docs). This is mkgraphic's first timer/idle-callback primitive:
    /// previously there was no way for an app to update UI state on a
    /// schedule rather than in direct response to an event the platform
    /// backend was already dispatching (macOS's AppKit backend in
    /// particular only repaints from inside its own mouse/key handlers),
    /// which made e.g. streaming live subprocess output or auto-polling a
    /// language server's diagnostics impossible without blocking the UI
    /// thread until the work finished.
    ///
    /// Covers macOS, Windows, and Linux/X11.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn schedule_timer(&self, interval_secs: f64, callback: impl FnMut() + 'static) -> Timer {
        #[cfg(target_os = "macos")]
        let inner = self
            .macos_app
            .as_ref()
            .expect("App::new should have created a MacOSApp")
            .schedule_timer(interval_secs, true, callback);
        #[cfg(target_os = "windows")]
        let inner = self
            .windows_app
            .as_ref()
            .expect("App::new should have created a WindowsApp")
            .schedule_timer(interval_secs, true, callback);
        #[cfg(target_os = "linux")]
        let inner = self
            .linux_app
            .as_ref()
            .expect("App::new should have created a LinuxApp")
            .schedule_timer(interval_secs, true, callback);
        Timer { inner }
    }

    /// Runs `callback` once, the next time the main run loop turns (a
    /// zero-delay, non-repeating timer -- the "idle callback" half of this
    /// primitive). Unlike [`Self::schedule_timer`], the caller doesn't need
    /// to hold on to anything: the timer invalidates itself immediately
    /// after firing once.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn schedule_once(&self, callback: impl FnOnce() + 'static) {
        // `schedule_timer` takes `FnMut`; wrap the `FnOnce` in an `Option`
        // so it can be called through a `&mut self` closure while only
        // ever actually running the inner callback the one time it fires
        // (`repeats: false`, so there's no second call to worry about, but
        // `FnMut`'s type still requires something callable more than once
        // in principle).
        let mut callback = Some(callback);
        #[cfg(target_os = "macos")]
        let inner = self
            .macos_app
            .as_ref()
            .expect("App::new should have created a MacOSApp")
            .schedule_timer(0.0, false, move || {
                if let Some(callback) = callback.take() {
                    callback();
                }
            });
        #[cfg(target_os = "windows")]
        let inner = self
            .windows_app
            .as_ref()
            .expect("App::new should have created a WindowsApp")
            .schedule_timer(0.0, false, move || {
                if let Some(callback) = callback.take() {
                    callback();
                }
            });
        #[cfg(target_os = "linux")]
        let inner = self
            .linux_app
            .as_ref()
            .expect("App::new should have created a LinuxApp")
            .schedule_timer(0.0, false, move || {
                if let Some(callback) = callback.take() {
                    callback();
                }
            });
        // Intentionally leaked: a one-shot timer has no handle for the
        // caller to hold, and it invalidates (and the run loop drops its
        // reference to it) right after firing once on its own.
        std::mem::forget(inner);
    }
}

/// A handle to a [`App::schedule_timer`] callback. Dropping this (or
/// calling [`Self::cancel`]) stops future firings -- the timer is not kept
/// alive by anything else once this handle is gone, so letting it drop
/// (e.g. a local variable going out of scope) is a real, if easy to miss,
/// way to stop a timer.
#[cfg(target_os = "macos")]
pub struct Timer {
    inner: objc2::rc::Retained<objc2_foundation::NSTimer>,
}

#[cfg(target_os = "windows")]
pub struct Timer {
    inner: WindowsTimer,
}

#[cfg(target_os = "linux")]
pub struct Timer {
    inner: LinuxTimer,
}

#[cfg(target_os = "macos")]
impl Timer {
    /// Stops future firings. Also happens automatically on drop.
    pub fn cancel(&self) {
        unsafe {
            self.inner.invalidate();
        }
    }
}

#[cfg(target_os = "windows")]
impl Timer {
    /// Stops future firings. Also happens automatically on drop.
    pub fn cancel(&self) {
        self.inner.cancel();
    }
}

#[cfg(target_os = "linux")]
impl Timer {
    /// Stops future firings. Also happens automatically on drop.
    pub fn cancel(&self) {
        self.inner.cancel();
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
impl Drop for Timer {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

/// Error type for platform operations.
#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("Failed to create window: {0}")]
    WindowCreation(String),

    #[error("Failed to initialize application: {0}")]
    Initialization(String),

    #[error("Platform error: {0}")]
    Other(String),
}

/// Result type for platform operations.
pub type PlatformResult<T> = Result<T, PlatformError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_clicks_in_quick_succession_at_the_same_place() {
        let counter = ClickCounter::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let p = Point::new(10.0, 10.0);
        let left = MouseButtonKind::Left;

        assert_eq!(counter.count(left, true, p, at(0)), 1);
        assert_eq!(counter.count(left, false, p, at(50)), 1);
        assert_eq!(counter.count(left, true, p, at(200)), 2);
        assert_eq!(counter.count(left, false, p, at(250)), 2);
        assert_eq!(
            counter.count(left, true, Point::new(30.0, 10.0), at(300)),
            1
        );
        assert_eq!(counter.count(left, true, p, at(2000)), 1);
        assert_eq!(counter.count(MouseButtonKind::Right, true, p, at(2010)), 1);
    }
}
