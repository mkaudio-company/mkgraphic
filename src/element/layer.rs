//! Layer elements for stacking children on top of each other.

use super::composite::{container, Children, Composite, CompositeBase, Storage};
use super::context::{BasicContext, Context};
use super::{share, Element, ElementPtr, FocusRequest, ViewLimits, ViewStretch};
use crate::support::point::Point;
use crate::support::rect::Rect;
use crate::view::{CursorTracking, KeyInfo, MouseButton, TextInfo};
use std::any::Any;

/// Layer element - stacks children on top of each other.
///
/// All children occupy the same bounds. The last child is drawn on top.
pub struct Layer {
    children: Children,
}

impl Layer {
    /// Creates a new empty layer.
    pub fn new() -> Self {
        Self::from_vec(Vec::new())
    }

    /// Creates a layer from a vector of elements.
    pub fn from_vec(children: Vec<ElementPtr>) -> Self {
        Self {
            children: Children::new(children, true),
        }
    }

    /// Adds an element on top.
    pub fn push(&mut self, element: ElementPtr) {
        self.children.composite_mut().push(element);
    }

    /// Removes and returns the top element.
    pub fn pop(&mut self) -> Option<ElementPtr> {
        self.children.composite_mut().pop()
    }

    /// Clears all elements.
    pub fn clear(&mut self) {
        self.children.composite_mut().clear();
    }

    /// Returns the number of layers.
    pub fn count(&self) -> usize {
        self.children.elements().len()
    }

    /// Returns the bounds of all children, which are those of the layer.
    fn child_bounds(&self, ctx: &Context) -> Vec<Rect> {
        vec![ctx.bounds; self.count()]
    }
}

impl Default for Layer {
    fn default() -> Self {
        Self::new()
    }
}

impl CompositeBase for Layer {
    fn bounds_of(&self, ctx: &Context, _index: usize) -> Rect {
        // All layers have the same bounds
        ctx.bounds
    }

    fn reverse_index(&self) -> bool {
        true // Hit test from top to bottom
    }
}

container! {
    impl[] for Layer {
        fn limits(&self, ctx: &BasicContext) -> ViewLimits {
            // Return the union of all children's limits
            let mut limits = ViewLimits::full();

            for child in self.children.elements() {
                let child_limits = child.limits(ctx);
                limits.min.x = limits.min.x.max(child_limits.min.x);
                limits.min.y = limits.min.y.max(child_limits.min.y);
                // For max, we use min of maxes to be safe
                limits.max.x = limits.max.x.min(child_limits.max.x);
                limits.max.y = limits.max.y.min(child_limits.max.y);
            }

            // Ensure max >= min
            limits.max.x = limits.max.x.max(limits.min.x);
            limits.max.y = limits.max.y.max(limits.min.y);

            limits
        }
    }
}

/// Creates a layer from elements.
pub fn layer<E: Element + 'static>(elements: Vec<E>) -> Layer {
    let ptrs: Vec<ElementPtr> = elements.into_iter().map(|e| share(e)).collect();
    Layer::from_vec(ptrs)
}

/// Macro for creating layers.
#[macro_export]
macro_rules! layer {
    ($($elem:expr),* $(,)?) => {{
        let mut l = $crate::element::layer::Layer::new();
        $(
            l.push($crate::element::share($elem));
        )*
        l
    }};
}

/// Deck element - only shows one child at a time.
pub struct Deck {
    inner: Composite,
    active_index: usize,
}

impl Deck {
    /// Creates a new empty deck.
    pub fn new() -> Self {
        Self {
            inner: Composite::new(),
            active_index: 0,
        }
    }

    /// Creates a deck from a vector of elements.
    pub fn from_vec(children: Vec<ElementPtr>) -> Self {
        Self {
            inner: Composite::from_vec(children),
            active_index: 0,
        }
    }

    /// Adds an element to the deck.
    pub fn push(&mut self, element: ElementPtr) {
        self.inner.push(element);
    }

    /// Returns the active index.
    pub fn active_index(&self) -> usize {
        self.active_index
    }

    /// Sets the active index.
    pub fn set_active(&mut self, index: usize) {
        if index < self.inner.len() {
            self.active_index = index;
        }
    }

    /// Returns the active element.
    pub fn active(&self) -> Option<&dyn Element> {
        self.inner.at(self.active_index)
    }

    /// Returns the number of cards in the deck.
    pub fn count(&self) -> usize {
        self.inner.len()
    }
}

impl Default for Deck {
    fn default() -> Self {
        Self::new()
    }
}

impl Element for Deck {
    fn limits(&self, ctx: &BasicContext) -> ViewLimits {
        self.active()
            .map_or(ViewLimits::full(), |child| child.limits(ctx))
    }

    fn stretch(&self) -> ViewStretch {
        self.active()
            .map_or(ViewStretch::default(), |child| child.stretch())
    }

    fn draw(&self, ctx: &Context) {
        // Only draw active child
        if let Some(child) = self.active() {
            child.draw(ctx);
        }
    }

    // Single active child, like a wrapper element -- just forwards, same
    // shape as `margin`/`size`/`proxy`/`align`'s own `draw_overlay`. `Deck`
    // had no overlay pass at all before this fix (not just a mis-ordered
    // one, unlike `Layer`/`Grid`/`VTile`/`HTile`): a `Dropdown` inside a
    // `Deck`'s active child would never have rendered its popup at all.
    fn draw_overlay(&self, ctx: &Context) {
        if let Some(child) = self.active() {
            child.draw_overlay(ctx);
        }
    }

    fn hit_test(&self, ctx: &Context, p: Point, leaf: bool, control: bool) -> Option<&dyn Element> {
        self.active()?.hit_test(ctx, p, leaf, control)
    }

    fn wants_control(&self) -> bool {
        self.active().is_some_and(|child| child.wants_control())
    }

    fn handle_click(&self, ctx: &Context, btn: MouseButton) -> bool {
        self.active()
            .is_some_and(|child| child.handle_click(ctx, btn))
    }

    fn handle_drag(&self, ctx: &Context, btn: MouseButton) {
        if let Some(child) = self.active() {
            child.handle_drag(ctx, btn);
        }
    }

    fn handle_key(&self, ctx: &Context, k: KeyInfo) -> bool {
        self.active().is_some_and(|child| child.handle_key(ctx, k))
    }

    fn handle_text(&self, ctx: &Context, info: TextInfo) -> bool {
        self.active()
            .is_some_and(|child| child.handle_text(ctx, info))
    }

    fn handle_scroll(&self, ctx: &Context, dir: Point, p: Point) -> bool {
        self.active()
            .is_some_and(|child| child.handle_scroll(ctx, dir, p))
    }

    fn handle_cursor(&self, ctx: &Context, p: Point, status: CursorTracking) -> bool {
        self.active()
            .is_some_and(|child| child.handle_cursor(ctx, p, status))
    }

    fn is_enabled(&self) -> bool {
        self.inner.is_enabled()
    }

    fn enable(&mut self, state: bool) {
        self.inner.enable(state);
    }

    fn wants_focus(&self) -> bool {
        self.active().is_some_and(|child| child.wants_focus())
    }

    fn begin_focus(&mut self, _req: FocusRequest) {
        if self.wants_focus() {
            self.inner.set_focus(Some(self.active_index));
        }
    }

    fn end_focus(&mut self) -> bool {
        self.inner.end_focus()
    }

    fn focus(&self) -> Option<&dyn Element> {
        self.inner.focus()
    }

    fn clear_focus(&self) {
        for child in self.inner.children() {
            child.clear_focus();
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
