//! Alignment elements for positioning children within their bounds.

use super::context::{BasicContext, Context};
use super::proxy::{forward_to_subject, forward_to_subject_mut};
use super::{Element, ViewLimits, ViewStretch, FULL_EXTENT};
use crate::support::point::Point;
use crate::support::rect::Rect;

/// Position and size along one axis of an element with a minimum size of `size`,
/// aligned within `start..end`.
fn align_range(start: f32, end: f32, size: f32, align: f32) -> (f32, f32) {
    let available = end - start;
    let size = size.min(available);
    let start = start + (available - size) * align;
    (start, start + size)
}

/// Horizontal alignment element.
///
/// Gives its subject the minimum width it asks for, positioned within the
/// available width.
pub struct HAlign<S: Element> {
    subject: S,
    align: f32,
}

impl<S: Element> HAlign<S> {
    /// Creates a new horizontal alignment element.
    ///
    /// `align` should be between 0.0 (left) and 1.0 (right).
    pub fn new(align: f32, subject: S) -> Self {
        Self {
            subject,
            align: align.clamp(0.0, 1.0),
        }
    }

    /// Returns the alignment value.
    pub fn align(&self) -> f32 {
        self.align
    }

    /// Sets the alignment value.
    pub fn set_align(&mut self, align: f32) {
        self.align = align.clamp(0.0, 1.0);
    }

    fn subject_bounds(&self, ctx: &Context) -> Rect
    where
        S: 'static,
    {
        let limits = self
            .subject
            .limits(&BasicContext::new(ctx.view, ctx.canvas));
        let (left, right) =
            align_range(ctx.bounds.left, ctx.bounds.right, limits.min.x, self.align);
        Rect {
            left,
            right,
            ..ctx.bounds
        }
    }
}

impl<S: Element + 'static> Element for HAlign<S> {
    fn limits(&self, ctx: &BasicContext) -> ViewLimits {
        let e_limits = self.subject.limits(ctx);
        ViewLimits {
            min: Point::new(e_limits.min.x, e_limits.min.y),
            max: Point::new(FULL_EXTENT, e_limits.max.y),
        }
    }

    fn stretch(&self) -> ViewStretch {
        // Aligning only makes a difference with room to spare.
        ViewStretch::new(1.0, self.subject.stretch().y)
    }

    forward_to_subject!(bounds = Self::subject_bounds);
    forward_to_subject_mut!(bounds = Self::subject_bounds);
}

/// Vertical alignment element.
///
/// Gives its subject the minimum height it asks for, positioned within the
/// available height.
pub struct VAlign<S: Element> {
    subject: S,
    align: f32,
}

impl<S: Element> VAlign<S> {
    /// Creates a new vertical alignment element.
    ///
    /// `align` should be between 0.0 (top) and 1.0 (bottom).
    pub fn new(align: f32, subject: S) -> Self {
        Self {
            subject,
            align: align.clamp(0.0, 1.0),
        }
    }

    /// Returns the alignment value.
    pub fn align(&self) -> f32 {
        self.align
    }

    /// Sets the alignment value.
    pub fn set_align(&mut self, align: f32) {
        self.align = align.clamp(0.0, 1.0);
    }

    fn subject_bounds(&self, ctx: &Context) -> Rect
    where
        S: 'static,
    {
        let limits = self
            .subject
            .limits(&BasicContext::new(ctx.view, ctx.canvas));
        let (top, bottom) =
            align_range(ctx.bounds.top, ctx.bounds.bottom, limits.min.y, self.align);
        Rect {
            top,
            bottom,
            ..ctx.bounds
        }
    }
}

impl<S: Element + 'static> Element for VAlign<S> {
    fn limits(&self, ctx: &BasicContext) -> ViewLimits {
        let e_limits = self.subject.limits(ctx);
        ViewLimits {
            min: Point::new(e_limits.min.x, e_limits.min.y),
            max: Point::new(e_limits.max.x, FULL_EXTENT),
        }
    }

    fn stretch(&self) -> ViewStretch {
        // Aligning only makes a difference with room to spare.
        ViewStretch::new(self.subject.stretch().x, 1.0)
    }

    forward_to_subject!(bounds = Self::subject_bounds);
    forward_to_subject_mut!(bounds = Self::subject_bounds);
}

// Convenience functions

/// Horizontally aligns an element.
pub fn halign<S: Element>(align: f32, subject: S) -> HAlign<S> {
    HAlign::new(align, subject)
}

/// Left-aligns an element.
pub fn align_left<S: Element>(subject: S) -> HAlign<S> {
    HAlign::new(0.0, subject)
}

/// Center-aligns an element horizontally.
pub fn align_center<S: Element>(subject: S) -> HAlign<S> {
    HAlign::new(0.5, subject)
}

/// Right-aligns an element.
pub fn align_right<S: Element>(subject: S) -> HAlign<S> {
    HAlign::new(1.0, subject)
}

/// Vertically aligns an element.
pub fn valign<S: Element>(align: f32, subject: S) -> VAlign<S> {
    VAlign::new(align, subject)
}

/// Top-aligns an element.
pub fn align_top<S: Element>(subject: S) -> VAlign<S> {
    VAlign::new(0.0, subject)
}

/// Middle-aligns an element vertically.
pub fn align_middle<S: Element>(subject: S) -> VAlign<S> {
    VAlign::new(0.5, subject)
}

/// Bottom-aligns an element.
pub fn align_bottom<S: Element>(subject: S) -> VAlign<S> {
    VAlign::new(1.0, subject)
}

/// Aligns an element both horizontally and vertically.
pub fn align_left_top<S: Element>(subject: S) -> HAlign<VAlign<S>> {
    align_left(align_top(subject))
}

/// Aligns an element to center-top.
pub fn align_center_top<S: Element>(subject: S) -> HAlign<VAlign<S>> {
    align_center(align_top(subject))
}

/// Aligns an element to right-top.
pub fn align_right_top<S: Element>(subject: S) -> HAlign<VAlign<S>> {
    align_right(align_top(subject))
}

/// Aligns an element to left-middle.
pub fn align_left_middle<S: Element>(subject: S) -> HAlign<VAlign<S>> {
    align_left(align_middle(subject))
}

/// Aligns an element to center-middle.
pub fn align_center_middle<S: Element>(subject: S) -> HAlign<VAlign<S>> {
    align_center(align_middle(subject))
}

/// Aligns an element to right-middle.
pub fn align_right_middle<S: Element>(subject: S) -> HAlign<VAlign<S>> {
    align_right(align_middle(subject))
}

/// Aligns an element to left-bottom.
pub fn align_left_bottom<S: Element>(subject: S) -> HAlign<VAlign<S>> {
    align_left(align_bottom(subject))
}

/// Aligns an element to center-bottom.
pub fn align_center_bottom<S: Element>(subject: S) -> HAlign<VAlign<S>> {
    align_center(align_bottom(subject))
}

/// Aligns an element to right-bottom.
pub fn align_right_bottom<S: Element>(subject: S) -> HAlign<VAlign<S>> {
    align_right(align_bottom(subject))
}
