//! Proxy elements that wrap and delegate to a subject element.
//!
//! Proxies are elements that encapsulate another element (the "subject")
//! and delegate most operations to it, while potentially augmenting or
//! overriding certain behaviors.

use super::context::{BasicContext, Context};
use super::{Element, ElementPtr, ViewLimits, ViewStretch};

/// Implements the methods of [`Element`] that take `&self` by forwarding them
/// to `self.subject`, except for `limits` and `stretch`.
///
/// `bounds` is a function from `&Self` and the wrapper's [`Context`] to the
/// bounds of the subject, if they differ from those of the wrapper.
macro_rules! forward_to_subject {
    ($(bounds = $bounds:expr)?) => {
        fn span(&self) -> u32 {
            self.subject.span()
        }

        fn hit_test(
            &self,
            ctx: &Context,
            p: $crate::support::point::Point,
            leaf: bool,
            control: bool,
        ) -> Option<&dyn Element> {
            // The subject decides on its own whether it is hit, since a popup
            // may extend beyond its bounds.
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.hit_test(ctx, p, leaf, control)
        }

        fn draw(&self, ctx: &Context) {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.draw(ctx);
        }

        fn draw_overlay(&self, ctx: &Context) {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.draw_overlay(ctx);
        }

        fn refresh(&self, ctx: &Context, outward: i32) {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.refresh(ctx, outward);
        }

        fn wants_control(&self) -> bool {
            self.subject.wants_control()
        }

        fn handle_click(&self, ctx: &Context, btn: $crate::view::MouseButton) -> bool {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.handle_click(ctx, btn)
        }

        fn handle_drag(&self, ctx: &Context, btn: $crate::view::MouseButton) {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.handle_drag(ctx, btn);
        }

        fn handle_key(&self, ctx: &Context, k: $crate::view::KeyInfo) -> bool {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.handle_key(ctx, k)
        }

        fn handle_text(&self, ctx: &Context, info: $crate::view::TextInfo) -> bool {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.handle_text(ctx, info)
        }

        fn handle_scroll(
            &self,
            ctx: &Context,
            dir: $crate::support::point::Point,
            p: $crate::support::point::Point,
        ) -> bool {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.handle_scroll(ctx, dir, p)
        }

        fn handle_cursor(
            &self,
            ctx: &Context,
            p: $crate::support::point::Point,
            status: $crate::view::CursorTracking,
        ) -> bool {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.handle_cursor(ctx, p, status)
        }

        fn is_enabled(&self) -> bool {
            self.subject.is_enabled()
        }

        fn wants_focus(&self) -> bool {
            self.subject.wants_focus()
        }

        fn focus(&self) -> Option<&dyn Element> {
            self.subject.focus()
        }

        fn clear_focus(&self) {
            self.subject.clear_focus();
        }

        fn as_any(&self) -> &dyn std::any::Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    };
}

/// Like [`forward_to_subject`], for the methods that take `&mut self`.
macro_rules! forward_to_subject_mut {
    ($(bounds = $bounds:expr)?) => {
        fn layout(&mut self, ctx: &Context) {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.layout(ctx);
        }

        fn click(&mut self, ctx: &Context, btn: $crate::view::MouseButton) -> bool {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.click(ctx, btn)
        }

        fn drag(&mut self, ctx: &Context, btn: $crate::view::MouseButton) {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.drag(ctx, btn);
        }

        fn key(&mut self, ctx: &Context, k: $crate::view::KeyInfo) -> bool {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.key(ctx, k)
        }

        fn text(&mut self, ctx: &Context, info: $crate::view::TextInfo) -> bool {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.text(ctx, info)
        }

        fn cursor(
            &mut self,
            ctx: &Context,
            p: $crate::support::point::Point,
            status: $crate::view::CursorTracking,
        ) -> bool {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.cursor(ctx, p, status)
        }

        fn scroll(
            &mut self,
            ctx: &Context,
            dir: $crate::support::point::Point,
            p: $crate::support::point::Point,
        ) -> bool {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.scroll(ctx, dir, p)
        }

        fn enable(&mut self, state: bool) {
            self.subject.enable(state);
        }

        fn begin_focus(&mut self, req: $crate::element::FocusRequest) {
            self.subject.begin_focus(req);
        }

        fn end_focus(&mut self) -> bool {
            self.subject.end_focus()
        }

        fn focus_mut(&mut self) -> Option<&mut dyn Element> {
            self.subject.focus_mut()
        }

        fn track_drop(
            &mut self,
            ctx: &Context,
            info: &$crate::view::DropInfo,
            status: $crate::view::CursorTracking,
        ) {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.track_drop(ctx, info, status);
        }

        fn drop(&mut self, ctx: &Context, info: &$crate::view::DropInfo) -> bool {
            $(let ctx = &ctx.with_bounds($bounds(self, ctx));)?
            self.subject.drop(ctx, info)
        }
    };
}

pub(super) use {forward_to_subject, forward_to_subject_mut};

/// Base trait for proxy elements.
pub trait ProxyBase: Element {
    /// Returns a reference to the subject element.
    fn subject(&self) -> &dyn Element;

    /// Returns a mutable reference to the subject element.
    fn subject_mut(&mut self) -> &mut dyn Element;

    /// Prepares the context for the subject (e.g., adjusts bounds).
    fn prepare_subject(&self, ctx: &mut Context) {}

    /// Restores the context after subject operations.
    fn restore_subject(&self, ctx: &mut Context) {}
}

/// A generic proxy that wraps any element.
pub struct Proxy<S: Element> {
    subject: S,
}

impl<S: Element> Proxy<S> {
    /// Creates a new proxy wrapping the given subject.
    pub fn new(subject: S) -> Self {
        Self { subject }
    }

    /// Returns a reference to the actual subject type.
    pub fn actual_subject(&self) -> &S {
        &self.subject
    }

    /// Returns a mutable reference to the actual subject type.
    pub fn actual_subject_mut(&mut self) -> &mut S {
        &mut self.subject
    }
}

impl<S: Element + 'static> ProxyBase for Proxy<S> {
    fn subject(&self) -> &dyn Element {
        &self.subject
    }

    fn subject_mut(&mut self) -> &mut dyn Element {
        &mut self.subject
    }
}

impl<S: Element + 'static> Element for Proxy<S> {
    fn limits(&self, ctx: &BasicContext) -> ViewLimits {
        self.subject.limits(ctx)
    }

    fn stretch(&self) -> ViewStretch {
        self.subject.stretch()
    }

    forward_to_subject!();
    forward_to_subject_mut!();
}

/// A proxy that holds an element pointer (Arc).
///
/// Since the pointer is shared, only events that elements handle through
/// `&self` reach the subject.
pub struct RefProxy {
    subject: ElementPtr,
}

impl RefProxy {
    /// Creates a new ref proxy.
    pub fn new(subject: ElementPtr) -> Self {
        Self { subject }
    }

    /// Returns the element pointer.
    pub fn ptr(&self) -> &ElementPtr {
        &self.subject
    }
}

impl Element for RefProxy {
    fn limits(&self, ctx: &BasicContext) -> ViewLimits {
        self.subject.limits(ctx)
    }

    fn stretch(&self) -> ViewStretch {
        self.subject.stretch()
    }

    forward_to_subject!();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::align::{align_center_middle, align_right};
    use crate::element::margin::margin;
    use crate::element::size::{fixed_size, max_size, min_size, no_stretch};
    use crate::support::canvas::Canvas;
    use crate::support::point::{Extent, Point};
    use crate::support::rect::Rect;
    use crate::view::{CursorTracking, KeyCode, KeyInfo, View};
    use std::any::Any;
    use std::cell::RefCell;

    /// A 40x20 element that records the bounds it gets events with.
    #[derive(Default)]
    struct Probe {
        bounds: Vec<Rect>,
    }

    impl Element for Probe {
        fn limits(&self, _ctx: &BasicContext) -> ViewLimits {
            ViewLimits::fixed(40.0, 20.0)
        }

        fn stretch(&self) -> ViewStretch {
            ViewStretch::new(0.0, 0.0)
        }

        fn span(&self) -> u32 {
            3
        }

        fn cursor(&mut self, ctx: &Context, _p: Point, _status: CursorTracking) -> bool {
            self.bounds.push(ctx.bounds);
            true
        }

        fn scroll(&mut self, ctx: &Context, _dir: Point, _p: Point) -> bool {
            self.bounds.push(ctx.bounds);
            true
        }

        fn key(&mut self, ctx: &Context, _k: KeyInfo) -> bool {
            self.bounds.push(ctx.bounds);
            true
        }

        fn focus_mut(&mut self) -> Option<&mut dyn Element> {
            Some(self)
        }

        fn as_any(&self) -> &dyn Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    /// Sends events to a wrapped [`Probe`] in a view of 100x100, and checks
    /// that all of them arrive with the same, expected bounds.
    fn check(mut element: impl Element, expected: Rect) {
        let view = View::new(Extent::new(100.0, 100.0));
        let canvas = RefCell::new(Canvas::new(100, 100).unwrap());
        let ctx = Context::new(&view, &canvas, Rect::new(0.0, 0.0, 100.0, 100.0));

        let origin = Point::new(0.0, 0.0);
        assert!(element.cursor(&ctx, origin, CursorTracking::Hovering));
        assert!(element.scroll(&ctx, origin, origin));
        let key = KeyInfo {
            key: KeyCode::A,
            action: crate::view::KeyAction::Press,
            modifiers: 0,
        };
        assert!(element.key(&ctx, key));
        assert_eq!(element.span(), 3);

        let probe = element.focus_mut().expect("focus is forwarded");
        let probe = probe.as_any().downcast_ref::<Probe>().unwrap();
        assert_eq!(probe.bounds, vec![expected; 3]);
    }

    #[test]
    fn wrappers_forward_events_with_the_bounds_of_the_subject() {
        let all = Rect::new(0.0, 0.0, 100.0, 100.0);
        let probe = Probe::default;
        check(Proxy::new(probe()), all);
        check(fixed_size(10.0, 10.0, probe()), all);
        check(min_size(10.0, 10.0, probe()), all);
        check(max_size(10.0, 10.0, probe()), all);
        check(no_stretch(probe()), all);
        check(margin(5.0, probe()), Rect::new(5.0, 5.0, 95.0, 95.0));
        check(align_right(probe()), Rect::new(60.0, 0.0, 100.0, 100.0));
        check(
            align_center_middle(probe()),
            Rect::new(30.0, 40.0, 70.0, 60.0),
        );
    }

    #[test]
    fn size_constraints_keep_limits_and_stretch_consistent() {
        let view = View::new(Extent::new(100.0, 100.0));
        let canvas = RefCell::new(Canvas::new(100, 100).unwrap());
        let ctx = BasicContext::new(&view, &canvas);

        let limits = min_size(50.0, 10.0, Probe::default()).limits(&ctx);
        assert_eq!(limits, ViewLimits::fixed(50.0, 20.0));
        let limits = max_size(30.0, 50.0, Probe::default()).limits(&ctx);
        assert_eq!(limits, ViewLimits::fixed(30.0, 20.0));

        let none = ViewStretch::new(0.0, 0.0);
        assert_eq!(min_size(1.0, 1.0, Probe::default()).stretch(), none);
        assert_eq!(max_size(1.0, 1.0, Probe::default()).stretch(), none);
        assert_eq!(fixed_size(1.0, 1.0, Probe::default()).stretch(), none);
        assert_eq!(
            align_right(Probe::default()).stretch(),
            ViewStretch::new(1.0, 0.0),
            "aligning needs room along its axis only"
        );
    }
}
