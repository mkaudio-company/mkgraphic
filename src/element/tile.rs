//! Tile layout elements (vtile, htile).
//!
//! Tiles arrange elements in vertical or horizontal sequences.

use super::composite::{container, Children, CompositeBase, Storage};
use super::context::{BasicContext, Context};
use super::{share, Element, ElementPtr, ViewLimits, FULL_EXTENT};
use crate::support::point::Point;
use crate::support::rect::Rect;

/// An element that arranges its children in a row or in a column.
///
/// Every child gets its minimum size along the direction of the tile. Room to
/// spare is distributed in proportion to the stretch of the children, up to
/// their maximum size. Use it as [`VTile`] or [`HTile`].
pub struct Tile<const HORIZONTAL: bool> {
    children: Children,
}

/// Vertical tile element - stacks children vertically.
pub type VTile = Tile<false>;

/// Horizontal tile element - arranges children horizontally.
pub type HTile = Tile<true>;

impl<const HORIZONTAL: bool> Tile<HORIZONTAL> {
    /// Creates a new empty tile.
    pub fn new() -> Self {
        Self::from_vec(Vec::new())
    }

    /// Creates a tile from a vector of elements.
    pub fn from_vec(children: Vec<ElementPtr>) -> Self {
        Self {
            children: Children::new(children, false),
        }
    }

    /// Adds an element.
    pub fn push(&mut self, element: ElementPtr) {
        self.children.composite_mut().push(element);
    }

    /// Splits `p` into the coordinates along and across the tile.
    fn split(p: Point) -> (f32, f32) {
        if HORIZONTAL {
            (p.x, p.y)
        } else {
            (p.y, p.x)
        }
    }

    /// The inverse of [`split`](Self::split).
    fn join(along: f32, across: f32) -> Point {
        if HORIZONTAL {
            Point::new(along, across)
        } else {
            Point::new(across, along)
        }
    }

    /// Returns the size of each child along the tile.
    fn child_sizes(&self, ctx: &BasicContext, available: f32) -> Vec<f32> {
        let children = self.children.elements();
        let mut sizes = Vec::with_capacity(children.len());
        let mut max_sizes = Vec::with_capacity(children.len());
        let mut stretches = Vec::with_capacity(children.len());
        for child in children {
            let limits = child.limits(ctx);
            let stretch = child.stretch();
            sizes.push(Self::split(limits.min).0);
            max_sizes.push(Self::split(limits.max).0);
            stretches.push(if HORIZONTAL { stretch.x } else { stretch.y });
        }

        // Distribute extra space. What a child can't take, as it reaches its
        // maximum size, goes to the others.
        let mut extra = available - sizes.iter().sum::<f32>();
        loop {
            let total_stretch: f32 = stretches.iter().sum();
            if extra <= 0.0 || total_stretch <= 0.0 {
                return sizes;
            }

            let share = extra / total_stretch;
            let mut limited = false;
            for ((size, &max), stretch) in sizes.iter_mut().zip(&max_sizes).zip(&mut stretches) {
                if *stretch > 0.0 && *size + share * *stretch >= max {
                    extra -= (max - *size).max(0.0);
                    *size = size.max(max);
                    *stretch = 0.0;
                    limited = true;
                }
            }
            if !limited {
                for (size, stretch) in sizes.iter_mut().zip(&stretches) {
                    *size += share * stretch;
                }
                return sizes;
            }
        }
    }

    /// Returns the bounds of all children.
    ///
    /// Recomputed on every call rather than cached keyed on the
    /// container's own outer size: a child's `limits()` can change
    /// without the container's size changing at all (e.g. `Splitter`
    /// dragging calls `CodeEditor::set_height` on a sibling), and a
    /// cache keyed only on outer size has no way to notice that --
    /// the previous version of this cache went stale exactly that way,
    /// silently freezing the layout the first time something like that
    /// happened.
    fn child_bounds(&self, ctx: &Context) -> Vec<Rect> {
        let (width, height) = (ctx.bounds.width(), ctx.bounds.height());
        let available = if HORIZONTAL { width } else { height };
        let sizes = self.child_sizes(&BasicContext::new(ctx.view, ctx.canvas), available);

        let mut start = 0.0;
        sizes
            .into_iter()
            .map(|size| {
                let end = start + size;
                let bounds = if HORIZONTAL {
                    Rect {
                        left: ctx.bounds.left + start,
                        right: ctx.bounds.left + end,
                        ..ctx.bounds
                    }
                } else {
                    Rect {
                        top: ctx.bounds.top + start,
                        bottom: ctx.bounds.top + end,
                        ..ctx.bounds
                    }
                };
                start = end;
                bounds
            })
            .collect()
    }
}

impl<const HORIZONTAL: bool> Default for Tile<HORIZONTAL> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const HORIZONTAL: bool> CompositeBase for Tile<HORIZONTAL> {
    fn bounds_of(&self, ctx: &Context, index: usize) -> Rect {
        self.child_bounds(ctx)
            .get(index)
            .copied()
            .unwrap_or(Rect::zero())
    }
}

container! {
    impl[const HORIZONTAL: bool] for Tile<HORIZONTAL> {
        fn limits(&self, ctx: &BasicContext) -> ViewLimits {
            let (mut min_along, mut max_along) = (0.0f32, 0.0f32);
            let (mut min_across, mut max_across) = (0.0f32, FULL_EXTENT);

            for child in self.children.elements() {
                let limits = child.limits(ctx);
                let (along, across) = Self::split(limits.min);
                min_along += along;
                min_across = min_across.max(across);
                let (along, across) = Self::split(limits.max);
                max_along += along;
                max_across = max_across.min(across);
            }

            ViewLimits {
                min: Self::join(min_along, min_across),
                max: Self::join(max_along.max(min_along), max_across.max(min_across)),
            }
        }
    }
}

/// Creates a vertical tile from elements.
pub fn vtile<E: Element + 'static>(elements: Vec<E>) -> VTile {
    let ptrs: Vec<ElementPtr> = elements.into_iter().map(|e| share(e)).collect();
    VTile::from_vec(ptrs)
}

/// Creates a horizontal tile from elements.
pub fn htile<E: Element + 'static>(elements: Vec<E>) -> HTile {
    let ptrs: Vec<ElementPtr> = elements.into_iter().map(|e| share(e)).collect();
    HTile::from_vec(ptrs)
}

/// Macro for creating vertical tiles.
#[macro_export]
macro_rules! vtile {
    ($($elem:expr),* $(,)?) => {{
        let mut tile = $crate::element::tile::VTile::new();
        $(
            tile.push($crate::element::share($elem));
        )*
        tile
    }};
}

/// Macro for creating horizontal tiles.
#[macro_export]
macro_rules! htile {
    ($($elem:expr),* $(,)?) => {{
        let mut tile = $crate::element::tile::HTile::new();
        $(
            tile.push($crate::element::share($elem));
        )*
        tile
    }};
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::{share, ViewStretch};
    use crate::support::canvas::Canvas;
    use std::any::Any;
    use std::sync::RwLock;

    /// An element whose reported min-size can be changed at runtime via
    /// `&self` (mirroring `CodeEditor::set_height`/`TreeView::set_width`),
    /// used to reproduce a bug where `VTile`/`HTile::bounds_of` cached
    /// layout keyed only on the *container's* own outer size -- so a
    /// child's own `limits()` changing on its own (exactly what dragging a
    /// `Splitter` does to a sibling) was invisible to the cache and never
    /// took effect.
    struct Resizable {
        min: RwLock<Point>,
        stretch: ViewStretch,
    }
    impl Element for Resizable {
        fn limits(&self, _ctx: &BasicContext) -> ViewLimits {
            let min = *self.min.read().unwrap();
            ViewLimits::min_size(min.x, min.y)
        }
        fn stretch(&self) -> ViewStretch {
            self.stretch
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    #[test]
    fn vtile_bounds_of_reflects_a_childs_min_size_change_without_a_resize() {
        let a = share(Resizable {
            min: RwLock::new(Point::new(100.0, 90.0)),
            stretch: ViewStretch::new(0.0, 0.0),
        });
        let b = share(Resizable {
            min: RwLock::new(Point::new(100.0, 90.0)),
            stretch: ViewStretch::new(0.0, 0.0),
        });
        let vtile = VTile::from_vec(vec![a.clone(), b.clone()]);

        let view = crate::view::View::new(crate::support::point::Extent::new(200.0, 400.0));
        let canvas = std::cell::RefCell::new(Canvas::new(200, 400).unwrap());
        let bounds = Rect::new(0.0, 0.0, 200.0, 400.0);
        let ctx = Context::new(&view, &canvas, bounds);

        let before = vtile.bounds_of(&ctx, 1);
        assert_eq!(
            before.top, 90.0,
            "second child should start right after the first's 90pt height"
        );

        // Same window/container height as before -- only the first
        // child's own min-height changed, the way `Splitter::on_drag`
        // calling `CodeEditor::set_height` does to a sibling.
        *a.as_any()
            .downcast_ref::<Resizable>()
            .unwrap()
            .min
            .write()
            .unwrap() = Point::new(100.0, 200.0);

        let after = vtile.bounds_of(&ctx, 1);
        assert_eq!(
            after.top, 200.0,
            "second child's position should follow the first child's new height on the very next call, \
             not stay frozen at the old layout"
        );
    }

    #[test]
    fn htile_bounds_of_reflects_a_childs_min_size_change_without_a_resize() {
        let a = share(Resizable {
            min: RwLock::new(Point::new(240.0, 400.0)),
            stretch: ViewStretch::new(0.0, 0.0),
        });
        let b = share(Resizable {
            min: RwLock::new(Point::new(100.0, 400.0)),
            stretch: ViewStretch::new(0.0, 0.0),
        });
        let htile = HTile::from_vec(vec![a.clone(), b.clone()]);

        let view = crate::view::View::new(crate::support::point::Extent::new(900.0, 400.0));
        let canvas = std::cell::RefCell::new(Canvas::new(900, 400).unwrap());
        let bounds = Rect::new(0.0, 0.0, 900.0, 400.0);
        let ctx = Context::new(&view, &canvas, bounds);

        let before = htile.bounds_of(&ctx, 1);
        assert_eq!(before.left, 240.0);

        *a.as_any()
            .downcast_ref::<Resizable>()
            .unwrap()
            .min
            .write()
            .unwrap() = Point::new(300.0, 400.0);

        let after = htile.bounds_of(&ctx, 1);
        assert_eq!(
            after.left, 300.0,
            "second child's position should follow the first (sidebar-like) child's new width \
             immediately, matching what a Splitter drag needs"
        );
    }

    /// A leaf that just logs which of `draw`/`draw_overlay` was called, in
    /// order, into a shared log -- for reproducing the exact bug this
    /// session found and fixed: an overlay (e.g. a `Dropdown`'s expanded
    /// popup) nested inside its own sub-container used to render *before* a
    /// later top-level sibling's normal content, because each container's
    /// `draw` used to run its own embedded "draw all children, then overlay
    /// all children" cycle to completion -- including any nested container's
    /// *entire* two-phase cycle -- rather than leaving the overlay pass to a
    /// single, separate, whole-tree walk driven from the root.
    struct Recorder {
        name: &'static str,
        log: std::sync::Arc<RwLock<Vec<&'static str>>>,
    }
    impl Element for Recorder {
        fn limits(&self, _ctx: &BasicContext) -> ViewLimits {
            ViewLimits::min_size(50.0, 50.0)
        }
        fn draw(&self, _ctx: &Context) {
            self.log.write().unwrap().push(self.name);
        }
        fn draw_overlay(&self, _ctx: &Context) {
            self.log.write().unwrap().push(self.name);
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    #[test]
    fn draw_overlay_on_a_nested_child_never_fires_before_a_later_top_level_siblings_draw() {
        let log: std::sync::Arc<RwLock<Vec<&'static str>>> =
            std::sync::Arc::new(RwLock::new(Vec::new()));

        // "nested" sits inside an inner HTile (its own sub-container),
        // which is the first child of the outer VTile; "later_sibling" is
        // the outer VTile's second, top-level child.
        let nested = share(Recorder {
            name: "nested_draw",
            log: log.clone(),
        });
        let inner = share(HTile::from_vec(vec![nested]));
        let later_sibling = share(Recorder {
            name: "later_sibling_draw",
            log: log.clone(),
        });
        let root = VTile::from_vec(vec![inner, later_sibling]);

        let view = crate::view::View::new(crate::support::point::Extent::new(200.0, 400.0));
        let canvas = std::cell::RefCell::new(Canvas::new(200, 400).unwrap());
        let bounds = Rect::new(0.0, 0.0, 200.0, 400.0);
        let ctx = Context::new(&view, &canvas, bounds);

        // Mirrors the corrected root render call (`host::macos`/`windows`/
        // `linux`): one whole-tree `draw` pass, then one whole-tree
        // `draw_overlay` pass -- not interleaved per container.
        root.draw(&ctx);
        root.draw_overlay(&ctx);

        // Both draw-pass entries (nested's `Recorder::draw` logs
        // "nested_draw", later_sibling's does the same distinct string via
        // its own name) must appear before the overlay-pass entry -- if
        // `VTile`/`HTile::draw` still embedded their own overlay pass, the
        // nested recorder's overlay entry would show up as the *second*
        // log entry (right after its own normal draw, both still inside
        // the outer `VTile`'s first loop iteration), before
        // `later_sibling`'s normal draw ever ran.
        let log = log.read().unwrap();
        assert_eq!(
            *log,
            vec![
                "nested_draw",
                "later_sibling_draw",
                "nested_draw",
                "later_sibling_draw"
            ],
            "expected both normal draws before either overlay draw, got {log:?}"
        );
    }

    #[test]
    fn room_that_a_child_cannot_take_goes_to_the_others() {
        struct Limited(f32);
        impl Element for Limited {
            fn limits(&self, _ctx: &BasicContext) -> ViewLimits {
                ViewLimits::new(Point::new(10.0, 10.0), Point::new(self.0, self.0))
            }
            fn stretch(&self) -> ViewStretch {
                ViewStretch::new(1.0, 1.0)
            }
            fn as_any(&self) -> &dyn Any {
                self
            }
            fn as_any_mut(&mut self) -> &mut dyn Any {
                self
            }
        }

        let view = crate::view::View::new(crate::support::point::Extent::new(300.0, 300.0));
        let canvas = std::cell::RefCell::new(Canvas::new(300, 300).unwrap());
        let ctx = Context::new(&view, &canvas, Rect::new(0.0, 0.0, 300.0, 300.0));
        let children = || {
            [40.0, FULL_EXTENT, FULL_EXTENT]
                .map(|max| share(Limited(max)))
                .to_vec()
        };

        let tile = HTile::from_vec(children());
        assert_eq!(tile.bounds_of(&ctx, 0), Rect::new(0.0, 0.0, 40.0, 300.0));
        assert_eq!(tile.bounds_of(&ctx, 1), Rect::new(40.0, 0.0, 170.0, 300.0));
        assert_eq!(tile.bounds_of(&ctx, 2), Rect::new(170.0, 0.0, 300.0, 300.0));
        assert_eq!(tile.bounds_of(&ctx, 3), Rect::zero());
        let tile = VTile::from_vec(children());
        assert_eq!(tile.bounds_of(&ctx, 1), Rect::new(0.0, 40.0, 300.0, 170.0));
    }
}
