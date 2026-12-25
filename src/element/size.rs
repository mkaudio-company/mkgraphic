//! Size constraint elements.

use super::context::{BasicContext, Context};
use super::proxy::{forward_to_subject, forward_to_subject_mut};
use super::{Element, ViewLimits, ViewStretch};
use crate::support::point::Point;

/// Fixed size element.
pub struct FixedSize<S: Element> {
    subject: S,
    width: f32,
    height: f32,
}

impl<S: Element> FixedSize<S> {
    /// Creates a new fixed size element.
    pub fn new(width: f32, height: f32, subject: S) -> Self {
        Self {
            subject,
            width,
            height,
        }
    }

    /// Returns the width.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// Returns the height.
    pub fn height(&self) -> f32 {
        self.height
    }

    /// Sets the size.
    pub fn set_size(&mut self, width: f32, height: f32) {
        self.width = width;
        self.height = height;
    }
}

impl<S: Element + 'static> Element for FixedSize<S> {
    fn limits(&self, _ctx: &BasicContext) -> ViewLimits {
        ViewLimits::fixed(self.width, self.height)
    }

    fn stretch(&self) -> ViewStretch {
        ViewStretch::new(0.0, 0.0)
    }

    forward_to_subject!();
    forward_to_subject_mut!();
}

/// Minimum size constraint element.
pub struct MinSize<S: Element> {
    subject: S,
    min_width: f32,
    min_height: f32,
}

impl<S: Element> MinSize<S> {
    /// Creates a new minimum size element.
    pub fn new(min_width: f32, min_height: f32, subject: S) -> Self {
        Self {
            subject,
            min_width,
            min_height,
        }
    }
}

impl<S: Element + 'static> Element for MinSize<S> {
    fn limits(&self, ctx: &BasicContext) -> ViewLimits {
        let e_limits = self.subject.limits(ctx);
        let min = Point::new(
            e_limits.min.x.max(self.min_width),
            e_limits.min.y.max(self.min_height),
        );
        ViewLimits {
            min,
            max: Point::new(e_limits.max.x.max(min.x), e_limits.max.y.max(min.y)),
        }
    }

    fn stretch(&self) -> ViewStretch {
        self.subject.stretch()
    }

    forward_to_subject!();
    forward_to_subject_mut!();
}

/// Maximum size constraint element.
pub struct MaxSize<S: Element> {
    subject: S,
    max_width: f32,
    max_height: f32,
}

impl<S: Element> MaxSize<S> {
    /// Creates a new maximum size element.
    pub fn new(max_width: f32, max_height: f32, subject: S) -> Self {
        Self {
            subject,
            max_width,
            max_height,
        }
    }
}

impl<S: Element + 'static> Element for MaxSize<S> {
    fn limits(&self, ctx: &BasicContext) -> ViewLimits {
        let e_limits = self.subject.limits(ctx);
        let max = Point::new(
            e_limits.max.x.min(self.max_width),
            e_limits.max.y.min(self.max_height),
        );
        ViewLimits {
            min: Point::new(e_limits.min.x.min(max.x), e_limits.min.y.min(max.y)),
            max,
        }
    }

    fn stretch(&self) -> ViewStretch {
        self.subject.stretch()
    }

    forward_to_subject!();
    forward_to_subject_mut!();
}

/// Stretch factor element.
pub struct Stretch<S: Element> {
    subject: S,
    stretch: ViewStretch,
}

impl<S: Element> Stretch<S> {
    /// Creates a new stretch element.
    pub fn new(x: f32, y: f32, subject: S) -> Self {
        Self {
            subject,
            stretch: ViewStretch::new(x, y),
        }
    }

    /// Creates a stretch element with uniform stretch factor.
    pub fn uniform(factor: f32, subject: S) -> Self {
        Self {
            subject,
            stretch: ViewStretch::uniform(factor),
        }
    }
}

impl<S: Element + 'static> Element for Stretch<S> {
    fn limits(&self, ctx: &BasicContext) -> ViewLimits {
        self.subject.limits(ctx)
    }

    fn stretch(&self) -> ViewStretch {
        self.stretch
    }

    forward_to_subject!();
    forward_to_subject_mut!();
}

// Convenience functions

/// Creates a fixed size element.
pub fn fixed_size<S: Element>(width: f32, height: f32, subject: S) -> FixedSize<S> {
    FixedSize::new(width, height, subject)
}

/// Creates a minimum size element.
pub fn min_size<S: Element>(min_width: f32, min_height: f32, subject: S) -> MinSize<S> {
    MinSize::new(min_width, min_height, subject)
}

/// Creates a maximum size element.
pub fn max_size<S: Element>(max_width: f32, max_height: f32, subject: S) -> MaxSize<S> {
    MaxSize::new(max_width, max_height, subject)
}

/// Creates a horizontal stretch element.
pub fn hstretch<S: Element>(factor: f32, subject: S) -> Stretch<S> {
    Stretch::new(factor, 1.0, subject)
}

/// Creates a vertical stretch element.
pub fn vstretch<S: Element>(factor: f32, subject: S) -> Stretch<S> {
    Stretch::new(1.0, factor, subject)
}

/// Creates a stretch element.
pub fn stretch<S: Element>(x: f32, y: f32, subject: S) -> Stretch<S> {
    Stretch::new(x, y, subject)
}

/// Creates a zero-stretch element (doesn't expand).
pub fn no_stretch<S: Element>(subject: S) -> Stretch<S> {
    Stretch::new(0.0, 0.0, subject)
}
