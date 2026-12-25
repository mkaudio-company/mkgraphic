//! Tooltip element.

use super::context::{BasicContext, Context};
use super::{share, Element, ElementPtr, ViewLimits, ViewStretch};
use crate::support::color::Color;
use crate::support::point::Point;
use crate::support::rect::Rect;
use crate::support::text::text_width;
use crate::support::theme::get_theme;
use crate::view::{CursorTracking, KeyInfo, MouseButton, TextInfo};
use std::any::Any;
use std::sync::RwLock;
use std::time::{Duration, Instant};

/// Draws a tooltip for the given cursor position, moved as far as needed to
/// lie within the view.
fn draw_tooltip(ctx: &Context, text: &str, cursor: Point, look: &Look) {
    if text.is_empty() {
        return;
    }
    let width = text_width(None, look.font_size, text) + look.padding * 2.0;
    let height = look.font_size + look.padding * 2.0;
    let view = ctx.view_bounds();

    let left = (cursor.x + 10.0).min(view.right - width).max(view.left);
    let mut top = cursor.y + 20.0;
    if top + height > view.bottom {
        // Above the cursor, rather than under it.
        top = (cursor.y - height - 6.0).max(view.top);
    }
    let bounds = Rect::new(left, top, left + width, top + height);
    let mut canvas = ctx.canvas.borrow_mut();
    canvas.save();

    // Shadow
    canvas.fill_style(Color::new(0.0, 0.0, 0.0, 0.3));
    canvas.fill_round_rect(bounds.translate(2.0, 2.0), look.corner_radius);

    // Background
    canvas.fill_style(look.background_color);
    canvas.fill_round_rect(bounds, look.corner_radius);

    // Text
    canvas.fill_style(look.text_color);
    canvas.font(get_theme().label_font);
    canvas.font_size(look.font_size);
    let y = bounds.center().y + look.font_size * 0.35;
    canvas.fill_text(text, Point::new(bounds.left + look.padding, y));
    canvas.restore();
}

/// How a tooltip is drawn.
struct Look {
    background_color: Color,
    text_color: Color,
    font_size: f32,
    padding: f32,
    corner_radius: f32,
}

impl Look {
    fn new() -> Self {
        let theme = get_theme();
        Self {
            background_color: theme.tooltip_color,
            text_color: theme.tooltip_text_color,
            font_size: theme.tooltip_font_size,
            padding: 6.0,
            corner_radius: 4.0,
        }
    }
}

/// Whether a tooltip is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Hidden,
    /// The cursor is over the content. Shown from the given time on.
    Due(Instant),
    Shown,
    /// Hidden by a click, until the cursor has left the content.
    Dismissed,
}

/// A tooltip wrapper element.
///
/// Shows its text next to the cursor, on top of everything else, once the
/// cursor has been over the content for a while.
pub struct Tooltip {
    content: Option<ElementPtr>,
    tooltip_text: String,
    state: RwLock<State>,
    position: RwLock<Point>,
    look: Look,
    delay_ms: u32,
}

impl Tooltip {
    /// Creates a new tooltip wrapper.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            content: None,
            tooltip_text: text.into(),
            state: RwLock::new(State::Hidden),
            position: RwLock::new(Point::zero()),
            look: Look::new(),
            delay_ms: 500,
        }
    }

    /// Sets the wrapped content.
    pub fn content<E: Element + 'static>(mut self, content: E) -> Self {
        self.content = Some(share(content));
        self
    }

    /// Sets the tooltip text.
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.tooltip_text = text.into();
        self
    }

    /// Sets the background color.
    pub fn background_color(mut self, color: Color) -> Self {
        self.look.background_color = color;
        self
    }

    /// Sets the text color.
    pub fn text_color(mut self, color: Color) -> Self {
        self.look.text_color = color;
        self
    }

    /// Sets how long the cursor has to be over the content before the tooltip
    /// appears, in milliseconds.
    pub fn delay(mut self, ms: u32) -> Self {
        self.delay_ms = ms;
        self
    }

    /// Shows the tooltip.
    pub fn show(&self, position: Point) {
        *self.position.write().unwrap() = position;
        *self.state.write().unwrap() = State::Shown;
    }

    /// Hides the tooltip.
    pub fn hide(&self) {
        *self.state.write().unwrap() = State::Hidden;
    }

    /// Returns whether the tooltip is visible.
    pub fn is_visible(&self) -> bool {
        match *self.state.read().unwrap() {
            State::Hidden | State::Dismissed => false,
            State::Due(time) => Instant::now() >= time,
            State::Shown => true,
        }
    }
}

impl Element for Tooltip {
    fn limits(&self, ctx: &BasicContext) -> ViewLimits {
        self.content
            .as_ref()
            .map_or(ViewLimits::full(), |content| content.limits(ctx))
    }

    fn stretch(&self) -> ViewStretch {
        self.content
            .as_ref()
            .map_or(ViewStretch::default(), |content| content.stretch())
    }

    fn draw(&self, ctx: &Context) {
        if let Some(ref content) = self.content {
            content.draw(ctx);
        }
    }

    fn draw_overlay(&self, ctx: &Context) {
        if let Some(ref content) = self.content {
            content.draw_overlay(ctx);
        }
        if self.is_visible() {
            let position = *self.position.read().unwrap();
            draw_tooltip(ctx, &self.tooltip_text, position, &self.look);
        }
    }

    fn hit_test(&self, ctx: &Context, p: Point, leaf: bool, control: bool) -> Option<&dyn Element> {
        self.content
            .as_ref()
            .and_then(|content| content.hit_test(ctx, p, leaf, control))
            // Content such as a label is not hit by itself.
            .or_else(|| ctx.bounds.contains(p).then_some(self as &dyn Element))
    }

    fn wants_control(&self) -> bool {
        self.content
            .as_ref()
            .is_some_and(|content| content.wants_control())
    }

    fn wants_focus(&self) -> bool {
        self.content
            .as_ref()
            .is_some_and(|content| content.wants_focus())
    }

    fn clear_focus(&self) {
        if let Some(ref content) = self.content {
            content.clear_focus();
        }
    }

    fn handle_click(&self, ctx: &Context, btn: MouseButton) -> bool {
        *self.state.write().unwrap() = State::Dismissed;
        self.content
            .as_ref()
            .is_some_and(|content| content.handle_click(ctx, btn))
    }

    fn handle_drag(&self, ctx: &Context, btn: MouseButton) {
        if let Some(ref content) = self.content {
            content.handle_drag(ctx, btn);
        }
    }

    fn handle_key(&self, ctx: &Context, k: KeyInfo) -> bool {
        self.content
            .as_ref()
            .is_some_and(|content| content.handle_key(ctx, k))
    }

    fn handle_text(&self, ctx: &Context, info: TextInfo) -> bool {
        self.content
            .as_ref()
            .is_some_and(|content| content.handle_text(ctx, info))
    }

    fn handle_scroll(&self, ctx: &Context, dir: Point, p: Point) -> bool {
        self.content
            .as_ref()
            .is_some_and(|content| content.handle_scroll(ctx, dir, p))
    }

    fn handle_cursor(&self, ctx: &Context, p: Point, status: CursorTracking) -> bool {
        let was_visible = self.is_visible();
        if status == CursorTracking::Leaving {
            self.hide();
        } else {
            let mut state = self.state.write().unwrap();
            if *state == State::Hidden {
                let delay = Duration::from_millis(self.delay_ms.into());
                *state = State::Due(Instant::now() + delay);
                ctx.view.request_redraw_after(delay);
            }
            // The tooltip follows the cursor until it appears, then stays.
            if !was_visible {
                *self.position.write().unwrap() = p;
            }
        }
        let content_changed = self
            .content
            .as_ref()
            .is_some_and(|content| content.handle_cursor(ctx, p, status));
        content_changed || self.is_visible() != was_visible
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Creates a standalone tooltip element (for overlay rendering).
pub struct TooltipOverlay {
    text: RwLock<String>,
    visible: RwLock<bool>,
    position: RwLock<Point>,
    look: Look,
}

impl TooltipOverlay {
    /// Creates a new tooltip overlay.
    pub fn new() -> Self {
        Self {
            text: RwLock::new(String::new()),
            visible: RwLock::new(false),
            position: RwLock::new(Point::zero()),
            look: Look::new(),
        }
    }

    /// Shows the tooltip with text at position.
    pub fn show(&self, text: impl Into<String>, position: Point) {
        *self.text.write().unwrap() = text.into();
        *self.position.write().unwrap() = position;
        *self.visible.write().unwrap() = true;
    }

    /// Hides the tooltip.
    pub fn hide(&self) {
        *self.visible.write().unwrap() = false;
    }

    /// Returns whether visible.
    pub fn is_visible(&self) -> bool {
        *self.visible.read().unwrap()
    }
}

impl Default for TooltipOverlay {
    fn default() -> Self {
        Self::new()
    }
}

impl Element for TooltipOverlay {
    fn limits(&self, _ctx: &BasicContext) -> ViewLimits {
        ViewLimits::fixed(0.0, 0.0)
    }

    fn stretch(&self) -> ViewStretch {
        ViewStretch::new(0.0, 0.0)
    }

    fn draw(&self, ctx: &Context) {
        if self.is_visible() {
            let position = *self.position.read().unwrap();
            draw_tooltip(ctx, &self.text.read().unwrap(), position, &self.look);
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Creates a tooltip wrapper.
pub fn tooltip(text: impl Into<String>) -> Tooltip {
    Tooltip::new(text)
}

/// Creates a tooltip overlay.
pub fn tooltip_overlay() -> TooltipOverlay {
    TooltipOverlay::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::label::label;
    use crate::support::canvas::Canvas;
    use crate::support::point::Extent;
    use crate::view::View;
    use std::cell::RefCell;

    #[test]
    fn appears_after_the_delay_and_goes_when_the_cursor_leaves() {
        let view = View::new(Extent::new(200.0, 100.0));
        let canvas = RefCell::new(Canvas::new(200, 100).unwrap());
        let ctx = Context::new(&view, &canvas, Rect::new(0.0, 0.0, 50.0, 20.0));
        let tip = tooltip("Hello").content(label("x")).delay(30);
        let p = Point::new(5.0, 5.0);

        assert!(tip.hit_test(&ctx, p, false, false).is_some());
        assert!(!tip.handle_cursor(&ctx, p, CursorTracking::Entering));
        assert!(!tip.is_visible());
        assert_eq!(
            view.take_redraw_request(),
            Some(Duration::from_millis(30)),
            "the tooltip has to be drawn once it is due"
        );

        std::thread::sleep(Duration::from_millis(40));
        assert!(tip.is_visible());
        tip.draw(&ctx);
        let drawn = |canvas: &RefCell<Canvas>| {
            let canvas = canvas.borrow();
            canvas.pixmap().pixel(20, 32).unwrap().alpha() > 0
        };
        assert!(!drawn(&canvas), "drawn below later siblings");
        tip.draw_overlay(&ctx);
        assert!(drawn(&canvas));

        assert!(tip.handle_cursor(&ctx, p, CursorTracking::Leaving));
        assert!(!tip.is_visible());
    }
}
