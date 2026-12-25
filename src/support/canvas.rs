//! Canvas abstraction for 2D drawing.
//!
//! This module provides a high-level drawing API that wraps the underlying
//! graphics backend (tiny-skia).

use std::sync::OnceLock;

use super::circle::Circle;
use super::color::Color;
use super::font::{Font, FontDatabase};
use super::point::Point;
use super::rect::Rect;
use super::text;

/// Text alignment options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextAlign {
    pub horizontal: HorizontalAlign,
    pub vertical: VerticalAlign,
}

/// Horizontal text alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HorizontalAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Vertical text alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerticalAlign {
    Top,
    #[default]
    Baseline,
    Middle,
    Bottom,
}

/// Fill rule for complex paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

/// Line cap style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

/// Line join style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

/// A color stop for gradients.
#[derive(Debug, Clone, Copy)]
pub struct ColorStop {
    pub offset: f32,
    pub color: Color,
}

/// A linear gradient.
#[derive(Debug, Clone)]
pub struct LinearGradient {
    pub start: Point,
    pub end: Point,
    pub stops: Vec<ColorStop>,
}

impl LinearGradient {
    pub fn new(start: Point, end: Point) -> Self {
        Self {
            start,
            end,
            stops: Vec::new(),
        }
    }

    pub fn add_stop(&mut self, offset: f32, color: Color) {
        self.stops.push(ColorStop { offset, color });
    }
}

/// A radial gradient.
#[derive(Debug, Clone)]
pub struct RadialGradient {
    pub center1: Point,
    pub radius1: f32,
    pub center2: Point,
    pub radius2: f32,
    pub stops: Vec<ColorStop>,
}

impl RadialGradient {
    pub fn new(center: Point, inner_radius: f32, outer_radius: f32) -> Self {
        Self {
            center1: center,
            radius1: inner_radius,
            center2: center,
            radius2: outer_radius,
            stops: Vec::new(),
        }
    }

    pub fn add_stop(&mut self, offset: f32, color: Color) {
        self.stops.push(ColorStop { offset, color });
    }
}

/// Color or gradient that shapes and text are filled with.
#[derive(Debug, Clone)]
enum Fill {
    Solid(Color),
    Linear(LinearGradient),
    Radial(RadialGradient),
}

fn to_skia_color(color: Color) -> Option<tiny_skia::Color> {
    tiny_skia::Color::from_rgba(color.red, color.green, color.blue, color.alpha)
}

/// Converts gradient stops, with their offsets mapped by `offset`.
fn to_skia_stops(stops: &[ColorStop], offset: impl Fn(f32) -> f32) -> Vec<tiny_skia::GradientStop> {
    stops
        .iter()
        .filter_map(|stop| {
            let color = to_skia_color(stop.color)?;
            Some(tiny_skia::GradientStop::new(offset(stop.offset), color))
        })
        .collect()
}

impl Fill {
    /// Returns the paint, or `None` if a gradient has no extent or no stops.
    fn paint(&self) -> Option<tiny_skia::Paint<'static>> {
        let shader = match self {
            Self::Solid(color) => tiny_skia::Shader::SolidColor(
                to_skia_color(*color).unwrap_or(tiny_skia::Color::BLACK),
            ),
            Self::Linear(gradient) => tiny_skia::LinearGradient::new(
                tiny_skia::Point::from_xy(gradient.start.x, gradient.start.y),
                tiny_skia::Point::from_xy(gradient.end.x, gradient.end.y),
                to_skia_stops(&gradient.stops, |offset| offset),
                tiny_skia::SpreadMode::Pad,
                tiny_skia::Transform::identity(),
            )?,
            Self::Radial(gradient) => {
                // The backend has no inner radius, so start the stops there.
                let inner = (gradient.radius1 / gradient.radius2).clamp(0.0, 1.0);
                tiny_skia::RadialGradient::new(
                    tiny_skia::Point::from_xy(gradient.center1.x, gradient.center1.y),
                    tiny_skia::Point::from_xy(gradient.center2.x, gradient.center2.y),
                    gradient.radius2,
                    to_skia_stops(&gradient.stops, |offset| inner + offset * (1.0 - inner)),
                    tiny_skia::SpreadMode::Pad,
                    tiny_skia::Transform::identity(),
                )?
            }
        };
        Some(tiny_skia::Paint {
            shader,
            anti_alias: true,
            ..Default::default()
        })
    }
}

/// Text metrics returned from measuring text.
#[derive(Debug, Clone, Copy, Default)]
pub struct TextMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub width: f32,
    pub height: f32,
}

/// Font metrics.
#[derive(Debug, Clone, Copy, Default)]
pub struct FontMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub height: f32,
    pub leading: f32,
}

/// Corner radii for rounded rectangles.
#[derive(Debug, Clone, Copy, Default)]
pub struct CornerRadii {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl CornerRadii {
    pub const fn new(radius: f32) -> Self {
        Self {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }

    pub const fn with_values(
        top_left: f32,
        top_right: f32,
        bottom_right: f32,
        bottom_left: f32,
    ) -> Self {
        Self {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }
}

/// The canvas provides 2D drawing operations.
///
/// This is a wrapper around the underlying graphics backend (tiny-skia)
/// providing a similar API to the Cairo-based C++ version.
pub struct Canvas {
    pixmap: tiny_skia::Pixmap,
    path_builder: Option<tiny_skia::PathBuilder>,
    state: CanvasState,
    save_stack: Vec<CanvasState>,
    clip_mask: Option<ClipMask>,
}

/// The part of a canvas that is saved and restored.
#[derive(Clone)]
struct CanvasState {
    fill: Fill,
    fill_rule: tiny_skia::FillRule,
    stroke_color: Color,
    stroke: tiny_skia::Stroke,
    text_align: TextAlign,
    transform: tiny_skia::Transform,
    font: Option<Font>,
    /// The face for `font`, once it has been looked up.
    primary_face: OnceLock<Option<fontdb::ID>>,
    font_size: f32,
    clip_rect: Option<Rect>,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            fill: Fill::Solid(Color::new(0.0, 0.0, 0.0, 1.0)),
            fill_rule: tiny_skia::FillRule::Winding,
            stroke_color: Color::new(0.0, 0.0, 0.0, 1.0),
            stroke: tiny_skia::Stroke::default(),
            text_align: TextAlign::default(),
            transform: tiny_skia::Transform::identity(),
            font: None,
            primary_face: OnceLock::new(),
            font_size: 12.0,
            clip_rect: None,
        }
    }
}

/// The mask for a clip rectangle, kept for the drawing calls that follow.
struct ClipMask {
    rect: Rect,
    transform: tiny_skia::Transform,
    mask: tiny_skia::Mask,
}

/// How a clip rectangle affects something to be drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clipping {
    /// All of it is visible.
    None,
    /// Some of it may be visible, use the clip mask.
    Mask,
    /// Nothing of it is visible.
    All,
}

/// Bezier control points at this distance from the ends, relative to the
/// radius, make a quarter of a circle.
const QUARTER_CIRCLE: f32 = 0.552_284_8;

impl Canvas {
    /// Creates a new canvas with the given dimensions.
    pub fn new(width: u32, height: u32) -> Option<Self> {
        tiny_skia::Pixmap::new(width, height).map(Self::from_pixmap)
    }

    /// Creates a canvas from an existing pixmap.
    pub fn from_pixmap(pixmap: tiny_skia::Pixmap) -> Self {
        Self {
            pixmap,
            path_builder: None,
            state: CanvasState::default(),
            save_stack: Vec::new(),
            clip_mask: None,
        }
    }

    /// Returns the width of the canvas.
    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    /// Returns the height of the canvas.
    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    /// Returns the underlying pixmap.
    pub fn pixmap(&self) -> &tiny_skia::Pixmap {
        &self.pixmap
    }

    /// Returns a mutable reference to the underlying pixmap.
    pub fn pixmap_mut(&mut self) -> &mut tiny_skia::Pixmap {
        &mut self.pixmap
    }

    // --- Transforms ---

    /// Translates the canvas.
    pub fn translate(&mut self, p: Point) {
        self.state.transform = self.state.transform.pre_translate(p.x, p.y);
    }

    /// Rotates the canvas by the given angle in radians.
    pub fn rotate(&mut self, radians: f32) {
        self.state.transform = self.state.transform.pre_rotate(radians.to_degrees());
    }

    /// Scales the canvas.
    pub fn scale(&mut self, sx: f32, sy: f32) {
        self.state.transform = self.state.transform.pre_scale(sx, sy);
    }

    /// Resets the transform to identity, discarding any accumulated
    /// translate/rotate/scale. Used to establish a clean base transform
    /// (e.g. a HiDPI scale factor) at the start of a frame.
    pub fn reset_transform(&mut self) {
        self.state.transform = tiny_skia::Transform::identity();
    }

    // --- Paths ---

    /// Begins a new path.
    pub fn begin_path(&mut self) {
        self.path_builder = Some(tiny_skia::PathBuilder::new());
    }

    /// Closes the current path.
    pub fn close_path(&mut self) {
        if let Some(ref mut pb) = self.path_builder {
            pb.close();
        }
    }

    /// Moves to a point.
    pub fn move_to(&mut self, p: Point) {
        if let Some(ref mut pb) = self.path_builder {
            pb.move_to(p.x, p.y);
        }
    }

    /// Draws a line to a point.
    pub fn line_to(&mut self, p: Point) {
        if let Some(ref mut pb) = self.path_builder {
            pb.line_to(p.x, p.y);
        }
    }

    /// Draws a quadratic Bezier curve to `to`, using `ctrl` as the
    /// control point. Added for `support::math`'s radical-sign hook (the
    /// first caller needing a real curve rather than the straight-line-only
    /// paths every other element in this codebase has used so far).
    pub fn quad_to(&mut self, ctrl: Point, to: Point) {
        if let Some(ref mut pb) = self.path_builder {
            pb.quad_to(ctrl.x, ctrl.y, to.x, to.y);
        }
    }

    /// Draws a cubic Bezier curve to `to`, using `ctrl1`/`ctrl2` as the
    /// two control points. See `quad_to`'s doc comment for why this
    /// exists now.
    pub fn cubic_to(&mut self, ctrl1: Point, ctrl2: Point, to: Point) {
        if let Some(ref mut pb) = self.path_builder {
            pb.cubic_to(ctrl1.x, ctrl1.y, ctrl2.x, ctrl2.y, to.x, to.y);
        }
    }

    /// Draws an arc of a circle, connected to the current point by a line.
    ///
    /// Angles are in radians, from the positive x axis towards the positive y
    /// axis. The arc goes from `start_angle` in the direction of growing
    /// angles, or of falling ones if `ccw` is set, until it reaches `end_angle`.
    /// It is a full circle if the angles are at least a full turn apart.
    pub fn arc(&mut self, center: Point, radius: f32, start_angle: f32, end_angle: f32, ccw: bool) {
        use std::f32::consts::{FRAC_PI_2, TAU};

        let Some(ref mut pb) = self.path_builder else {
            return;
        };
        let direction = if ccw { -1.0 } else { 1.0 };
        let sweep = (end_angle - start_angle) * direction;
        let sweep = direction
            * if sweep >= TAU {
                TAU
            } else {
                sweep.rem_euclid(TAU)
            };

        let at = |angle: f32| {
            let (sin, cos) = angle.sin_cos();
            (center.x + radius * cos, center.y + radius * sin)
        };
        let (x, y) = at(start_angle);
        if pb.is_empty() {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }

        // One curve for every quarter of a circle
        let segments = (sweep.abs() / FRAC_PI_2 - 1e-4).ceil().max(0.0) as usize;
        let step = sweep / segments.max(1) as f32;
        let handle = 4.0 / 3.0 * (step / 4.0).tan() * radius;
        for i in 0..segments {
            let (from, to) = (
                start_angle + step * i as f32,
                start_angle + step * (i + 1) as f32,
            );
            let ((x1, y1), (x2, y2)) = (at(from), at(to));
            pb.cubic_to(
                x1 - handle * from.sin(),
                y1 + handle * from.cos(),
                x2 + handle * to.sin(),
                y2 - handle * to.cos(),
                x2,
                y2,
            );
        }
    }

    /// Adds a rectangle to the path.
    ///
    /// Does nothing if the right or bottom edge comes before the opposite one.
    pub fn add_rect(&mut self, r: Rect) {
        let rect = tiny_skia::Rect::from_ltrb(r.left, r.top, r.right, r.bottom);
        if let (Some(pb), Some(rect)) = (&mut self.path_builder, rect) {
            pb.push_rect(rect);
        }
    }

    /// Adds a rounded rectangle to the path.
    pub fn add_round_rect(&mut self, r: Rect, radius: f32) {
        self.add_round_rect_varying(r, CornerRadii::new(radius));
    }

    /// Adds a rounded rectangle with varying corner radii.
    ///
    /// The radii are reduced, all by the same factor, if they don't fit into
    /// the rectangle. Does nothing if the right or bottom edge comes before the
    /// opposite one.
    pub fn add_round_rect_varying(&mut self, r: Rect, radii: CornerRadii) {
        let (width, height) = (r.width(), r.height());
        let Some(ref mut pb) = self.path_builder else {
            return;
        };
        if width < 0.0 || height < 0.0 {
            return;
        }

        let [tl, tr, br, bl] = [
            radii.top_left,
            radii.top_right,
            radii.bottom_right,
            radii.bottom_left,
        ]
        .map(|radius| radius.max(0.0));
        let fit = [
            (width, tl + tr),
            (width, bl + br),
            (height, tl + bl),
            (height, tr + br),
        ]
        .into_iter()
        .filter(|&(side, needed)| needed > side)
        .map(|(side, needed)| side / needed)
        .fold(1.0, f32::min);
        let [tl, tr, br, bl] = [tl, tr, br, bl].map(|radius| radius * fit);
        // Distance of the control points from the corner of the rectangle
        let k = 1.0 - QUARTER_CIRCLE;

        // Start at top-left, after the corner
        pb.move_to(r.left + tl, r.top);

        // Top edge and top-right corner
        pb.line_to(r.right - tr, r.top);
        if tr > 0.0 {
            pb.cubic_to(
                r.right - tr * k,
                r.top,
                r.right,
                r.top + tr * k,
                r.right,
                r.top + tr,
            );
        }

        // Right edge and bottom-right corner
        pb.line_to(r.right, r.bottom - br);
        if br > 0.0 {
            pb.cubic_to(
                r.right,
                r.bottom - br * k,
                r.right - br * k,
                r.bottom,
                r.right - br,
                r.bottom,
            );
        }

        // Bottom edge and bottom-left corner
        pb.line_to(r.left + bl, r.bottom);
        if bl > 0.0 {
            pb.cubic_to(
                r.left + bl * k,
                r.bottom,
                r.left,
                r.bottom - bl * k,
                r.left,
                r.bottom - bl,
            );
        }

        // Left edge and top-left corner
        pb.line_to(r.left, r.top + tl);
        if tl > 0.0 {
            pb.cubic_to(
                r.left,
                r.top + tl * k,
                r.left + tl * k,
                r.top,
                r.left + tl,
                r.top,
            );
        }

        pb.close();
    }

    /// Adds a circle to the path.
    pub fn add_circle(&mut self, c: Circle) {
        if let Some(ref mut pb) = self.path_builder {
            pb.push_circle(c.center.x, c.center.y, c.radius);
        }
    }

    // --- Styles ---

    /// Sets the fill color.
    pub fn fill_style(&mut self, color: Color) {
        self.state.fill = Fill::Solid(color);
    }

    /// Fills with a linear gradient, until the next call of a fill style method.
    pub fn fill_linear_gradient(&mut self, gradient: LinearGradient) {
        self.state.fill = Fill::Linear(gradient);
    }

    /// Fills with a radial gradient, until the next call of a fill style method.
    pub fn fill_radial_gradient(&mut self, gradient: RadialGradient) {
        self.state.fill = Fill::Radial(gradient);
    }

    /// Sets which parts of a path that crosses itself are inside.
    pub fn fill_rule(&mut self, rule: FillRule) {
        self.state.fill_rule = match rule {
            FillRule::NonZero => tiny_skia::FillRule::Winding,
            FillRule::EvenOdd => tiny_skia::FillRule::EvenOdd,
        };
    }

    /// Sets the stroke color.
    pub fn stroke_style(&mut self, color: Color) {
        self.state.stroke_color = color;
    }

    /// Sets the line width.
    pub fn line_width(&mut self, width: f32) {
        self.state.stroke.width = width;
    }

    /// Sets the shape of the ends of lines.
    pub fn line_cap(&mut self, cap: LineCap) {
        self.state.stroke.line_cap = match cap {
            LineCap::Butt => tiny_skia::LineCap::Butt,
            LineCap::Round => tiny_skia::LineCap::Round,
            LineCap::Square => tiny_skia::LineCap::Square,
        };
    }

    /// Sets the shape of the corners of lines.
    pub fn line_join(&mut self, join: LineJoin) {
        self.state.stroke.line_join = match join {
            LineJoin::Miter => tiny_skia::LineJoin::Miter,
            LineJoin::Round => tiny_skia::LineJoin::Round,
            LineJoin::Bevel => tiny_skia::LineJoin::Bevel,
        };
    }

    // --- Drawing ---

    /// Determines how the clip rectangle affects something with the given
    /// bounds, and prepares the clip mask if that is needed.
    fn prepare_clip(&mut self, bounds: tiny_skia::Rect) -> Clipping {
        let Some(clip) = self.state.clip_rect else {
            return Clipping::None;
        };
        if clip.right <= clip.left
            || clip.bottom <= clip.top
            || bounds.right() <= clip.left
            || bounds.left() >= clip.right
            || bounds.bottom() <= clip.top
            || bounds.top() >= clip.bottom
        {
            return Clipping::All;
        }
        if bounds.left() >= clip.left
            && bounds.top() >= clip.top
            && bounds.right() <= clip.right
            && bounds.bottom() <= clip.bottom
        {
            return Clipping::None;
        }

        // Use the current content transform (not identity) so the mask
        // lines up with the same coordinate space as the paths it clips.
        // clip_rect is expressed in the same logical units as draw calls,
        // and at scale != 1.0 (HiDPI) identity would misalign the mask
        // against the physical-pixel-resolution pixmap.
        let transform = self.state.transform;
        let (width, height) = (self.pixmap.width(), self.pixmap.height());
        let reusable = self.clip_mask.as_ref().is_some_and(|cached| {
            cached.rect == clip
                && cached.transform == transform
                && (cached.mask.width(), cached.mask.height()) == (width, height)
        });
        if !reusable {
            let rect = tiny_skia::Rect::from_ltrb(clip.left, clip.top, clip.right, clip.bottom);
            let mask = tiny_skia::Mask::new(width, height);
            let (Some(rect), Some(mut mask)) = (rect, mask) else {
                return Clipping::All;
            };
            let path = tiny_skia::PathBuilder::from_rect(rect);
            mask.fill_path(&path, tiny_skia::FillRule::Winding, true, transform);
            self.clip_mask = Some(ClipMask {
                rect: clip,
                transform,
                mask,
            });
        }
        Clipping::Mask
    }

    fn fill_path(
        &mut self,
        path: &tiny_skia::Path,
        paint: &tiny_skia::Paint,
        rule: tiny_skia::FillRule,
    ) {
        let mask = match self.prepare_clip(path.bounds()) {
            Clipping::All => return,
            Clipping::None => None,
            Clipping::Mask => self.clip_mask.as_ref().map(|clip| &clip.mask),
        };
        self.pixmap
            .fill_path(path, paint, rule, self.state.transform, mask);
    }

    fn stroke_path(&mut self, path: &tiny_skia::Path) {
        // A miter can reach this far beyond the path.
        let stroke = &self.state.stroke;
        let reach = stroke.width * stroke.miter_limit.max(2.0) / 2.0;
        let bounds = path.bounds().outset(reach, reach);
        let mask = match bounds.map_or(Clipping::None, |bounds| self.prepare_clip(bounds)) {
            Clipping::All => return,
            Clipping::None => None,
            Clipping::Mask => self.clip_mask.as_ref().map(|clip| &clip.mask),
        };
        if let Some(paint) = Fill::Solid(self.state.stroke_color).paint() {
            let state = &self.state;
            self.pixmap
                .stroke_path(path, &paint, &state.stroke, state.transform, mask);
        }
    }

    /// Fills the current path.
    pub fn fill(&mut self) {
        let path = self.path_builder.take();
        self.fill_builder(path);
    }

    /// Fills the current path and preserves it.
    pub fn fill_preserve(&mut self) {
        self.fill_builder(self.path_builder.clone());
    }

    fn fill_builder(&mut self, builder: Option<tiny_skia::PathBuilder>) {
        let path = builder.and_then(|builder| builder.finish());
        if let (Some(path), Some(paint)) = (path, self.state.fill.paint()) {
            self.fill_path(&path, &paint, self.state.fill_rule);
        }
    }

    /// Strokes the current path.
    pub fn stroke(&mut self) {
        let path = self.path_builder.take();
        self.stroke_builder(path);
    }

    /// Strokes the current path and preserves it.
    pub fn stroke_preserve(&mut self) {
        self.stroke_builder(self.path_builder.clone());
    }

    fn stroke_builder(&mut self, builder: Option<tiny_skia::PathBuilder>) {
        if let Some(path) = builder.and_then(|builder| builder.finish()) {
            self.stroke_path(&path);
        }
    }

    // --- Rectangle shortcuts ---

    /// Fills a rectangle.
    pub fn fill_rect(&mut self, r: Rect) {
        self.begin_path();
        self.add_rect(r);
        self.fill();
    }

    /// Fills a rounded rectangle.
    pub fn fill_round_rect(&mut self, r: Rect, radius: f32) {
        self.begin_path();
        self.add_round_rect(r, radius);
        self.fill();
    }

    /// Strokes a rectangle.
    pub fn stroke_rect(&mut self, r: Rect) {
        self.begin_path();
        self.add_rect(r);
        self.stroke();
    }

    /// Strokes a rounded rectangle.
    pub fn stroke_round_rect(&mut self, r: Rect, radius: f32) {
        self.begin_path();
        self.add_round_rect(r, radius);
        self.stroke();
    }

    // --- State management ---

    /// Saves the current canvas state.
    pub fn save(&mut self) {
        self.save_stack.push(self.state.clone());
    }

    /// Restores the previously saved canvas state.
    pub fn restore(&mut self) {
        if let Some(state) = self.save_stack.pop() {
            self.state = state;
        }
    }

    /// Sets the clipping rectangle.
    pub fn set_clip_rect(&mut self, rect: Option<Rect>) {
        self.state.clip_rect = rect;
    }

    /// Gets the current clipping rectangle.
    pub fn clip_rect(&self) -> Option<Rect> {
        self.state.clip_rect
    }

    /// Intersects the current clip rect with the given rect.
    pub fn clip(&mut self, rect: Rect) {
        self.state.clip_rect = Some(match self.state.clip_rect {
            Some(existing) => existing
                .intersection(rect)
                .unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0)),
            None => rect,
        });
    }

    // --- Font and text ---

    /// Sets the current font.
    pub fn font(&mut self, font: Font) {
        self.state.font = Some(font);
        self.state.primary_face = OnceLock::new();
    }

    /// Sets the font size.
    pub fn font_size(&mut self, size: f32) {
        self.state.font_size = size;
    }

    /// Sets how text is placed relative to the position given to
    /// [`fill_text`](Self::fill_text).
    pub fn text_align(&mut self, align: TextAlign) {
        self.state.text_align = align;
    }

    /// Measures text width using the font system.
    pub fn measure_text(&self, text: &str) -> TextMetrics {
        let width = self.text_width(text);
        TextMetrics {
            ascent: self.state.font_size * 0.8,
            descent: self.state.font_size * 0.2,
            leading: self.state.font_size * 0.1,
            width,
            height: self.state.font_size,
        }
    }

    /// The currently selected font size (see [`Canvas::font_size`]) --
    /// `support::math`'s layout needs this back out to size a math run at
    /// exactly the font size the surrounding text run is using.
    pub fn current_font_size(&self) -> f32 {
        self.state.font_size
    }

    /// Real font metrics for the currently selected font (see
    /// [`Canvas::font`]), read from the actual resolved face's
    /// `hhea`/`OS/2` ascender/descender/line-gap -- unlike
    /// [`Canvas::measure_text`]'s `ascent`/`descent`, which are just fixed
    /// `0.8`/`0.2` fractions of `font_size` (fine for rough line-height
    /// bookkeeping, but not precise enough for `support::math`'s
    /// superscript/subscript clearance rules, which need the font's real
    /// x-height-relative geometry). Falls back to that same synthetic
    /// split if no face resolves at all (matching `text_width`'s own
    /// graceful-degradation convention).
    pub fn font_metrics(&self) -> FontMetrics {
        let fallback = FontMetrics {
            ascent: self.state.font_size * 0.8,
            descent: self.state.font_size * 0.2,
            height: self.state.font_size,
            leading: self.state.font_size * 0.1,
        };

        let metrics = self
            .primary_face()
            .and_then(|face| text::face_metrics(FontDatabase::system(), face));
        let Some(metrics) = metrics else {
            return fallback;
        };
        let size = self.state.font_size;
        FontMetrics {
            ascent: metrics.ascent * size,
            descent: metrics.descent * size,
            height: (metrics.ascent + metrics.descent + metrics.line_gap) * size,
            leading: metrics.line_gap * size,
        }
    }

    /// Returns the face for the canvas's currently selected font (see
    /// [`Canvas::font`]).
    fn primary_face(&self) -> Option<fontdb::ID> {
        let state = &self.state;
        *state
            .primary_face
            .get_or_init(|| text::primary_face(FontDatabase::system(), state.font.as_ref()))
    }

    /// Returns the width of the given text in pixels.
    pub fn text_width(&self, text: &str) -> f32 {
        text::face_text_width(self.primary_face(), text) * self.state.font_size
    }

    /// Returns how far the glyphs of `text` reach above and below the
    /// baseline, or `None` if there is nothing to see. Unlike
    /// [`font_metrics`](Self::font_metrics), this depends on the glyphs: an
    /// `x` is lower than an `h`, and has nothing below the baseline.
    pub fn ink_extent(&self, text: &str) -> Option<(f32, f32)> {
        let ink = text::ink(FontDatabase::system(), self.primary_face()?, text)?;
        let size = self.state.font_size;
        Some((ink.above * size, ink.below * size))
    }

    /// Returns the position in `text`, in characters, closest to `x`, which
    /// is relative to the start of the text. The opposite of
    /// [`text_width_to_position`](Self::text_width_to_position).
    pub fn text_position_at(&self, text: &str, x: f32) -> usize {
        // The widths grow with the position, so this can be a binary search.
        let count = text.chars().count();
        let (mut low, mut high) = (0, count);
        while low < high {
            let middle = (low + high) / 2;
            let left = self.text_width_to_position(text, middle);
            let right = self.text_width_to_position(text, middle + 1);
            if x < (left + right) / 2.0 {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        low
    }

    /// Returns the width of a substring (for cursor positioning).
    pub fn text_width_to_position(&self, text: &str, char_position: usize) -> f32 {
        if char_position == 0 || text.is_empty() {
            return 0.0;
        }

        self.text_width(&text[..text::byte_index(text, char_position)])
    }

    /// Fills text at the given position.
    ///
    /// The position is the left end of the baseline, unless
    /// [`text_align`](Self::text_align) says otherwise.
    ///
    /// Handles mixed-script text (e.g. English mixed with Korean/Japanese/
    /// Chinese) by resolving each character to a font that actually has a
    /// glyph for it, grouping consecutive same-font characters into runs. A
    /// single font rarely covers every script, so this is required for anything
    /// beyond the primary font's own coverage.
    pub fn fill_text(&mut self, text: &str, p: Point) {
        let font_db = FontDatabase::system();
        let Some(primary) = self.primary_face() else {
            return;
        };
        let Some(paint) = self.state.fill.paint() else {
            return;
        };

        let shaped = text::shape(font_db, primary, text);
        let size = self.state.font_size;
        let width = shaped.width.unwrap_or(0.0) * size;
        let x = match self.state.text_align.horizontal {
            HorizontalAlign::Left => p.x,
            HorizontalAlign::Center => p.x - width / 2.0,
            HorizontalAlign::Right => p.x - width,
        };
        let y = match self.state.text_align.vertical {
            VerticalAlign::Baseline => p.y,
            VerticalAlign::Top => p.y + self.font_metrics().ascent,
            VerticalAlign::Middle => {
                let metrics = self.font_metrics();
                p.y + (metrics.ascent - metrics.descent) / 2.0
            }
            VerticalAlign::Bottom => p.y - self.font_metrics().descent,
        };

        for glyph in &shaped.glyphs {
            let place = tiny_skia::Transform::from_row(
                size,
                0.0,
                0.0,
                size,
                x + glyph.x * size,
                y - glyph.y * size,
            );
            let outline = text::outline(font_db, glyph);
            if let Some(path) = outline.and_then(|path| (*path).clone().transform(place)) {
                self.fill_path(&path, &paint, tiny_skia::FillRule::Winding);
            }
        }
    }

    /// Clears the canvas with the given color.
    pub fn clear(&mut self, color: Color) {
        self.pixmap
            .fill(to_skia_color(color).unwrap_or(tiny_skia::Color::WHITE));
    }
}

/// A RAII guard that saves canvas state on creation and restores it on drop.
pub struct CanvasStateGuard<'a> {
    canvas: &'a mut Canvas,
}

impl<'a> CanvasStateGuard<'a> {
    pub fn new(canvas: &'a mut Canvas) -> Self {
        canvas.save();
        Self { canvas }
    }
}

impl<'a> Drop for CanvasStateGuard<'a> {
    fn drop(&mut self) {
        self.canvas.restore();
    }
}

impl<'a> std::ops::Deref for CanvasStateGuard<'a> {
    type Target = Canvas;

    fn deref(&self) -> &Self::Target {
        self.canvas
    }
}

impl<'a> std::ops::DerefMut for CanvasStateGuard<'a> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.canvas
    }
}

#[cfg(test)]
mod text_tests {
    use super::*;

    #[test]
    fn text_width_is_positive_for_non_latin_scripts() {
        let mut canvas = Canvas::new(400, 100).unwrap();
        canvas.font_size(24.0);

        for text in [
            "Hello",
            "안녕하세요",
            "こんにちは",
            "你好",
            "Hello 안녕 こんにちは",
        ] {
            let width = canvas.text_width(text);
            assert!(
                width > 0.0,
                "expected positive width for {text:?}, got {width}"
            );
        }
    }

    #[test]
    fn mixed_script_text_measures_wider_than_its_latin_prefix() {
        let mut canvas = Canvas::new(500, 100).unwrap();
        canvas.font_size(24.0);

        let latin_only_width = canvas.text_width("Hello ");
        let mixed_width = canvas.text_width("Hello 안녕");

        assert!(
            mixed_width > latin_only_width,
            "mixed-script text should measure wider than its Latin prefix alone"
        );
    }

    #[test]
    fn respects_explicitly_selected_font_family() {
        // `Canvas::font` was previously stored but never actually consulted
        // when querying/shaping - this would have queried plain
        // `fontdb::Family::SansSerif` regardless of what was set here.
        let mut canvas = Canvas::new(400, 100).unwrap();
        canvas.font(Font::monospace());
        canvas.font_size(24.0);

        let font_db = FontDatabase::system();
        let Some(primary) = canvas.primary_face() else {
            eprintln!("skipping: no monospace font installed on this system");
            return;
        };
        let Some(monospace_query_id) = font_db.inner().query(&fontdb::Query {
            families: &[fontdb::Family::Monospace],
            weight: fontdb::Weight(400),
            stretch: fontdb::Stretch::Normal,
            style: fontdb::Style::Normal,
        }) else {
            eprintln!("skipping: no monospace font installed on this system");
            return;
        };
        assert_eq!(
            primary, monospace_query_id,
            "selecting a monospace font should actually query for one"
        );
    }

    #[test]
    fn quad_to_and_cubic_to_actually_extend_the_current_path() {
        let mut canvas = Canvas::new(200, 200).unwrap();
        canvas.begin_path();
        canvas.move_to(Point::new(10.0, 10.0));
        canvas.quad_to(Point::new(50.0, 10.0), Point::new(50.0, 50.0));
        canvas.cubic_to(
            Point::new(50.0, 90.0),
            Point::new(90.0, 90.0),
            Point::new(90.0, 50.0),
        );
        canvas.close_path();
        canvas.fill_style(Color::new(0.0, 0.0, 0.0, 1.0));
        canvas.fill();

        let path_builder = canvas.path_builder.take();
        assert!(
            path_builder.is_none(),
            "fill() should have consumed/cleared the in-progress path"
        );

        // Re-check bounds via a fresh path built the same way, since
        // `fill()` already consumed the one above -- `quad_to`/`cubic_to`
        // are no-ops if `path_builder` is `None` (mirroring `line_to`'s
        // own guard), so this also confirms they aren't silently dropped.
        canvas.begin_path();
        canvas.move_to(Point::new(10.0, 10.0));
        canvas.quad_to(Point::new(50.0, 10.0), Point::new(50.0, 50.0));
        canvas.cubic_to(
            Point::new(50.0, 90.0),
            Point::new(90.0, 90.0),
            Point::new(90.0, 50.0),
        );
        let path = canvas
            .path_builder
            .as_ref()
            .unwrap()
            .clone()
            .finish()
            .expect("path should be buildable");
        let bounds = path.bounds();
        assert!(
            bounds.width() > 1.0 && bounds.height() > 1.0,
            "expected a real, non-degenerate curved path, got {bounds:?}"
        );
    }

    #[test]
    fn font_metrics_returns_real_face_data_not_just_the_synthetic_fallback() {
        let mut canvas = Canvas::new(400, 100).unwrap();
        canvas.font(Font::sans_serif());
        canvas.font_size(20.0);

        if canvas.primary_face().is_none() {
            eprintln!("skipping: no sans-serif font installed on this system");
            return;
        }

        let metrics = canvas.font_metrics();
        assert!(
            metrics.ascent > 0.0,
            "expected a positive real ascent, got {}",
            metrics.ascent
        );
        assert!(
            metrics.descent > 0.0,
            "expected a positive real descent, got {}",
            metrics.descent
        );
        // Not a strict requirement of every real font, but the synthetic
        // fallback is exactly `font_size * 0.8` / `* 0.2` -- if a real face
        // resolved, its ascent/descent split need not match that ratio
        // exactly, so just confirm this isn't silently returning the
        // fallback's *exact* values by coincidence every time.
        assert_ne!(
            (metrics.ascent, metrics.descent),
            (20.0 * 0.8, 20.0 * 0.2),
            "got exactly the synthetic fallback values -- font_metrics may not be reading the real face"
        );
    }

    #[test]
    fn current_font_size_reflects_the_last_set_size() {
        let mut canvas = Canvas::new(100, 100).unwrap();
        canvas.font_size(31.0);
        assert_eq!(canvas.current_font_size(), 31.0);
    }

    const BLACK: Color = Color::new(0.0, 0.0, 0.0, 1.0);

    /// Alpha of a pixel, from 0 to 255.
    fn alpha(canvas: &Canvas, x: u32, y: u32) -> u8 {
        canvas.pixmap().pixel(x, y).unwrap().alpha()
    }

    /// The leftmost and the topmost painted pixel, and those after the last.
    fn painted(canvas: &Canvas) -> Option<(u32, u32, u32, u32)> {
        let width = canvas.width();
        let pixels = canvas.pixmap().pixels().iter().zip(0..);
        pixels
            .filter(|(pixel, _)| pixel.alpha() > 0)
            .map(|(_, i)| (i % width, i / width))
            .fold(None, |area, (x, y)| {
                let (l, t, r, b) = area.unwrap_or((x, y, x, y));
                Some((l.min(x), t.min(y), r.max(x + 1), b.max(y + 1)))
            })
    }

    #[test]
    fn restore_brings_back_the_font() {
        let mut canvas = Canvas::new(10, 10).unwrap();
        canvas.font(Font::monospace());
        let width = canvas.text_width("iiiiii");
        canvas.save();
        canvas.font(Font::sans_serif());
        let _ = canvas.text_width("iiiiii");
        canvas.restore();
        assert_eq!(canvas.text_width("iiiiii"), width);
        assert_eq!(canvas.state.font, Some(Font::monospace()));
    }

    #[test]
    fn clipping_limits_what_is_drawn() {
        let mut canvas = Canvas::new(40, 40).unwrap();
        canvas.fill_style(BLACK);
        canvas.clip(Rect::new(10.0, 10.0, 20.0, 20.0));
        canvas.fill_rect(Rect::new(0.0, 0.0, 40.0, 40.0));
        assert_eq!(painted(&canvas), Some((10, 10, 20, 20)));

        // The mask must not be reused for another transform or rectangle.
        canvas.clear(Color::new(0.0, 0.0, 0.0, 0.0));
        canvas.scale(2.0, 2.0);
        canvas.fill_rect(Rect::new(0.0, 0.0, 40.0, 40.0));
        assert_eq!(painted(&canvas), Some((20, 20, 40, 40)));

        canvas.clear(Color::new(0.0, 0.0, 0.0, 0.0));
        canvas.clip(Rect::new(30.0, 30.0, 40.0, 40.0));
        canvas.fill_rect(Rect::new(0.0, 0.0, 40.0, 40.0));
        assert_eq!(painted(&canvas), None, "nothing is left of the clip area");
    }

    #[test]
    fn inverted_rectangles_draw_nothing() {
        let mut canvas = Canvas::new(20, 20).unwrap();
        canvas.fill_style(BLACK);
        canvas.fill_rect(Rect::new(10.0, 10.0, 5.0, 15.0));
        canvas.fill_round_rect(Rect::new(10.0, 10.0, 5.0, 15.0), 3.0);
        assert_eq!(painted(&canvas), None);
    }

    #[test]
    fn round_corners_are_circular_and_fit_the_rectangle() {
        let mut round = Canvas::new(40, 40).unwrap();
        round.fill_style(BLACK);
        // Far too large a radius makes a circle of a square.
        round.fill_round_rect(Rect::new(4.0, 4.0, 36.0, 36.0), 100.0);
        let mut circle = Canvas::new(40, 40).unwrap();
        circle.fill_style(BLACK);
        circle.begin_path();
        circle.add_circle(Circle::new(Point::new(20.0, 20.0), 16.0));
        circle.fill();
        for y in 0..40 {
            for x in 0..40 {
                let difference = alpha(&round, x, y).abs_diff(alpha(&circle, x, y));
                assert!(difference < 32, "{difference} at {x}, {y}");
            }
        }
    }

    #[test]
    fn arcs_follow_the_circle() {
        use std::f32::consts::{FRAC_PI_2, PI, TAU};

        let bounds = |start: f32, end: f32, ccw: bool| {
            let mut canvas = Canvas::new(100, 100).unwrap();
            canvas.begin_path();
            canvas.arc(Point::new(50.0, 50.0), 40.0, start, end, ccw);
            let path = canvas.path_builder.unwrap().finish().unwrap();
            let b = path.compute_tight_bounds().unwrap();
            [b.left(), b.top(), b.right(), b.bottom()].map(|v| v.round() as i32)
        };
        assert_eq!(bounds(0.0, FRAC_PI_2, false), [50, 50, 90, 90]);
        assert_eq!(bounds(0.0, FRAC_PI_2, true), [10, 10, 90, 90]);
        assert_eq!(bounds(FRAC_PI_2, 0.0, true), [50, 50, 90, 90]);
        assert_eq!(bounds(PI, TAU, false), [10, 10, 90, 50]);
        assert_eq!(bounds(0.0, TAU, false), [10, 10, 90, 90]);
    }

    #[test]
    fn gradients_fill_from_the_first_to_the_last_stop() {
        let mut gradient = LinearGradient::new(Point::new(0.0, 0.0), Point::new(100.0, 0.0));
        gradient.add_stop(0.0, Color::new(1.0, 0.0, 0.0, 1.0));
        gradient.add_stop(1.0, Color::new(0.0, 0.0, 1.0, 1.0));
        let mut canvas = Canvas::new(100, 10).unwrap();
        canvas.fill_linear_gradient(gradient);
        canvas.fill_rect(Rect::new(0.0, 0.0, 100.0, 10.0));
        let pixel = |x| canvas.pixmap().pixel(x, 5).unwrap();
        assert!(pixel(1).red() > 245 && pixel(1).blue() < 10);
        assert!(pixel(50).red().abs_diff(pixel(50).blue()) < 10);
        assert!(pixel(98).red() < 10 && pixel(98).blue() > 245);

        // The first color reaches up to the inner radius.
        let mut gradient = RadialGradient::new(Point::new(50.0, 50.0), 20.0, 40.0);
        gradient.add_stop(0.0, Color::new(1.0, 0.0, 0.0, 1.0));
        gradient.add_stop(1.0, Color::new(0.0, 0.0, 1.0, 1.0));
        let mut canvas = Canvas::new(100, 100).unwrap();
        canvas.fill_radial_gradient(gradient);
        canvas.fill_rect(Rect::new(0.0, 0.0, 100.0, 100.0));
        let pixel = |x| canvas.pixmap().pixel(x, 50).unwrap();
        assert_eq!((pixel(65).red(), pixel(65).blue()), (255, 0));
        assert!(pixel(80).red().abs_diff(pixel(80).blue()) < 16);
        assert_eq!((pixel(95).red(), pixel(95).blue()), (0, 255));
    }

    #[test]
    fn line_caps_and_fill_rule_are_applied() {
        let mut canvas = Canvas::new(40, 20).unwrap();
        canvas.line_width(10.0);
        canvas.line_cap(LineCap::Square);
        canvas.begin_path();
        canvas.move_to(Point::new(10.0, 10.0));
        canvas.line_to(Point::new(30.0, 10.0));
        canvas.stroke();
        assert_eq!(painted(&canvas), Some((5, 5, 35, 15)));

        for (rule, inside) in [(FillRule::NonZero, 255), (FillRule::EvenOdd, 0)] {
            let mut canvas = Canvas::new(40, 40).unwrap();
            canvas.fill_rule(rule);
            canvas.begin_path();
            canvas.add_rect(Rect::new(0.0, 0.0, 40.0, 40.0));
            canvas.add_rect(Rect::new(10.0, 10.0, 30.0, 30.0));
            canvas.fill();
            assert_eq!(alpha(&canvas, 20, 20), inside);
        }
    }

    #[test]
    fn text_is_placed_as_aligned() {
        let draw = |horizontal, vertical| {
            let mut canvas = Canvas::new(200, 200).unwrap();
            canvas.font_size(40.0);
            canvas.text_align(TextAlign {
                horizontal,
                vertical,
            });
            canvas.fill_text("HH", Point::new(100.0, 100.0));
            painted(&canvas)
        };
        let Some(left) = draw(HorizontalAlign::Left, VerticalAlign::Baseline) else {
            eprintln!("skipping: no sans-serif font installed on this system");
            return;
        };
        assert!(left.0 >= 100 && left.3 <= 101);
        let right = draw(HorizontalAlign::Right, VerticalAlign::Top).unwrap();
        assert!(right.2 <= 101 && right.1 >= 100);
        let center = draw(HorizontalAlign::Center, VerticalAlign::Middle).unwrap();
        assert!((center.0 + center.2).abs_diff(200) <= 3);
        assert!(center.1 < 100 && center.3 > 100);
        let bottom = draw(HorizontalAlign::Left, VerticalAlign::Bottom).unwrap();
        assert!(bottom.3 < 100);
    }
}
