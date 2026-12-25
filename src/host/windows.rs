//! Windows platform implementation.
//!
//! This module provides the Windows-specific implementation using Win32 API
//! through the windows crate.

#![cfg(target_os = "windows")]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::size_of;
use std::rc::Rc;
use std::time::Instant;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromWindow, ScreenToClient,
    StretchDIBits, UpdateWindow, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::SystemServices::{MK_LBUTTON, MK_MBUTTON, MK_RBUTTON};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_CAPITAL, VK_CONTROL, VK_LWIN, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, EnableMenuItem, GetClientRect, GetMessageW,
    GetSystemMenu, GetWindowLongPtrW, GetWindowLongW, GetWindowRect, IsWindowVisible, KillTimer,
    LoadCursorW, PostQuitMessage, RegisterClassW, SetCursor, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT,
    GWLP_USERDATA, GWL_STYLE, HTCLIENT, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_SIZENS,
    IDC_SIZEWE, MF_BYCOMMAND, MF_GRAYED, MINMAXINFO, MSG, SC_CLOSE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CHAR, WM_DESTROY,
    WM_DPICHANGED, WM_GETMINMAXINFO, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SETFOCUS, WM_SIZE, WM_TIMER, WNDCLASSW,
    WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

use super::{ClickCounter, CloseBehavior, WindowPosition, WindowStyle};
use crate::element::context::Context;
use crate::element::ElementPtr;
use crate::support::canvas::Canvas;
use crate::support::point::{Extent, Point};
use crate::view::{
    CursorTracking, CursorType, KeyAction, KeyCode, KeyInfo, MouseButton, MouseButtonKind,
    TextInfo, View,
};

/// Translates a Windows virtual key code to our KeyCode enum.
pub fn translate_key(vk: i32) -> KeyCode {
    match vk {
        0x41 => KeyCode::A,
        0x42 => KeyCode::B,
        0x43 => KeyCode::C,
        0x44 => KeyCode::D,
        0x45 => KeyCode::E,
        0x46 => KeyCode::F,
        0x47 => KeyCode::G,
        0x48 => KeyCode::H,
        0x49 => KeyCode::I,
        0x4A => KeyCode::J,
        0x4B => KeyCode::K,
        0x4C => KeyCode::L,
        0x4D => KeyCode::M,
        0x4E => KeyCode::N,
        0x4F => KeyCode::O,
        0x50 => KeyCode::P,
        0x51 => KeyCode::Q,
        0x52 => KeyCode::R,
        0x53 => KeyCode::S,
        0x54 => KeyCode::T,
        0x55 => KeyCode::U,
        0x56 => KeyCode::V,
        0x57 => KeyCode::W,
        0x58 => KeyCode::X,
        0x59 => KeyCode::Y,
        0x5A => KeyCode::Z,
        0x30 => KeyCode::Key0,
        0x31 => KeyCode::Key1,
        0x32 => KeyCode::Key2,
        0x33 => KeyCode::Key3,
        0x34 => KeyCode::Key4,
        0x35 => KeyCode::Key5,
        0x36 => KeyCode::Key6,
        0x37 => KeyCode::Key7,
        0x38 => KeyCode::Key8,
        0x39 => KeyCode::Key9,
        0x70 => KeyCode::F1,
        0x71 => KeyCode::F2,
        0x72 => KeyCode::F3,
        0x73 => KeyCode::F4,
        0x74 => KeyCode::F5,
        0x75 => KeyCode::F6,
        0x76 => KeyCode::F7,
        0x77 => KeyCode::F8,
        0x78 => KeyCode::F9,
        0x79 => KeyCode::F10,
        0x7A => KeyCode::F11,
        0x7B => KeyCode::F12,
        0x26 => KeyCode::Up,
        0x28 => KeyCode::Down,
        0x25 => KeyCode::Left,
        0x27 => KeyCode::Right,
        0x24 => KeyCode::Home,
        0x23 => KeyCode::End,
        0x21 => KeyCode::PageUp,
        0x22 => KeyCode::PageDown,
        0x2D => KeyCode::Insert,
        0x2E => KeyCode::Delete,
        0x08 => KeyCode::Backspace,
        0x09 => KeyCode::Tab,
        0x0D => KeyCode::Enter,
        0x1B => KeyCode::Escape,
        0x20 => KeyCode::Space,
        0x10 => KeyCode::Shift,
        0x11 => KeyCode::Control,
        0x12 => KeyCode::Alt,
        0x5B => KeyCode::LeftSuper,
        0x5C => KeyCode::RightSuper,
        0x14 => KeyCode::CapsLock,
        0x90 => KeyCode::NumLock,
        0x91 => KeyCode::ScrollLock,
        _ => KeyCode::Unknown,
    }
}

/// Gets the current modifier key state.
pub fn get_modifiers() -> i32 {
    use crate::view::modifiers;

    let mut mods = 0i32;

    unsafe {
        if GetKeyState(VK_SHIFT.0 as i32) < 0 {
            mods |= modifiers::SHIFT;
        }
        if GetKeyState(VK_CONTROL.0 as i32) < 0 {
            mods |= modifiers::CONTROL;
        }
        if GetKeyState(VK_MENU.0 as i32) < 0 {
            mods |= modifiers::ALT;
        }
        if GetKeyState(VK_LWIN.0 as i32) < 0 {
            mods |= modifiers::SUPER;
        }
        if GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 {
            mods |= modifiers::CAPS_LOCK;
        }
    }

    mods
}

/// Sets the cursor type. It is kept while the cursor is over a window of this
/// thread.
pub fn set_cursor(cursor: CursorType) {
    CURSOR.with(|current| current.set(cursor));
    apply_cursor(cursor);
}

/// Shows a cursor until the system asks for one again.
fn apply_cursor(cursor: CursorType) {
    unsafe {
        let cursor_id = match cursor {
            CursorType::Arrow => IDC_ARROW,
            CursorType::IBeam => IDC_IBEAM,
            CursorType::CrossHair => IDC_CROSS,
            CursorType::Hand => IDC_HAND,
            CursorType::HResize => IDC_SIZEWE,
            CursorType::VResize => IDC_SIZENS,
        };

        if let Ok(cursor) = LoadCursorW(None, cursor_id) {
            SetCursor(cursor);
        }
    }
}

/// Extracts a client-coordinate mouse position from a mouse-message LPARAM.
fn get_mouse_pos(lparam: LPARAM) -> POINT {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    POINT { x, y }
}

/// Per-window state, addressed from `window_proc` via `GWLP_USERDATA` since
/// Win32 has no equivalent of Cocoa's per-object ivars. The window holds one
/// reference, which it gives up on `WM_DESTROY` (see `window_proc`).
#[derive(Default)]
struct WindowState {
    canvas: RefCell<Option<Canvas>>,
    content: RefCell<Option<ElementPtr>>,
    /// Logical (DPI-independent) size, matching the `Extent` semantics used
    /// everywhere else in the element tree - not the raw pixel size Win32
    /// APIs like `GetClientRect` report.
    size: Cell<Extent>,
    /// Smallest and largest size of the content, in points.
    size_limits: Cell<(Option<Extent>, Option<Extent>)>,
    on_focus: RefCell<Option<Rc<dyn Fn()>>>,
    clicks: ClickCounter,
    /// Whether the mouse cursor is over the window.
    hovering: Cell<bool>,
    /// The first half of a character that takes two `WM_CHAR` messages.
    high_surrogate: Cell<Option<u16>>,
}

/// Retrieves the state a `WindowsWindow` stashed on its `HWND`, if any. It
/// stays valid if the window is destroyed in the meantime, which an element
/// may well do while it handles an event.
///
/// # Safety
/// `hwnd` must be a window created by [`WindowsWindow::new`], or null.
unsafe fn window_state(hwnd: HWND) -> Option<Rc<WindowState>> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowState;
    if ptr.is_null() {
        return None;
    }
    Rc::increment_strong_count(ptr);
    Some(Rc::from_raw(ptr))
}

/// This window's current DPI scale (96 DPI == 1.0), for converting between
/// the physical pixels Win32 APIs report and the logical/point units the
/// rest of mkgraphic works in - the same role `backingScaleFactor` plays on
/// macOS, just not implicit the way AppKit makes it.
fn window_scale(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) as f32 / 96.0 }
}

/// Converts a position in the client area to points.
fn to_points(hwnd: HWND, p: POINT) -> Point {
    let scale = window_scale(hwnd);
    Point::new(p.x as f32 / scale, p.y as f32 / scale)
}

/// Returns the size of a whole window whose client area has the given size in
/// points.
fn outer_size(hwnd: HWND, size: Extent) -> (i32, i32) {
    let scale = window_scale(hwnd);
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: (size.x * scale).round() as i32,
        bottom: (size.y * scale).round() as i32,
    };
    unsafe {
        let style = WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32);
        let dpi = GetDpiForWindow(hwnd);
        let _ = AdjustWindowRectExForDpi(&mut rect, style, false, WINDOW_EX_STYLE::default(), dpi);
    }
    (rect.right - rect.left, rect.bottom - rect.top)
}

/// Timer of a window that redraws it once.
const REDRAW_TIMER: usize = 1;

/// Passes an event to the content of a window. Redraws the window if `f`
/// returns true.
fn dispatch(hwnd: HWND, state: &WindowState, f: impl FnOnce(&ElementPtr, &Context) -> bool) {
    let Some((redraw, later)) = super::dispatch(&state.content, state.size.get(), f) else {
        return;
    };
    unsafe {
        if redraw {
            let _ = InvalidateRect(hwnd, None, false);
        }
        if let Some(delay) = later {
            // Rounded up, to not draw just before it is due.
            let delay = delay.as_micros().div_ceil(1000).max(1);
            SetTimer(
                hwnd,
                REDRAW_TIMER,
                u32::try_from(delay).unwrap_or(u32::MAX),
                None,
            );
        }
    }
}

/// Returns the button that is held during a mouse message, if any.
fn held_button(wparam: WPARAM) -> Option<MouseButtonKind> {
    let held = |mask: u32| wparam.0 as u32 & mask != 0;
    if held(MK_LBUTTON.0) {
        Some(MouseButtonKind::Left)
    } else if held(MK_MBUTTON.0) {
        Some(MouseButtonKind::Middle)
    } else if held(MK_RBUTTON.0) {
        Some(MouseButtonKind::Right)
    } else {
        None
    }
}

fn mouse_button_kind(msg: u32) -> MouseButtonKind {
    match msg {
        WM_RBUTTONDOWN | WM_RBUTTONUP => MouseButtonKind::Right,
        WM_MBUTTONDOWN | WM_MBUTTONUP => MouseButtonKind::Middle,
        _ => MouseButtonKind::Left,
    }
}

/// Window procedure callback.
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_DESTROY => {
            // Give up the reference that the window has held since
            // `WindowsWindow::new_with_style`.
            let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *const WindowState;
            if !ptr.is_null() {
                drop(Rc::from_raw(ptr));
            }
            // Only quit the message loop if this was the last live window
            // and nobody asked to keep running past that (see
            // `CloseBehavior`/`App::set_close_behavior`) - otherwise leave
            // the loop blocking in `GetMessageW`, alive with no window.
            let remaining = WINDOW_COUNT.with(|count| {
                let n = count.get().saturating_sub(1);
                count.set(n);
                n
            });
            if remaining == 0 && QUIT_ON_LAST_WINDOW_CLOSED.with(|q| q.get()) {
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            if let Some(state) = window_state(hwnd) {
                paint(hwnd, &state);
            }
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_SIZE => {
            if let Some(state) = window_state(hwnd) {
                let width = (lparam.0 & 0xFFFF) as u32 as f32;
                let height = ((lparam.0 >> 16) & 0xFFFF) as u32 as f32;
                let scale = window_scale(hwnd);
                state.size.set(Extent::new(width / scale, height / scale));
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            if let Some(state) = window_state(hwnd) {
                let info = &mut *(lparam.0 as *mut MINMAXINFO);
                let (min, max) = state.size_limits.get();
                if let Some(min) = min {
                    let (x, y) = outer_size(hwnd, min);
                    info.ptMinTrackSize = POINT { x, y };
                }
                if let Some(max) = max {
                    let (x, y) = outer_size(hwnd, max);
                    info.ptMaxTrackSize = POINT { x, y };
                }
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            // Moved to a screen with another scale: take the suggested size.
            let rect = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            LRESULT(0)
        }
        WM_SETFOCUS => {
            let callback = window_state(hwnd).and_then(|state| state.on_focus.borrow().clone());
            if let Some(callback) = callback {
                callback();
            }
            LRESULT(0)
        }
        WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == HTCLIENT => {
            apply_cursor(CURSOR.with(|cursor| cursor.get()));
            LRESULT(1)
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN
        | WM_MBUTTONUP => {
            if let Some(state) = window_state(hwnd) {
                let down = matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN);
                // Follow a drag outside of the window, until the last button
                // is released.
                if down {
                    SetCapture(hwnd);
                } else if held_button(wparam).is_none() {
                    let _ = ReleaseCapture();
                }

                let pos = to_points(hwnd, get_mouse_pos(lparam));
                let button = mouse_button_kind(msg);
                let mouse_btn = MouseButton {
                    down,
                    click_count: state.clicks.count(button, down, pos, Instant::now()),
                    button,
                    modifiers: get_modifiers(),
                    pos,
                };

                dispatch(hwnd, &state, |content, ctx| {
                    // Clear focus before dispatching the click, same reasoning
                    // as the macOS backend: if the click lands on a focusable
                    // control, that control's own re-focus in handle_click
                    // must not be immediately wiped out afterward.
                    if down {
                        content.clear_focus();
                    }
                    content.handle_click(ctx, mouse_btn);
                    true
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if let Some(state) = window_state(hwnd) {
                let pos = to_points(hwnd, get_mouse_pos(lparam));
                if let Some(button) = held_button(wparam) {
                    let mouse_btn = MouseButton {
                        down: true,
                        click_count: 1,
                        button,
                        modifiers: get_modifiers(),
                        pos,
                    };
                    dispatch(hwnd, &state, |content, ctx| {
                        content.handle_drag(ctx, mouse_btn);
                        true
                    });
                } else {
                    let status = if state.hovering.replace(true) {
                        CursorTracking::Hovering
                    } else {
                        // WM_MOUSELEAVE is only sent on request, once.
                        let mut request = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut request);
                        CursorTracking::Entering
                    };
                    dispatch(hwnd, &state, |content, ctx| {
                        content.handle_cursor(ctx, pos, status)
                    });
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if let Some(state) = window_state(hwnd) {
                if state.hovering.replace(false) {
                    // The message has no position.
                    let pos = Point::new(-1.0, -1.0);
                    dispatch(hwnd, &state, |content, ctx| {
                        content.handle_cursor(ctx, pos, CursorTracking::Leaving)
                    });
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            if let Some(state) = window_state(hwnd) {
                // Unlike the other mouse messages, the lParam is in *screen*
                // coordinates - convert to client coordinates before use.
                let mut pt = get_mouse_pos(lparam);
                let _ = ScreenToClient(hwnd, &mut pt);
                let pos = to_points(hwnd, pt);

                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
                let dir = if msg == WM_MOUSEWHEEL {
                    Point::new(0.0, delta)
                } else {
                    // Positive to the right, where the others are to the left.
                    Point::new(-delta, 0.0)
                };
                dispatch(hwnd, &state, |content, ctx| {
                    content.handle_scroll(ctx, dir, pos)
                });
            }
            LRESULT(0)
        }
        WM_KEYDOWN | WM_KEYUP => {
            if let Some(state) = window_state(hwnd) {
                let key = translate_key(wparam.0 as i32);
                let action = if msg == WM_KEYDOWN {
                    KeyAction::Press
                } else {
                    KeyAction::Release
                };
                let key_info = KeyInfo {
                    key,
                    action,
                    modifiers: get_modifiers(),
                };

                dispatch(hwnd, &state, |content, ctx| {
                    content.handle_key(ctx, key_info)
                });
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(state) = window_state(hwnd) {
                // WM_CHAR delivers one UTF-16 code unit per message, so some
                // characters take two.
                let unit = wparam.0 as u16;
                let high = state.high_surrogate.take();
                let c = match unit {
                    0xD800..=0xDBFF => {
                        state.high_surrogate.set(Some(unit));
                        None
                    }
                    0xDC00..=0xDFFF => high
                        .and_then(|high| char::decode_utf16([high, unit]).next())
                        .and_then(Result::ok),
                    _ => char::from_u32(unit.into()),
                };
                if let Some(c) = c.filter(|&c| !c.is_control() || c == '\n' || c == '\t') {
                    let text_info = TextInfo {
                        codepoint: c,
                        modifiers: get_modifiers(),
                    };
                    dispatch(hwnd, &state, |content, ctx| {
                        content.handle_text(ctx, text_info)
                    });
                }
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == REDRAW_TIMER => {
            let _ = KillTimer(hwnd, REDRAW_TIMER);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_TIMER => {
            timer_proc(hwnd, msg, wparam.0, 0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Renders `state`'s content into its canvas and blits it to `hwnd`. Called
/// from `WM_PAINT`, before the real `BeginPaint`/`EndPaint` pair (which
/// exist mainly to satisfy Windows' internal update-region bookkeeping;
/// GDI drawing itself happens against a plain `GetDC`, mirroring how the
/// macOS backend draws against whatever `NSGraphicsContext` is current
/// rather than something tied to `drawRect:`'s parameter).
fn paint(hwnd: HWND, state: &WindowState) {
    unsafe {
        let mut rect = RECT::default();
        if GetClientRect(hwnd, &mut rect).is_err() {
            return;
        }
        let pixel_width = (rect.right - rect.left).max(0) as u32;
        let pixel_height = (rect.bottom - rect.top).max(0) as u32;
        if pixel_width == 0 || pixel_height == 0 {
            return;
        }

        let scale = window_scale(hwnd);
        let logical_size = Extent::new(pixel_width as f32 / scale, pixel_height as f32 / scale);
        state.size.set(logical_size);

        {
            let mut canvas_opt = state.canvas.borrow_mut();
            let needs_new = match &*canvas_opt {
                Some(c) => c.width() != pixel_width || c.height() != pixel_height,
                None => true,
            };
            if needs_new {
                *canvas_opt = Canvas::new(pixel_width, pixel_height);
            }
        }

        let mut canvas_opt = state.canvas.borrow_mut();
        let Some(ref mut canvas) = *canvas_opt else {
            return;
        };

        super::render_content(canvas, state.content.borrow().as_ref(), logical_size, scale);

        blit_to_window(hwnd, canvas, pixel_width, pixel_height);
    }
}

/// Blits `canvas` onto `hwnd`'s client area. Unlike the macOS backend's
/// blit (which maps a physical-pixel-resolution image onto a
/// logical-point-sized destination rect, since CoreGraphics separates the
/// two), Win32 GDI works in device pixels natively - `canvas`'s pixel
/// dimensions already match the client area exactly (see `paint` above),
/// so this is a plain 1:1 copy.
unsafe fn blit_to_window(hwnd: HWND, canvas: &Canvas, width: u32, height: u32) {
    let hdc = windows::Win32::Graphics::Gdi::GetDC(hwnd);
    if hdc.is_invalid() {
        return;
    }

    // tiny-skia stores premultiplied RGBA; GDI's `BI_RGB` DIB format is
    // BGRA (and bottom-up unless the height is negative) - swap R/B per
    // pixel into a scratch buffer rather than fight GDI's channel order.
    let src = canvas.pixmap().data();
    let mut bgra = vec![0u8; src.len()];
    for (chunk_in, chunk_out) in src
        .as_chunks::<4>()
        .0
        .iter()
        .zip(bgra.as_chunks_mut::<4>().0)
    {
        chunk_out[0] = chunk_in[2];
        chunk_out[1] = chunk_in[1];
        chunk_out[2] = chunk_in[0];
        chunk_out[3] = chunk_in[3];
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // Negative height = top-down DIB, matching our top-left origin
            // (and avoiding a manual row-flip to GDI's default bottom-up).
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    StretchDIBits(
        hdc,
        0,
        0,
        width as i32,
        height as i32,
        0,
        0,
        width as i32,
        height as i32,
        Some(bgra.as_ptr() as *const _),
        &bmi,
        DIB_RGB_COLORS,
        SRCCOPY,
    );

    windows::Win32::Graphics::Gdi::ReleaseDC(hwnd, hdc);
}

/// One registered [`App::schedule_timer`]/[`App::schedule_once`] callback,
/// keyed by the OS-assigned timer id `SetTimer` returns.
struct TimerEntry {
    callback: Box<dyn FnMut()>,
    repeats: bool,
}

thread_local! {
    static TIMER_CALLBACKS: RefCell<HashMap<usize, TimerEntry>> = RefCell::new(HashMap::new());
    // Tracks live windows and what should happen when the last one closes
    // (see `CloseBehavior`/`App::set_close_behavior`). `window_proc`'s
    // `WM_DESTROY` arm is a plain `extern "system" fn` with no `&WindowsApp`
    // reachable from it, so this state has to live somewhere
    // process/thread-global rather than on a struct - same reasoning as
    // `TIMER_CALLBACKS` above.
    static CURSOR: Cell<CursorType> = const { Cell::new(CursorType::Arrow) };
    static WINDOW_COUNT: Cell<u32> = const { Cell::new(0) };
    static QUIT_ON_LAST_WINDOW_CLOSED: Cell<bool> = const { Cell::new(true) };
}

/// `TIMERPROC` for every app-level timer (`hwnd = None` in `SetTimer`, so
/// Windows calls this directly via `DispatchMessage` rather than routing a
/// `WM_TIMER` through any particular window's `window_proc`). Also invoked
/// directly from `window_proc`'s own `WM_TIMER` arm as a fallback, in case
/// a future caller ever schedules a window-associated timer instead.
unsafe extern "system" fn timer_proc(_hwnd: HWND, _msg: u32, id: usize, _dwtime: u32) {
    let entry = TIMER_CALLBACKS.with(|cbs| cbs.borrow_mut().remove(&id));
    if let Some(mut entry) = entry {
        (entry.callback)();
        if entry.repeats {
            TIMER_CALLBACKS.with(|cbs| {
                cbs.borrow_mut().insert(id, entry);
            });
        } else {
            let _ = KillTimer(None, id);
        }
    }
}

/// A handle to a Windows-backed timer. See `Timer` in `host/mod.rs`, which
/// wraps this the same way it wraps the macOS `NSTimer`.
pub struct WindowsTimer {
    id: usize,
}

impl WindowsTimer {
    pub fn cancel(&self) {
        unsafe {
            let _ = KillTimer(None, self.id);
        }
        TIMER_CALLBACKS.with(|cbs| {
            cbs.borrow_mut().remove(&self.id);
        });
    }
}

impl Drop for WindowsTimer {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Windows application wrapper.
pub struct WindowsApp {}

impl WindowsApp {
    /// Creates a new Windows application.
    pub fn new() -> Option<Self> {
        unsafe {
            // Without this, Windows treats the process as DPI-unaware and
            // bitmap-stretches the whole window on HiDPI displays (blurry,
            // same failure mode the macOS backend had before it queried
            // `backingScaleFactor`) rather than letting us render at the
            // real pixel resolution ourselves.
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        Some(Self {})
    }

    /// Schedules `callback` to run on this thread's message loop: every
    /// `interval_secs` seconds if `repeats`, or once otherwise. Uses an
    /// `hwnd`-less (`SetTimer(None, ...)`) timer with an explicit
    /// `TIMERPROC`, so it fires via `DispatchMessage` independent of any
    /// particular window - mirroring the macOS backend's app-level
    /// `NSTimer`, which isn't tied to a window either.
    ///
    /// Win32 timers always repeat at the OS level; `KillTimer` from inside
    /// `timer_proc` after a non-repeating entry's one firing is what
    /// actually stops it (there's no "fire once" flag to pass to
    /// `SetTimer` itself).
    pub fn schedule_timer(
        &self,
        interval_secs: f64,
        repeats: bool,
        callback: impl FnMut() + 'static,
    ) -> WindowsTimer {
        let elapse_ms = ((interval_secs * 1000.0).round() as u32).max(1);
        // When hwnd is null, Win32 ignores the requested id and returns a
        // fresh one - that return value, not anything we pass in, is what
        // must be used to look the callback up and to `KillTimer` it later.
        let id = unsafe { SetTimer(None, 0, elapse_ms, Some(timer_proc)) };
        TIMER_CALLBACKS.with(|cbs| {
            cbs.borrow_mut().insert(
                id,
                TimerEntry {
                    callback: Box::new(callback),
                    repeats,
                },
            );
        });
        WindowsTimer { id }
    }

    /// Runs the application event loop.
    pub fn run(&self) {
        unsafe {
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).into() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    /// Stops the application.
    pub fn stop(&self) {
        unsafe {
            PostQuitMessage(0);
        }
    }

    /// See [`super::CloseBehavior`] and [`super::App::set_close_behavior`].
    ///
    /// Windows has no equivalent of macOS's Dock-icon reopen gesture, so
    /// only the "don't quit when the last window closes" half of
    /// `CloseBehavior::KeepRunning` is honored here; the `rebuild` closure
    /// is intentionally never called.
    pub fn set_close_behavior(&self, behavior: CloseBehavior) {
        let quit_on_last_window_closed = match behavior {
            CloseBehavior::QuitApp => true,
            CloseBehavior::KeepRunning(_) => false,
        };
        QUIT_ON_LAST_WINDOW_CLOSED.with(|q| q.set(quit_on_last_window_closed));
    }
}

/// Windows window wrapper.
pub struct WindowsWindow {
    hwnd: HWND,
    view: Option<View>,
}

/// Translates a style to window style flags.
fn window_style(style: WindowStyle) -> WINDOW_STYLE {
    if style.borderless {
        return WS_POPUP;
    }
    let mut flags = WS_CAPTION;
    if style.closable || style.miniaturizable {
        // All buttons depend on it. The close button can be grayed out.
        flags |= WS_SYSMENU;
    }
    if style.miniaturizable {
        flags |= WS_MINIMIZEBOX;
    }
    if style.resizable {
        flags |= WS_THICKFRAME | WS_MAXIMIZEBOX;
    }
    flags
}

impl WindowsWindow {
    /// Creates a new Windows window. `size` is that of the content, without
    /// the title bar and the borders.
    pub fn new(title: &str, size: Extent) -> Option<Self> {
        Self::new_with_style(title, size, WindowStyle::default())
    }

    /// Creates a new Windows window with the given style, see [`Self::new`].
    pub fn new_with_style(title: &str, size: Extent, style: WindowStyle) -> Option<Self> {
        unsafe {
            let instance = GetModuleHandleW(None).ok()?;

            let class_name = w!("MKGraphicWindow");

            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: class_name,
                hCursor: LoadCursorW(None, IDC_ARROW).ok()?,
                ..Default::default()
            };

            RegisterClassW(&wc);

            // Convert title to wide string
            let title_wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();

            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class_name,
                PCWSTR(title_wide.as_ptr()),
                window_style(style),
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                None,
                None,
                instance,
                None,
            );
            if hwnd.0 == 0 {
                return None;
            }

            if !style.closable && !style.borderless {
                let menu = GetSystemMenu(hwnd, false);
                let _ = EnableMenuItem(menu, SC_CLOSE, MF_BYCOMMAND | MF_GRAYED);
            }

            let state = Rc::new(WindowState {
                size: Cell::new(size),
                ..Default::default()
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(state) as isize);
            WINDOW_COUNT.with(|count| count.set(count.get() + 1));

            let this = Self {
                hwnd,
                view: Some(View::new(size)),
            };
            // Only now it is known what scale the window has.
            this.set_size(size);
            Some(this)
        }
    }

    /// Shows the window.
    pub fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = UpdateWindow(self.hwnd);
        }
    }

    /// Returns whether the window is shown.
    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }

    /// Returns the size of the window's content, in points.
    pub fn size(&self) -> Extent {
        unsafe { window_state(self.hwnd) }.map_or(Extent::default(), |state| state.size.get())
    }

    /// Sets the size of the window's content, in points.
    pub fn set_size(&self, size: Extent) {
        let (width, height) = outer_size(self.hwnd, size);
        unsafe {
            let flags = SWP_NOZORDER | SWP_NOMOVE | SWP_NOACTIVATE;
            let _ = SetWindowPos(self.hwnd, None, 0, 0, width, height, flags);
        }
    }

    /// Sets the smallest and the largest size, in points, that the content can
    /// be resized to.
    pub fn set_size_limits(&self, min: Option<Extent>, max: Option<Extent>) {
        if let Some(state) = unsafe { window_state(self.hwnd) } {
            let (old_min, old_max) = state.size_limits.get();
            state.size_limits.set((min.or(old_min), max.or(old_max)));
        }
    }

    /// Moves the top left corner of the window to `position`, in points, or
    /// centers the window on its screen.
    pub fn set_position(&self, position: WindowPosition) {
        let center = WindowPosition::center();
        let scale = window_scale(self.hwnd);
        unsafe {
            let (x, y) = if (position.x, position.y) == (center.x, center.y) {
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let mut rect = RECT::default();
                let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                if !GetMonitorInfoW(monitor, &mut info).as_bool()
                    || GetWindowRect(self.hwnd, &mut rect).is_err()
                {
                    return;
                }
                // Without the taskbar.
                let work = info.rcWork;
                let free_x = (work.right - work.left) - (rect.right - rect.left);
                let free_y = (work.bottom - work.top) - (rect.bottom - rect.top);
                (work.left + free_x.max(0) / 2, work.top + free_y.max(0) / 2)
            } else {
                (
                    (position.x as f32 * scale).round() as i32,
                    (position.y as f32 * scale).round() as i32,
                )
            };
            let flags = SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE;
            let _ = SetWindowPos(self.hwnd, None, x, y, 0, 0, flags);
        }
    }

    /// Calls `callback` whenever this window gets the keyboard input.
    pub fn on_focus(&self, callback: impl Fn() + 'static) {
        if let Some(state) = unsafe { window_state(self.hwnd) } {
            *state.on_focus.borrow_mut() = Some(Rc::new(callback));
        }
    }

    /// Returns a reference to the view.
    pub fn view(&self) -> Option<&View> {
        self.view.as_ref()
    }

    /// Returns a mutable reference to the view.
    pub fn view_mut(&mut self) -> Option<&mut View> {
        self.view.as_mut()
    }

    /// Sets the window title.
    pub fn set_title(&self, title: &str) {
        let title_wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                self.hwnd,
                PCWSTR(title_wide.as_ptr()),
            );
        }
    }

    /// Sets the window content.
    pub fn set_content(&self, content: ElementPtr) {
        if let Some(state) = unsafe { window_state(self.hwnd) } {
            *state.content.borrow_mut() = Some(content);
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    /// Hides the window.
    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, windows::Win32::UI::WindowsAndMessaging::SW_HIDE);
        }
    }

    /// Closes the window.
    pub fn close(&self) {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(self.hwnd);
        }
    }

    /// Triggers a redraw.
    pub fn refresh(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    /// Returns the raw `HWND`, for embedding externally-managed native
    /// content into this window instead of using mkgraphic's own element
    /// tree for it - the Windows equivalent of `MacOSWindow::native_window_handle`.
    pub fn native_window_handle(&self) -> *mut std::ffi::c_void {
        self.hwnd.0 as *mut std::ffi::c_void
    }

    /// Returns the window handle.
    pub fn handle(&self) -> HWND {
        self.hwnd
    }
}

/// The clipboard, open for the current thread until this is dropped.
struct OpenedClipboard;

impl OpenedClipboard {
    fn open() -> Option<Self> {
        unsafe { OpenClipboard(None) }.ok().map(|()| Self)
    }
}

impl Drop for OpenedClipboard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

/// Reads the clipboard's plain text, see [`super::get_clipboard`].
pub fn get_clipboard() -> String {
    let Some(_clipboard) = OpenedClipboard::open() else {
        return String::new();
    };
    unsafe {
        let Ok(handle) = GetClipboardData(CF_UNICODETEXT.0.into()) else {
            return String::new();
        };
        let memory = HGLOBAL(handle.0 as *mut _);
        let data = GlobalLock(memory) as *const u16;
        if data.is_null() {
            return String::new();
        }
        // The text ends with a zero, which some programs leave out.
        let capacity = GlobalSize(memory) / size_of::<u16>();
        let data = std::slice::from_raw_parts(data, capacity);
        let len = data.iter().position(|&c| c == 0).unwrap_or(capacity);
        let text = String::from_utf16_lossy(&data[..len]);
        let _ = GlobalUnlock(memory);
        text
    }
}

/// Replaces the contents of the clipboard, see [`super::set_clipboard`].
pub fn set_clipboard(text: &str) {
    let text: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let Some(_clipboard) = OpenedClipboard::open() else {
        return;
    };
    unsafe {
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, text.len() * size_of::<u16>()) else {
            return;
        };
        let data = GlobalLock(memory) as *mut u16;
        if !data.is_null() {
            std::ptr::copy_nonoverlapping(text.as_ptr(), data, text.len());
            let _ = GlobalUnlock(memory);
            // From here on the memory belongs to the system.
            if EmptyClipboard().is_ok()
                && SetClipboardData(CF_UNICODETEXT.0.into(), HANDLE(memory.0 as isize)).is_ok()
            {
                return;
            }
        }
        let _ = GlobalFree(memory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::button::{button, ToggleButton};
    use crate::element::share;
    use crate::element::text_box::TextBox;
    use std::sync::Arc;
    use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

    const SIZE: Extent = Extent { x: 300.0, y: 150.0 };

    #[test]
    fn a_window_has_the_size_and_position_asked_for() {
        let style = WindowStyle {
            miniaturizable: false,
            ..Default::default()
        };
        let window = WindowsWindow::new_with_style("Test", SIZE, style).unwrap();
        let mut rect = RECT::default();
        unsafe { GetClientRect(window.hwnd, &mut rect) }.unwrap();
        let scale = window_scale(window.hwnd);
        assert_eq!(rect.right, (SIZE.x * scale).round() as i32);
        assert_eq!(window.size(), SIZE);

        window.set_position(WindowPosition::new(30, 40));
        unsafe { GetWindowRect(window.hwnd, &mut rect) }.unwrap();
        assert_eq!(rect.left, (30.0 * scale).round() as i32);
        window.close();
    }

    #[test]
    fn mouse_and_text_reach_the_content() {
        let window = WindowsWindow::new("Test", SIZE).unwrap();
        let send = |msg, wparam: u32, x: u16, y: u16| unsafe {
            let position = LPARAM(isize::from(y as i16) << 16 | x as isize);
            SendMessageW(window.hwnd, msg, WPARAM(wparam as usize), position);
        };

        let button = Arc::new(ToggleButton::new("On"));
        window.set_content(button.clone());
        send(WM_LBUTTONDOWN, MK_LBUTTON.0, 5, 5);
        send(WM_LBUTTONUP, 0, 5, 5);
        assert!(button.value());

        let text = Arc::new(TextBox::new());
        window.set_content(text.clone());
        send(WM_LBUTTONDOWN, MK_LBUTTON.0, 5, 5);
        send(WM_LBUTTONUP, 0, 5, 5);
        for unit in "a🎵".encode_utf16() {
            send(WM_CHAR, unit.into(), 0, 0);
        }
        assert_eq!(text.get_text(), "a🎵");
        window.close();
    }

    #[test]
    fn an_element_may_close_its_window() {
        let window = WindowsWindow::new("Test", SIZE).unwrap();
        let hwnd = window.hwnd;
        window.set_content(share(button("Close").on_click(move || unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
        })));
        for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            unsafe { SendMessageW(hwnd, msg, WPARAM(0), LPARAM(5 << 16 | 5)) };
        }
        assert!(unsafe { window_state(hwnd) }.is_none());
    }
}
