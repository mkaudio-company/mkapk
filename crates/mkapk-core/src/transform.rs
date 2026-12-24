//! 2D affine transforms.
use core::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use crate::geometry::Point;

const TWO_PI: f32 = 2.0 * PI;

/// `core` has no trigonometry without `std`, so this reduces the angle to
/// `0..=PI/4`, where a short Taylor series is exact to `f32` precision.
pub(crate) fn sin_cos(x: f32) -> (f32, f32) {
    let mut theta = x % TWO_PI;
    if theta < 0.0 {
        theta += TWO_PI;
    }

    let (sign_sin, sign_cos, y) = if theta <= FRAC_PI_2 {
        (1.0, 1.0, theta)
    } else if theta <= PI {
        (1.0, -1.0, PI - theta)
    } else if theta <= 3.0 * FRAC_PI_2 {
        (-1.0, -1.0, theta - PI)
    } else {
        (-1.0, 1.0, TWO_PI - theta)
    };

    let (sin, cos) = if y <= FRAC_PI_4 {
        taylor_sin_cos(y)
    } else {
        let (sin, cos) = taylor_sin_cos(FRAC_PI_2 - y);
        (cos, sin)
    };
    (sign_sin * sin, sign_cos * cos)
}

fn taylor_sin_cos(y: f32) -> (f32, f32) {
    let y2 = y * y;
    let sin = y * (1.0 - y2 / 6.0 * (1.0 - y2 / 20.0 * (1.0 - y2 / 42.0 * (1.0 - y2 / 72.0))));
    let cos = 1.0 - y2 / 2.0 * (1.0 - y2 / 12.0 * (1.0 - y2 / 30.0 * (1.0 - y2 / 56.0)));
    (sin, cos)
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Transform {
    pub(crate) m11: f32,
    pub(crate) m12: f32,
    pub(crate) m21: f32,
    pub(crate) m22: f32,
    pub(crate) m31: f32,
    pub(crate) m32: f32,
}

impl Transform {
    pub const fn identity() -> Self {
        Self {
            m11: 1.0,
            m12: 0.0,
            m21: 0.0,
            m22: 1.0,
            m31: 0.0,
            m32: 0.0,
        }
    }

    pub const fn translate(tx: f32, ty: f32) -> Self {
        Self {
            m11: 1.0,
            m12: 0.0,
            m21: 0.0,
            m22: 1.0,
            m31: tx,
            m32: ty,
        }
    }

    pub const fn scale(sx: f32, sy: f32) -> Self {
        Self {
            m11: sx,
            m12: 0.0,
            m21: 0.0,
            m22: sy,
            m31: 0.0,
            m32: 0.0,
        }
    }

    pub fn rotate(angle_rad: f32) -> Self {
        let (sin, cos) = sin_cos(angle_rad);
        Self {
            m11: cos,
            m12: sin,
            m21: -sin,
            m22: cos,
            m31: 0.0,
            m32: 0.0,
        }
    }

    /// Applies `self` first and `other` second.
    pub fn then(&self, other: &Transform) -> Self {
        Self {
            m11: self.m11 * other.m11 + self.m12 * other.m21,
            m12: self.m11 * other.m12 + self.m12 * other.m22,
            m21: self.m21 * other.m11 + self.m22 * other.m21,
            m22: self.m21 * other.m12 + self.m22 * other.m22,
            m31: self.m31 * other.m11 + self.m32 * other.m21 + other.m31,
            m32: self.m31 * other.m12 + self.m32 * other.m22 + other.m32,
        }
    }

    /// The transform that undoes this one, or `None` if it flattens everything
    /// onto a line or a point.
    pub fn invert(&self) -> Option<Self> {
        let det = self.m11 * self.m22 - self.m12 * self.m21;
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        Some(Self {
            m11: self.m22 / det,
            m12: -self.m12 / det,
            m21: -self.m21 / det,
            m22: self.m11 / det,
            m31: (self.m21 * self.m32 - self.m22 * self.m31) / det,
            m32: (self.m12 * self.m31 - self.m11 * self.m32) / det,
        })
    }

    pub fn apply(&self, point: Point<f32>) -> Point<f32> {
        Point::new(
            self.m11 * point.x + self.m21 * point.y + self.m31,
            self.m12 * point.x + self.m22 * point.y + self.m32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Pointf;

    #[test]
    fn identity_transform() {
        let t = Transform::identity();
        assert_eq!(t.apply(Pointf::new(3.0, 4.0)), Pointf::new(3.0, 4.0));
    }

    #[test]
    fn translate_transform() {
        let t = Transform::translate(2.0, 3.0);
        assert_eq!(t.apply(Pointf::new(1.0, 1.0)), Pointf::new(3.0, 4.0));
    }

    #[test]
    fn scale_transform() {
        let t = Transform::scale(2.0, -1.0);
        assert_eq!(t.apply(Pointf::new(3.0, 4.0)), Pointf::new(6.0, -4.0));
    }

    #[test]
    fn rotate_transform() {
        let t = Transform::rotate(0.0);
        assert_eq!(t.apply(Pointf::new(1.0, 0.0)).x, 1.0);
    }

    #[test]
    fn compose_transforms() {
        let translate = Transform::translate(1.0, 0.0);
        let scale = Transform::scale(2.0, 2.0);
        let composed = scale.then(&translate);
        assert_eq!(composed.apply(Pointf::new(1.0, 1.0)), Pointf::new(3.0, 2.0));
    }

    #[test]
    fn sin_cos_is_accurate_everywhere() {
        extern crate std;
        for step in -2000..2000 {
            let x = step as f32 * 0.01;
            let (sin, cos) = sin_cos(x);
            // The reduction of large angles limits the precision, not the series.
            assert!(
                (sin as f64 - std::primitive::f64::sin(x as f64)).abs() < 2e-6,
                "sin {x}"
            );
            assert!(
                (cos as f64 - std::primitive::f64::cos(x as f64)).abs() < 2e-6,
                "cos {x}"
            );
        }
    }

    #[test]
    fn invert_undoes_a_transform() {
        let t = Transform::scale(2.0, 4.0)
            .then(&Transform::rotate(0.7))
            .then(&Transform::translate(3.0, -5.0));
        let p = Point::new(1.5, -2.5);
        let back = t.invert().unwrap().apply(t.apply(p));
        assert!(back.distance_squared(p) < 1e-10);
        assert_eq!(Transform::scale(0.0, 1.0).invert(), None);
    }
}
