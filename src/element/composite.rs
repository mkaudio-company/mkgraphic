//! Composite elements that contain multiple child elements.

use super::context::{BasicContext, Context};
use super::{Element, ElementPtr, FocusRequest, ViewLimits};
use crate::support::point::Point;
use crate::support::rect::{intersects, Rect};
use crate::view::{CursorTracking, KeyInfo, MouseButton, TextInfo};
use std::any::Any;
use std::collections::HashSet;
use std::sync::RwLock;

/// Storage trait for accessing elements by index.
pub trait Storage {
    /// Returns the number of elements.
    fn len(&self) -> usize;

    /// Returns true if empty.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns the element at the given index.
    fn at(&self, index: usize) -> Option<&dyn Element>;

    /// Returns a mutable reference to the element at the given index, or `None`
    /// if there is none or if other pointers to the element exist.
    fn at_mut(&mut self, index: usize) -> Option<&mut dyn Element>;
}

/// Hit information for composite elements.
#[derive(Debug, Clone)]
pub struct HitInfo {
    pub element_index: Option<usize>,
    pub leaf_element: bool,
    pub bounds: Rect,
}

impl Default for HitInfo {
    fn default() -> Self {
        Self {
            element_index: None,
            leaf_element: false,
            bounds: Rect::zero(),
        }
    }
}

/// Base trait for composite elements.
pub trait CompositeBase: Element + Storage {
    /// Returns the bounds of the element at the given index.
    fn bounds_of(&self, ctx: &Context, index: usize) -> Rect;

    /// Returns true if indices should be processed in reverse order.
    fn reverse_index(&self) -> bool {
        false
    }

    /// Performs hit testing on child elements.
    fn hit_element(&self, ctx: &Context, p: Point, control: bool) -> HitInfo {
        let mut info = HitInfo::default();

        let indices: Box<dyn Iterator<Item = usize>> = if self.reverse_index() {
            Box::new((0..self.len()).rev())
        } else {
            Box::new(0..self.len())
        };

        for i in indices {
            if let Some(element) = self.at(i) {
                let bounds = self.bounds_of(ctx, i);
                if bounds.contains(p) {
                    info.element_index = Some(i);
                    info.bounds = bounds;
                    let ctx = ctx.with_bounds(bounds);
                    info.leaf_element = element.hit_test(&ctx, p, true, control).is_some();
                    if !control || element.wants_control() {
                        break;
                    }
                }
            }
        }

        info
    }

    /// Calls a function for each visible element.
    fn for_each_visible<F>(&self, ctx: &Context, reverse: bool, mut f: F)
    where
        F: FnMut(&dyn Element, usize, Rect) -> bool,
    {
        let indices: Box<dyn Iterator<Item = usize>> = if reverse {
            Box::new((0..self.len()).rev())
        } else {
            Box::new(0..self.len())
        };

        for i in indices {
            if let Some(element) = self.at(i) {
                let bounds = self.bounds_of(ctx, i);
                // Check if bounds intersect with view bounds
                if intersects(&bounds, &ctx.bounds) && !f(element, i, bounds) {
                    break;
                }
            }
        }
    }
}

/// A basic composite element using a vector of element pointers.
pub struct Composite {
    children: Vec<ElementPtr>,
    focus_index: Option<usize>,
    saved_focus: Option<usize>,
    click_tracking: Option<usize>,
    cursor_tracking: Option<usize>,
    cursor_hovering: HashSet<usize>,
    enabled: bool,
    cached_bounds: Vec<Rect>,
}

impl Composite {
    /// Creates a new empty composite.
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
            focus_index: None,
            saved_focus: None,
            click_tracking: None,
            cursor_tracking: None,
            cursor_hovering: HashSet::new(),
            enabled: true,
            cached_bounds: Vec::new(),
        }
    }

    /// Creates a composite from a vector of elements.
    pub fn from_vec(children: Vec<ElementPtr>) -> Self {
        let len = children.len();
        Self {
            children,
            focus_index: None,
            saved_focus: None,
            click_tracking: None,
            cursor_tracking: None,
            cursor_hovering: HashSet::new(),
            enabled: true,
            cached_bounds: vec![Rect::zero(); len],
        }
    }

    /// Adds an element to the composite.
    pub fn push(&mut self, element: ElementPtr) {
        self.children.push(element);
        self.cached_bounds.push(Rect::zero());
    }

    /// Sets the bounds that the element at the given index is drawn in.
    ///
    /// Elements have empty bounds until this is called.
    pub fn set_bounds(&mut self, index: usize, bounds: Rect) {
        if let Some(slot) = self.cached_bounds.get_mut(index) {
            *slot = bounds;
        }
    }

    /// Removes and returns the last element.
    pub fn pop(&mut self) -> Option<ElementPtr> {
        self.cached_bounds.pop();
        self.children.pop()
    }

    /// Clears all elements.
    pub fn clear(&mut self) {
        self.children.clear();
        self.cached_bounds.clear();
        self.focus_index = None;
        self.saved_focus = None;
    }

    /// Returns a slice of the children.
    pub fn children(&self) -> &[ElementPtr] {
        &self.children
    }

    /// Returns the focus index.
    pub fn focus_index(&self) -> Option<usize> {
        self.focus_index
    }

    /// Sets the focus index.
    pub fn set_focus(&mut self, index: Option<usize>) {
        self.focus_index = index;
    }

    /// Resets tracking state.
    pub fn reset(&mut self) {
        self.click_tracking = None;
        self.cursor_tracking = None;
        self.cursor_hovering.clear();
    }
}

impl Default for Composite {
    fn default() -> Self {
        Self::new()
    }
}

impl Storage for Composite {
    fn len(&self) -> usize {
        self.children.len()
    }

    fn at(&self, index: usize) -> Option<&dyn Element> {
        self.children.get(index).map(|e| e.as_ref())
    }

    fn at_mut(&mut self, index: usize) -> Option<&mut dyn Element> {
        // An element that is shared with someone else can't be changed.
        std::sync::Arc::get_mut(self.children.get_mut(index)?).map(|e| e as &mut dyn Element)
    }
}

impl CompositeBase for Composite {
    fn bounds_of(&self, ctx: &Context, index: usize) -> Rect {
        self.cached_bounds
            .get(index)
            .copied()
            .unwrap_or(Rect::zero())
    }
}

impl Element for Composite {
    fn limits(&self, ctx: &BasicContext) -> ViewLimits {
        // Default: combine limits of all children
        let mut limits = ViewLimits::new(Point::new(0.0, 0.0), Point::new(0.0, 0.0));

        for child in &self.children {
            let child_limits = child.limits(ctx);
            limits.min.x = limits.min.x.max(child_limits.min.x);
            limits.min.y = limits.min.y.max(child_limits.min.y);
            limits.max.x = limits.max.x.max(child_limits.max.x);
            limits.max.y = limits.max.y.max(child_limits.max.y);
        }

        limits
    }

    fn draw(&self, ctx: &Context) {
        for (i, child) in self.children.iter().enumerate() {
            let bounds = self.bounds_of(ctx, i);
            if intersects(&bounds, &ctx.bounds) {
                child.draw(&ctx.with_bounds(bounds));
            }
        }
    }

    fn hit_test(&self, ctx: &Context, p: Point, leaf: bool, control: bool) -> Option<&dyn Element> {
        if !ctx.bounds.contains(p) {
            return None;
        }

        let hit = self.hit_element(ctx, p, control);
        if let Some(index) = hit.element_index {
            if let Some(child) = self.at(index) {
                return child.hit_test(&ctx.with_bounds(hit.bounds), p, leaf, control);
            }
        }

        if leaf {
            None
        } else {
            Some(self)
        }
    }

    fn wants_control(&self) -> bool {
        self.children.iter().any(|c| c.wants_control())
    }

    fn enable(&mut self, state: bool) {
        self.enabled = state;
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn wants_focus(&self) -> bool {
        self.children.iter().any(|c| c.wants_focus())
    }

    fn begin_focus(&mut self, req: FocusRequest) {
        match req {
            FocusRequest::FromTop => {
                // Find first focusable child
                for (i, child) in self.children.iter().enumerate() {
                    if child.wants_focus() {
                        self.focus_index = Some(i);
                        break;
                    }
                }
            }
            FocusRequest::FromBottom => {
                // Find last focusable child
                for (i, child) in self.children.iter().enumerate().rev() {
                    if child.wants_focus() {
                        self.focus_index = Some(i);
                        break;
                    }
                }
            }
            FocusRequest::RestorePrevious => {
                self.focus_index = self.saved_focus;
            }
        }
    }

    fn end_focus(&mut self) -> bool {
        self.saved_focus = self.focus_index;
        self.focus_index = None;
        true
    }

    fn focus(&self) -> Option<&dyn Element> {
        self.focus_index
            .and_then(|i| self.children.get(i))
            .map(|e| e.as_ref())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Whether the cursor is over the single child of a wrapper, for wrappers that
/// are larger than their child.
#[derive(Default)]
pub(super) struct Hover(RwLock<bool>);

impl Hover {
    /// Calls `f` with the event that the child gets when the wrapper gets
    /// `status`, if any. `inside` is whether the cursor is over the child.
    pub fn track(
        &self,
        inside: bool,
        status: CursorTracking,
        f: impl FnOnce(CursorTracking) -> bool,
    ) -> bool {
        let inside = inside && !matches!(status, CursorTracking::Leaving);
        let before = std::mem::replace(&mut *self.0.write().unwrap(), inside);
        match (before, inside) {
            (false, false) => false,
            (false, true) => f(CursorTracking::Entering),
            (true, true) => f(CursorTracking::Hovering),
            (true, false) => f(CursorTracking::Leaving),
        }
    }
}

/// The children of a container, and the way events are passed on to them.
///
/// This is the part that [`Tile`](super::tile::Tile), [`Grid`](super::grid::Grid)
/// and [`Layer`](super::layer::Layer) have in common. A container works out the
/// bounds of all its children once per event, and passes them to these methods.
pub(super) struct Children {
    inner: Composite,
    /// Whether the children lie on top of each other, the last one topmost.
    /// Events then go to the topmost child first, and each child decides by
    /// itself whether a click or a scroll is meant for it.
    stacked: bool,
    /// Index of the child currently capturing mouse drag events, if any.
    drag_capture: RwLock<Option<usize>>,
    /// Index of the child under the cursor, if any.
    hovered: RwLock<Option<usize>>,
}

impl Children {
    /// Creates the children of a container.
    pub fn new(elements: Vec<ElementPtr>, stacked: bool) -> Self {
        Self {
            inner: Composite::from_vec(elements),
            stacked,
            drag_capture: RwLock::new(None),
            hovered: RwLock::new(None),
        }
    }

    /// Returns the elements.
    pub fn elements(&self) -> &[ElementPtr] {
        self.inner.children()
    }

    /// Returns the underlying composite.
    pub fn composite(&self) -> &Composite {
        &self.inner
    }

    /// Returns the underlying composite.
    pub fn composite_mut(&mut self) -> &mut Composite {
        &mut self.inner
    }

    /// Returns the child at `index` with its context.
    fn at<'a>(
        &self,
        ctx: &Context<'a>,
        bounds: &[Rect],
        index: usize,
    ) -> Option<(&dyn Element, Context<'a>)> {
        let child = self.inner.at(index)?;
        Some((child, ctx.with_bounds(*bounds.get(index)?)))
    }

    /// Returns the first child, in event order, for which `f` returns true.
    fn find(
        &self,
        ctx: &Context,
        bounds: &[Rect],
        mut f: impl FnMut(&dyn Element, &Context) -> bool,
    ) -> Option<usize> {
        let count = self.elements().len();
        (0..count)
            .map(|i| if self.stacked { count - 1 - i } else { i })
            .find(|&i| {
                self.at(ctx, bounds, i)
                    .is_some_and(|(child, ctx)| f(child, &ctx))
            })
    }

    pub fn draw(&self, ctx: &Context, bounds: &[Rect]) {
        for (child, &bounds) in self.elements().iter().zip(bounds) {
            if intersects(&bounds, &ctx.bounds) {
                // The font and colors that a child sets are not for the next.
                ctx.canvas.borrow_mut().save();
                child.draw(&ctx.with_bounds(bounds));
                ctx.canvas.borrow_mut().restore();
            }
        }
    }

    // Not a second pass embedded in `draw` -- that was the bug (see
    // `mkgraphic::element::Element::draw_overlay`'s own doc comment for the
    // intent, and this crate's memory for the root-cause writeup): a child
    // that's itself a container would run its *entire* two-phase cycle,
    // overlay included, to completion inside this container's own normal-
    // pass loop, before a *later* sibling here had even drawn its normal
    // content yet -- so that later sibling's normal paint would land on top
    // of the earlier child's already-finished overlay. A real, global
    // two-phase guarantee requires every container's `draw` to do *only*
    // normal content, and a separate, later `draw_overlay` walk (driven from
    // the root -- see `host::macos::render`/`windows`/`linux`) to run after
    // the *entire* tree has finished its normal pass, not just this node's
    // own children.
    pub fn draw_overlay(&self, ctx: &Context, bounds: &[Rect]) {
        for (child, &bounds) in self.elements().iter().zip(bounds) {
            ctx.canvas.borrow_mut().save();
            child.draw_overlay(&ctx.with_bounds(bounds));
            ctx.canvas.borrow_mut().restore();
        }
    }

    /// Returns what a child reports for the given point.
    ///
    /// All children are asked, since some may have popups extending beyond
    /// their bounds.
    pub fn hit_test(
        &self,
        ctx: &Context,
        bounds: &[Rect],
        p: Point,
        leaf: bool,
        control: bool,
    ) -> Option<&dyn Element> {
        let index = self.find(ctx, bounds, |child, ctx| {
            child.hit_test(ctx, p, leaf, control).is_some()
        })?;
        let (child, ctx) = self.at(ctx, bounds, index)?;
        child.hit_test(&ctx, p, leaf, control)
    }

    pub fn handle_click(&self, ctx: &Context, bounds: &[Rect], btn: MouseButton) -> bool {
        // On release, deliver to whichever child captured the drag, regardless
        // of whether the pointer is still within that child's bounds.
        if !btn.down {
            let captured = self.drag_capture.write().unwrap().take();
            if let Some((child, ctx)) = captured.and_then(|i| self.at(ctx, bounds, i)) {
                return child.handle_click(&ctx, btn);
            }
        }

        let handled = self.find(ctx, bounds, |child, ctx| {
            (self.stacked || child.hit_test(ctx, btn.pos, false, false).is_some())
                && child.handle_click(ctx, btn)
        });
        if btn.down && handled.is_some() {
            *self.drag_capture.write().unwrap() = handled;
        }
        handled.is_some()
    }

    pub fn handle_drag(&self, ctx: &Context, bounds: &[Rect], btn: MouseButton) {
        // Route to the child that captured the drag on mouse-down, even if the
        // pointer has since moved outside that child's bounds (e.g. dragging a
        // small dial well beyond its own hit region).
        let captured = *self.drag_capture.read().unwrap();
        let target = captured.or_else(|| {
            self.find(ctx, bounds, |child, ctx| {
                child.hit_test(ctx, btn.pos, false, false).is_some()
            })
        });
        if let Some((child, ctx)) = target.and_then(|i| self.at(ctx, bounds, i)) {
            child.handle_drag(&ctx, btn);
        }
    }

    pub fn handle_key(&self, ctx: &Context, bounds: &[Rect], k: KeyInfo) -> bool {
        self.find(ctx, bounds, |child, ctx| child.handle_key(ctx, k))
            .is_some()
    }

    pub fn handle_text(&self, ctx: &Context, bounds: &[Rect], info: TextInfo) -> bool {
        self.find(ctx, bounds, |child, ctx| child.handle_text(ctx, info))
            .is_some()
    }

    pub fn handle_scroll(&self, ctx: &Context, bounds: &[Rect], dir: Point, p: Point) -> bool {
        self.find(ctx, bounds, |child, ctx| {
            (self.stacked || child.hit_test(ctx, p, false, false).is_some())
                && child.handle_scroll(ctx, dir, p)
        })
        .is_some()
    }

    pub fn handle_cursor(
        &self,
        ctx: &Context,
        bounds: &[Rect],
        p: Point,
        status: CursorTracking,
    ) -> bool {
        let target = match status {
            CursorTracking::Leaving => None,
            // Stacked containers cover each other completely, so only what
            // they contain counts.
            _ => self.find(ctx, bounds, |child, ctx| {
                child.hit_test(ctx, p, self.stacked, false).is_some()
            }),
        };
        let previous = std::mem::replace(&mut *self.hovered.write().unwrap(), target);
        let notify = |index: Option<usize>, status| {
            index
                .and_then(|i| self.at(ctx, bounds, i))
                .is_some_and(|(child, ctx)| child.handle_cursor(&ctx, p, status))
        };
        if previous == target {
            return notify(target, CursorTracking::Hovering);
        }
        let left = notify(previous, CursorTracking::Leaving);
        notify(target, CursorTracking::Entering) || left
    }

    pub fn clear_focus(&self) {
        for child in self.elements() {
            child.clear_focus();
        }
    }
}

/// Implements the methods of [`Element`] that a container passes on to its
/// `children`, a [`Children`], with the bounds that `self.child_bounds(ctx)`
/// returns. Also implements [`Storage`] for the container.
macro_rules! container {
    (impl[$($generics:tt)*] for $type:ty { $($items:tt)* }) => {
        impl<$($generics)*> Storage for $type {
            fn len(&self) -> usize {
                self.children.elements().len()
            }

            fn at(&self, index: usize) -> Option<&dyn Element> {
                self.children.composite().at(index)
            }

            fn at_mut(&mut self, index: usize) -> Option<&mut dyn Element> {
                self.children.composite_mut().at_mut(index)
            }
        }

        impl<$($generics)*> Element for $type {
            $($items)*

            fn draw(&self, ctx: &Context) {
                self.children.draw(ctx, &self.child_bounds(ctx));
            }

            fn draw_overlay(&self, ctx: &Context) {
                self.children.draw_overlay(ctx, &self.child_bounds(ctx));
            }

            fn hit_test(
                &self,
                ctx: &Context,
                p: Point,
                leaf: bool,
                control: bool,
            ) -> Option<&dyn Element> {
                self.children
                    .hit_test(ctx, &self.child_bounds(ctx), p, leaf, control)
                    .or_else(|| (!leaf && ctx.bounds.contains(p)).then_some(self as &dyn Element))
            }

            fn handle_click(&self, ctx: &Context, btn: $crate::view::MouseButton) -> bool {
                self.children.handle_click(ctx, &self.child_bounds(ctx), btn)
            }

            fn handle_drag(&self, ctx: &Context, btn: $crate::view::MouseButton) {
                self.children.handle_drag(ctx, &self.child_bounds(ctx), btn);
            }

            fn handle_key(&self, ctx: &Context, k: $crate::view::KeyInfo) -> bool {
                self.children.handle_key(ctx, &self.child_bounds(ctx), k)
            }

            fn handle_text(&self, ctx: &Context, info: $crate::view::TextInfo) -> bool {
                self.children.handle_text(ctx, &self.child_bounds(ctx), info)
            }

            fn handle_scroll(&self, ctx: &Context, dir: Point, p: Point) -> bool {
                self.children.handle_scroll(ctx, &self.child_bounds(ctx), dir, p)
            }

            fn handle_cursor(
                &self,
                ctx: &Context,
                p: Point,
                status: $crate::view::CursorTracking,
            ) -> bool {
                self.children.handle_cursor(ctx, &self.child_bounds(ctx), p, status)
            }

            fn wants_control(&self) -> bool {
                self.children.composite().wants_control()
            }

            fn is_enabled(&self) -> bool {
                self.children.composite().is_enabled()
            }

            fn enable(&mut self, state: bool) {
                self.children.composite_mut().enable(state);
            }

            fn wants_focus(&self) -> bool {
                self.children.composite().wants_focus()
            }

            fn begin_focus(&mut self, req: $crate::element::FocusRequest) {
                self.children.composite_mut().begin_focus(req);
            }

            fn end_focus(&mut self) -> bool {
                self.children.composite_mut().end_focus()
            }

            fn focus(&self) -> Option<&dyn Element> {
                self.children.composite().focus()
            }

            fn clear_focus(&self) {
                self.children.clear_focus();
            }

            fn as_any(&self) -> &dyn std::any::Any {
                self
            }

            fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
                self
            }
        }
    };
}

pub(super) use container;

/// A fixed-size array composite.
pub struct ArrayComposite<const N: usize> {
    children: [Option<ElementPtr>; N],
    focus_index: Option<usize>,
    enabled: bool,
    cached_bounds: [Rect; N],
}

impl<const N: usize> ArrayComposite<N> {
    /// Creates a new array composite with empty slots.
    pub fn new() -> Self {
        Self {
            children: std::array::from_fn(|_| None),
            focus_index: None,
            enabled: true,
            cached_bounds: [Rect::zero(); N],
        }
    }

    /// Sets the element at the given index.
    pub fn set(&mut self, index: usize, element: ElementPtr) {
        if index < N {
            self.children[index] = Some(element);
        }
    }

    /// Sets the bounds that the element at the given index is drawn in.
    ///
    /// Elements have empty bounds until this is called.
    pub fn set_bounds(&mut self, index: usize, bounds: Rect) {
        if let Some(slot) = self.cached_bounds.get_mut(index) {
            *slot = bounds;
        }
    }

    /// Returns the number of filled slots.
    pub fn count(&self) -> usize {
        self.children.iter().filter(|c| c.is_some()).count()
    }
}

impl<const N: usize> Default for ArrayComposite<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Storage for ArrayComposite<N> {
    fn len(&self) -> usize {
        N
    }

    fn at(&self, index: usize) -> Option<&dyn Element> {
        self.children.get(index)?.as_ref().map(|e| e.as_ref())
    }

    fn at_mut(&mut self, index: usize) -> Option<&mut dyn Element> {
        None
    }
}

impl<const N: usize> CompositeBase for ArrayComposite<N> {
    fn bounds_of(&self, ctx: &Context, index: usize) -> Rect {
        self.cached_bounds
            .get(index)
            .copied()
            .unwrap_or(Rect::zero())
    }
}

impl<const N: usize> Element for ArrayComposite<N> {
    fn limits(&self, ctx: &BasicContext) -> ViewLimits {
        ViewLimits::full()
    }

    fn draw(&self, ctx: &Context) {
        for (i, child) in self.children.iter().enumerate() {
            if let Some(child) = child {
                let bounds = self.bounds_of(ctx, i);
                if intersects(&bounds, &ctx.bounds) {
                    child.draw(&ctx.with_bounds(bounds));
                }
            }
        }
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn enable(&mut self, state: bool) {
        self.enabled = state;
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::label::label;
    use crate::element::share;
    use crate::element::tile::HTile;
    use crate::support::canvas::Canvas;
    use crate::support::point::Extent;
    use crate::view::View;
    use std::cell::RefCell;
    use std::sync::Arc;

    /// Records the cursor events that it gets.
    #[derive(Default)]
    struct Probe(Arc<RwLock<Vec<CursorTracking>>>);

    impl Element for Probe {
        fn hit_test(&self, ctx: &Context, p: Point, _: bool, _: bool) -> Option<&dyn Element> {
            ctx.bounds.contains(p).then_some(self as &dyn Element)
        }

        fn handle_cursor(&self, _: &Context, _: Point, status: CursorTracking) -> bool {
            self.0.write().unwrap().push(status);
            status != CursorTracking::Hovering
        }

        fn as_any(&self) -> &dyn std::any::Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    #[test]
    fn children_are_told_when_the_cursor_enters_and_leaves() {
        use CursorTracking::*;

        let (left, right) = (Probe::default(), Probe::default());
        let logs = [left.0.clone(), right.0.clone()];
        let tile = HTile::from_vec(vec![share(left), share(right)]);
        let view = View::new(Extent::new(200.0, 50.0));
        let canvas = RefCell::new(Canvas::new(1, 1).unwrap());
        let ctx = Context::new(&view, &canvas, view.bounds());

        assert!(tile.handle_cursor(&ctx, Point::new(10.0, 10.0), Entering));
        assert!(!tile.handle_cursor(&ctx, Point::new(20.0, 10.0), Hovering));
        assert!(tile.handle_cursor(&ctx, Point::new(150.0, 10.0), Hovering));
        assert!(tile.handle_cursor(&ctx, Point::new(-1.0, -1.0), Leaving));
        assert_eq!(*logs[0].read().unwrap(), [Entering, Hovering, Leaving]);
        assert_eq!(*logs[1].read().unwrap(), [Entering, Leaving]);
    }

    #[test]
    fn only_unshared_children_can_be_changed() {
        let shared = share(label("shared"));
        let mut tile = HTile::from_vec(vec![shared.clone(), share(label("own"))]);
        assert!(tile.at_mut(0).is_none());
        assert!(tile.at_mut(1).is_some());
        drop(shared);
        assert!(tile.at_mut(0).is_some());
    }
}
