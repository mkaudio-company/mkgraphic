//! Grid layout element.

use super::composite::{container, Children, CompositeBase, Storage};
use super::context::{BasicContext, Context};
use super::{Element, ElementPtr, ViewLimits, ViewStretch, FULL_EXTENT};
use crate::support::point::Point;
use crate::support::rect::Rect;

/// A grid layout element that arranges children in rows and columns.
pub struct Grid {
    children: Children,
    columns: usize,
    h_gap: f32,
    v_gap: f32,
}

/// The requirements of one row or column of a grid.
#[derive(Debug, Clone, Copy, Default)]
struct Track {
    min: f32,
    max: f32,
    stretch: f32,
}

impl Track {
    fn include(&mut self, min: f32, max: f32, stretch: f32) {
        self.min = self.min.max(min);
        self.max = self.max.max(max);
        self.stretch = self.stretch.max(stretch);
    }
}

/// Returns the space that `count` tracks have between them.
fn total_gap(count: usize, gap: f32) -> f32 {
    gap * count.saturating_sub(1) as f32
}

/// Returns the start and the end of each track within `available`.
fn place_tracks(tracks: &[Track], gap: f32, available: f32) -> Vec<(f32, f32)> {
    let total_min = tracks.iter().map(|t| t.min).sum::<f32>() + total_gap(tracks.len(), gap);
    let total_stretch: f32 = tracks.iter().map(|t| t.stretch).sum();
    let share = if total_stretch > 0.0 {
        (available - total_min).max(0.0) / total_stretch
    } else {
        0.0
    };

    let mut start = 0.0;
    tracks
        .iter()
        .map(|track| {
            let end = start + track.min + share * track.stretch;
            let placed = (start, end);
            start = end + gap;
            placed
        })
        .collect()
}

impl Grid {
    /// Creates a new grid with the specified number of columns.
    pub fn new(columns: usize) -> Self {
        Self::from_vec(columns, Vec::new())
    }

    /// Creates a grid from a vector of elements.
    pub fn from_vec(columns: usize, children: Vec<ElementPtr>) -> Self {
        Self {
            children: Children::new(children, false),
            columns: columns.max(1),
            h_gap: 4.0,
            v_gap: 4.0,
        }
    }

    /// Sets the horizontal gap between columns.
    pub fn h_gap(mut self, gap: f32) -> Self {
        self.h_gap = gap;
        self
    }

    /// Sets the vertical gap between rows.
    pub fn v_gap(mut self, gap: f32) -> Self {
        self.v_gap = gap;
        self
    }

    /// Sets both gaps.
    pub fn gap(mut self, gap: f32) -> Self {
        self.h_gap = gap;
        self.v_gap = gap;
        self
    }

    /// Adds an element.
    pub fn push(&mut self, element: ElementPtr) {
        self.children.composite_mut().push(element);
    }

    /// Returns the requirements of the columns and of the rows.
    fn tracks(&self, ctx: &BasicContext) -> (Vec<Track>, Vec<Track>) {
        let children = self.children.elements();
        let mut columns = vec![Track::default(); self.columns];
        let mut rows = vec![Track::default(); children.len().div_ceil(self.columns)];
        for (i, child) in children.iter().enumerate() {
            let limits = child.limits(ctx);
            let stretch = child.stretch();
            columns[i % self.columns].include(limits.min.x, limits.max.x, stretch.x);
            rows[i / self.columns].include(limits.min.y, limits.max.y, stretch.y);
        }
        (columns, rows)
    }

    /// Returns the bounds of all children.
    ///
    /// Not cached, for the same reason as those of a
    /// [`Tile`](super::tile::Tile): neither a resize of the grid nor a change
    /// of a child's limits would reach the cache.
    fn child_bounds(&self, ctx: &Context) -> Vec<Rect> {
        let (columns, rows) = self.tracks(&BasicContext::new(ctx.view, ctx.canvas));
        let columns = place_tracks(&columns, self.h_gap, ctx.bounds.width());
        let rows = place_tracks(&rows, self.v_gap, ctx.bounds.height());
        (0..self.children.elements().len())
            .map(|i| {
                let (left, right) = columns[i % self.columns];
                let (top, bottom) = rows[i / self.columns];
                Rect {
                    left: ctx.bounds.left + left,
                    top: ctx.bounds.top + top,
                    right: ctx.bounds.left + right,
                    bottom: ctx.bounds.top + bottom,
                }
            })
            .collect()
    }
}

impl Default for Grid {
    fn default() -> Self {
        Self::new(2)
    }
}

impl CompositeBase for Grid {
    fn bounds_of(&self, ctx: &Context, index: usize) -> Rect {
        self.child_bounds(ctx)
            .get(index)
            .copied()
            .unwrap_or(Rect::zero())
    }
}

container! {
    impl[] for Grid {
        fn limits(&self, ctx: &BasicContext) -> ViewLimits {
            if self.children.elements().is_empty() {
                return ViewLimits::fixed(0.0, 0.0);
            }

            let (columns, rows) = self.tracks(ctx);
            let gap = Point::new(
                total_gap(columns.len(), self.h_gap),
                total_gap(rows.len(), self.v_gap),
            );
            ViewLimits {
                min: Point::new(
                    columns.iter().map(|t| t.min).sum::<f32>() + gap.x,
                    rows.iter().map(|t| t.min).sum::<f32>() + gap.y,
                ),
                max: Point::new(
                    (columns.iter().map(|t| t.max).sum::<f32>() + gap.x).min(FULL_EXTENT),
                    (rows.iter().map(|t| t.max).sum::<f32>() + gap.y).min(FULL_EXTENT),
                ),
            }
        }

        fn stretch(&self) -> ViewStretch {
            // Grid stretches if any child stretches
            let mut stretch = ViewStretch::new(0.0, 0.0);
            for child in self.children.elements() {
                let child_stretch = child.stretch();
                stretch.x = stretch.x.max(child_stretch.x);
                stretch.y = stretch.y.max(child_stretch.y);
            }
            stretch
        }
    }
}

/// Creates a grid with the specified number of columns.
pub fn grid(columns: usize) -> Grid {
    Grid::new(columns)
}

/// Macro for creating grids.
#[macro_export]
macro_rules! grid {
    ($cols:expr; $($elem:expr),* $(,)?) => {{
        let mut g = $crate::element::grid::Grid::new($cols);
        $(
            g.push($crate::element::share($elem));
        )*
        g
    }};
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::share;
    use crate::support::canvas::Canvas;
    use crate::support::point::Extent;
    use crate::view::{MouseButton, MouseButtonKind, TextInfo, View};
    use std::any::Any;
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    /// Counts the drags and the characters it gets.
    #[derive(Clone, Default)]
    struct Counter {
        drags: Arc<AtomicU32>,
        texts: Arc<AtomicU32>,
    }

    impl Element for Counter {
        fn limits(&self, _ctx: &BasicContext) -> ViewLimits {
            ViewLimits::min_size(10.0, 10.0)
        }

        fn hit_test(
            &self,
            ctx: &Context,
            p: Point,
            _leaf: bool,
            _control: bool,
        ) -> Option<&dyn Element> {
            ctx.bounds.contains(p).then_some(self as &dyn Element)
        }

        fn handle_click(&self, _ctx: &Context, _btn: MouseButton) -> bool {
            true
        }

        fn handle_drag(&self, _ctx: &Context, _btn: MouseButton) {
            self.drags.fetch_add(1, Ordering::Relaxed);
        }

        fn handle_text(&self, _ctx: &Context, _info: TextInfo) -> bool {
            self.texts.fetch_add(1, Ordering::Relaxed);
            true
        }

        fn as_any(&self) -> &dyn Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    #[test]
    fn layout_follows_the_size_of_the_grid() {
        let children = (0..4).map(|_| share(Counter::default())).collect();
        let grid = Grid::from_vec(2, children).gap(10.0);
        let view = View::new(Extent::new(400.0, 400.0));
        let canvas = RefCell::new(Canvas::new(400, 400).unwrap());

        let ctx = Context::new(&view, &canvas, Rect::new(0.0, 0.0, 110.0, 50.0));
        assert_eq!(grid.bounds_of(&ctx, 3), Rect::new(60.0, 30.0, 110.0, 50.0));
        let ctx = Context::new(&view, &canvas, Rect::new(0.0, 0.0, 210.0, 90.0));
        assert_eq!(grid.bounds_of(&ctx, 3), Rect::new(110.0, 50.0, 210.0, 90.0));
        assert_eq!(grid.bounds_of(&ctx, 4), Rect::zero());
    }

    #[test]
    fn drags_and_text_reach_the_children() {
        let (first, second) = (Counter::default(), Counter::default());
        let grid = Grid::from_vec(2, vec![share(first.clone()), share(second.clone())]);
        let view = View::new(Extent::new(100.0, 100.0));
        let canvas = RefCell::new(Canvas::new(100, 100).unwrap());
        let ctx = Context::new(&view, &canvas, Rect::new(0.0, 0.0, 100.0, 100.0));

        let mut btn = MouseButton::new(true, MouseButtonKind::Left, Point::new(90.0, 50.0));
        assert!(grid.handle_click(&ctx, btn));
        // The drag stays with the second child, though the pointer leaves it.
        btn.pos = Point::new(5.0, 50.0);
        grid.handle_drag(&ctx, btn);
        assert_eq!(first.drags.load(Ordering::Relaxed), 0);
        assert_eq!(second.drags.load(Ordering::Relaxed), 1);

        let info = TextInfo {
            codepoint: 'a',
            modifiers: 0,
        };
        assert!(grid.handle_text(&ctx, info));
        assert_eq!(first.texts.load(Ordering::Relaxed), 1);
    }
}
