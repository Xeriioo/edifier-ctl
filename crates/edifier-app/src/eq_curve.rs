//! Response curve drawn above the EQ faders, and its transition between two settings.
//!
//! The curve is a Catmull-Rom spline through the nine band gains, so it reads as a frequency
//! response rather than a bar chart. Its points sit exactly above the fader columns.

use std::time::{Duration, Instant};

use gpui_kit::*;

pub const BANDS: usize = 9;
/// Width of one fader column; the curve's first and last points sit at half of it.
pub const COLUMN_WIDTH: f32 = 36.;
const RANGE_DB: f32 = 3.;
const TRANSITION: Duration = Duration::from_millis(240);

/// Interpolates the drawn gains toward the target, restarting from the currently drawn shape when
/// the target changes mid-transition so the curve never jumps.
#[derive(Debug)]
pub struct CurveMotion {
    from: [f32; BANDS],
    to: [f32; BANDS],
    started: Instant,
}

impl Default for CurveMotion {
    fn default() -> Self {
        Self {
            from: [0.; BANDS],
            to: [0.; BANDS],
            started: Instant::now().checked_sub(TRANSITION).unwrap_or_else(Instant::now),
        }
    }
}

impl CurveMotion {
    /// Gains to draw now, and whether another frame is needed.
    pub fn sample(&mut self, target: [f32; BANDS], animate: bool) -> ([f32; BANDS], bool) {
        let now = Instant::now();
        if target.map(f32::to_bits) != self.to.map(f32::to_bits) {
            self.from = if animate { self.at(now) } else { target };
            self.to = target;
            self.started = now;
        }
        let t = progress(now.saturating_duration_since(self.started));
        (self.at(now), t < 1.)
    }

    fn at(&self, now: Instant) -> [f32; BANDS] {
        let t = ease_out_cubic(progress(now.saturating_duration_since(self.started)));
        std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * t)
    }
}

fn progress(elapsed: Duration) -> f32 {
    (elapsed.as_secs_f32() / TRANSITION.as_secs_f32()).clamp(0., 1.)
}

fn ease_out_cubic(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

/// Point of band `i` inside `bounds`, gains in dB.
pub fn point_at(bounds: Bounds<Pixels>, i: usize, db: f32) -> Point<Pixels> {
    let half = px(COLUMN_WIDTH / 2.);
    #[allow(clippy::cast_precision_loss)] // i < 9
    let x = bounds.left() + half + (bounds.size.width - half * 2.) * (i as f32 / (BANDS - 1) as f32);
    let y = bounds.top() + bounds.size.height * (0.5 - db.clamp(-RANGE_DB, RANGE_DB) / (2. * RANGE_DB) * 0.84);
    point(x, y)
}

/// Bezier control points of the Catmull-Rom segment from `i` to `i + 1`.
fn controls(p: &[Point<Pixels>], i: usize) -> (Point<Pixels>, Point<Pixels>) {
    let prev = p[i.saturating_sub(1)];
    let next = p[(i + 2).min(p.len() - 1)];
    let c1 = p[i] + (p[i + 1] - prev) / 6.;
    let c2 = p[i + 1] - (next - p[i]) / 6.;
    (c1, c2)
}

/// Paints the curve, the area under it and the 0 dB line.
pub fn paint(bounds: Bounds<Pixels>, gains: [f32; BANDS], line: Hsla, fill: Hsla, axis: Hsla, window: &mut Window) {
    let zero_y = point_at(bounds, 0, 0.).y;
    let half = px(COLUMN_WIDTH / 2.);
    let mut axis_path = PathBuilder::stroke(px(1.));
    axis_path.move_to(point(bounds.left() + half, zero_y));
    axis_path.line_to(point(bounds.right() - half, zero_y));
    if let Ok(path) = axis_path.build() {
        window.paint_path(path, axis);
    }

    let points: Vec<_> = (0..BANDS).map(|i| point_at(bounds, i, gains[i])).collect();
    // The area between the curve and the 0 dB line: boosts fill above it, cuts below it, and a
    // flat setting is just the line.
    let mut area = PathBuilder::fill();
    area.move_to(point(points[0].x, zero_y));
    area.line_to(points[0]);
    let mut stroke = PathBuilder::stroke(px(2.));
    stroke.move_to(points[0]);
    for i in 0..BANDS - 1 {
        let (c1, c2) = controls(&points, i);
        area.cubic_bezier_to(points[i + 1], c1, c2);
        stroke.cubic_bezier_to(points[i + 1], c1, c2);
    }
    area.line_to(point(points[BANDS - 1].x, zero_y));
    area.close();
    if let Ok(path) = area.build() {
        window.paint_path(path, fill);
    }
    if let Ok(path) = stroke.build() {
        window.paint_path(path, line);
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's glob import brings its own `test` attribute.
    use gpui_kit::{Bounds, Pixels, point, px, size};

    use super::{BANDS, CurveMotion, TRANSITION, point_at};

    fn bounds() -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(0.)), size(px(324.), px(100.)))
    }

    #[test]
    fn points_align_with_fader_columns() {
        let b = bounds();
        assert_eq!(point_at(b, 0, 0.).x, px(18.));
        assert_eq!(point_at(b, 8, 0.).x, px(306.));
        assert_eq!(point_at(b, 4, 0.).y, px(50.));
        assert!(point_at(b, 0, 3.).y < point_at(b, 0, 0.).y, "boost draws above the axis");
    }

    #[test]
    fn motion_snaps_without_animation_and_settles_with_it() {
        let mut m = CurveMotion::default();
        let target = [1.; BANDS];
        let (now, _) = m.sample(target, false);
        assert_eq!(now, target);

        let mut m = CurveMotion::default();
        let (first, running) = m.sample(target, true);
        assert!(running);
        assert!(first[0] < 1.);
        m.started -= TRANSITION;
        assert_eq!(m.sample(target, true), (target, false));
    }
}
