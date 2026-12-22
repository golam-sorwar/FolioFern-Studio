//! Affine matrices and page geometry.
use ff_core::Area;

/// `[a b c d e f]` in PDF order: x' = a·x + c·y + e, y' = b·x + d·y + f.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix(pub [f64; 6]);

impl Matrix {
    pub const ID: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    pub fn translate(x: f64, y: f64) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }
    pub fn scale(x: f64, y: f64) -> Self {
        Self([x, 0.0, 0.0, y, 0.0, 0.0])
    }
    pub fn rotate(deg: f64) -> Self {
        let (s, c) = deg.to_radians().sin_cos();
        Self([c, s, -s, c, 0.0, 0.0])
    }
    /// Applies `self` first, then `o`.
    pub fn then(self, o: Self) -> Self {
        let (a, b) = (self.0, o.0);
        Self([
            a[0] * b[0] + a[1] * b[2],
            a[0] * b[1] + a[1] * b[3],
            a[2] * b[0] + a[3] * b[2],
            a[2] * b[1] + a[3] * b[3],
            a[4] * b[0] + a[5] * b[2] + b[4],
            a[4] * b[1] + a[5] * b[3] + b[5],
        ])
    }
    pub fn apply(self, x: f64, y: f64) -> (f64, f64) {
        let m = self.0;
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
    }
    pub fn invert(self) -> Option<Self> {
        let m = self.0;
        let d = m[0] * m[3] - m[1] * m[2];
        if d.abs() < 1e-12 {
            return None;
        }
        Some(Self([
            m[3] / d,
            -m[1] / d,
            -m[2] / d,
            m[0] / d,
            (m[2] * m[5] - m[3] * m[4]) / d,
            (m[1] * m[4] - m[0] * m[5]) / d,
        ]))
    }
    /// Bounding rectangle `[x0 y0 x1 y1]` of a transformed rectangle.
    pub fn bounds(self, r: [f64; 4]) -> [f64; 4] {
        let p = [
            self.apply(r[0], r[1]),
            self.apply(r[2], r[1]),
            self.apply(r[0], r[3]),
            self.apply(r[2], r[3]),
        ];
        let f =
            |g: fn(f64, f64) -> f64, s: f64, i: usize| p.iter().fold(s, |a, q| g(a, if i == 0 { q.0 } else { q.1 }));
        [
            f(f64::min, f64::MAX, 0),
            f(f64::min, f64::MAX, 1),
            f(f64::max, f64::MIN, 0),
            f(f64::max, f64::MIN, 1),
        ]
    }
    pub fn ops(self) -> String {
        let m = self.0;
        format!(
            "{:.5} {:.5} {:.5} {:.5} {:.4} {:.4}",
            m[0], m[1], m[2], m[3], m[4], m[5]
        )
    }
}

/// Visible page area, rotation and unit scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageGeo {
    pub crop: [f64; 4],
    pub rotation: i32,
    pub unit: f64,
}

impl PageGeo {
    /// Displayed size in points (1/72 inch).
    pub fn size(&self) -> (f64, f64) {
        let (w, h) = (
            (self.crop[2] - self.crop[0]) * self.unit,
            (self.crop[3] - self.crop[1]) * self.unit,
        );
        if self.rotation % 180 == 0 {
            (w, h)
        } else {
            (h, w)
        }
    }
    /// User space to an upright, bottom-left based page in points.
    pub fn to_upright(&self) -> Matrix {
        let (w, h) = (
            (self.crop[2] - self.crop[0]) * self.unit,
            (self.crop[3] - self.crop[1]) * self.unit,
        );
        let base = Matrix::translate(-self.crop[0], -self.crop[1]).then(Matrix::scale(self.unit, self.unit));
        base.then(match self.rotation {
            90 => Matrix([0.0, -1.0, 1.0, 0.0, 0.0, w]),
            180 => Matrix([-1.0, 0.0, 0.0, -1.0, w, h]),
            270 => Matrix([0.0, 1.0, -1.0, 0.0, h, 0.0]),
            _ => Matrix::ID,
        })
    }
    /// User space to the interface's top-left based coordinates.
    pub fn to_display(&self) -> Matrix {
        self.to_upright()
            .then(Matrix([1.0, 0.0, 0.0, -1.0, 0.0, self.size().1]))
    }
    pub fn from_display(&self) -> Matrix {
        self.to_display().invert().unwrap_or(Matrix::ID)
    }
    pub fn from_upright(&self) -> Matrix {
        self.to_upright().invert().unwrap_or(Matrix::ID)
    }
    pub fn area_to_user(&self, a: &Area) -> [f64; 4] {
        self.from_display()
            .bounds([a.x as f64, a.y as f64, a.right() as f64, a.bottom() as f64])
    }
    pub fn user_to_area(&self, r: [f64; 4]) -> Area {
        area(self.to_display().bounds(r))
    }
}

pub fn area(r: [f64; 4]) -> Area {
    Area {
        x: r[0] as f32,
        y: r[1] as f32,
        w: (r[2] - r[0]) as f32,
        h: (r[3] - r[1]) as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotation_round_trip() {
        for rotation in [0, 90, 180, 270] {
            let g = PageGeo {
                crop: [10.0, 20.0, 210.0, 320.0],
                rotation,
                unit: 2.0,
            };
            let (w, h) = g.size();
            assert_eq!(
                (w, h),
                if rotation % 180 == 0 {
                    (400.0, 600.0)
                } else {
                    (600.0, 400.0)
                }
            );
            let b = g.to_display().bounds(g.crop);
            assert!(
                b.iter().zip([0.0, 0.0, w, h]).all(|(a, b)| (a - b).abs() < 1e-9),
                "{rotation} {b:?}"
            );
            // The unrotated bottom-left corner moves clockwise.
            let (x, y) = g.to_display().apply(10.0, 20.0);
            let want = match rotation {
                0 => (0.0, h),
                90 => (0.0, 0.0),
                180 => (w, 0.0),
                _ => (w, h),
            };
            assert!(
                (x - want.0).abs() < 1e-9 && (y - want.1).abs() < 1e-9,
                "{rotation} {x} {y}"
            );
            let (ux, uy) = g.from_display().apply(x, y);
            assert!((ux - 10.0).abs() < 1e-9 && (uy - 20.0).abs() < 1e-9);
        }
    }
}
