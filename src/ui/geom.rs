//! Framework-agnostic 2D geometry types shared across retouch and layout logic.

use std::ops::{Add, Mul, Sub};

/// 2D point in logical pixel or canvas coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point2 {
    /// Horizontal coordinate.
    pub x: f32,
    /// Vertical coordinate.
    pub y: f32,
}

/// 2D vector offset or extent.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec2 {
    /// Horizontal delta or width.
    pub x: f32,
    /// Vertical delta or height.
    pub y: f32,
}

/// Axis-aligned rectangle defined by inclusive minimum and exclusive maximum corners.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect2 {
    /// Top-left corner.
    pub min: Point2,
    /// Bottom-right corner.
    pub max: Point2,
}

/// Constructs a [`Point2`].
pub const fn pos2(x: f32, y: f32) -> Point2 {
    Point2 { x, y }
}

/// Constructs a [`Vec2`].
pub const fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

impl Point2 {
    /// Zero origin `(0, 0)`.
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };
}

impl Vec2 {
    /// Zero vector `(0, 0)`.
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    /// Euclidean vector length.
    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    /// Component-wise minimum.
    pub fn min(self, rhs: Self) -> Self {
        Self {
            x: self.x.min(rhs.x),
            y: self.y.min(rhs.y),
        }
    }
}

impl From<[f32; 2]> for Point2 {
    fn from(value: [f32; 2]) -> Self {
        Self {
            x: value[0],
            y: value[1],
        }
    }
}

impl From<Point2> for [f32; 2] {
    fn from(value: Point2) -> Self {
        [value.x, value.y]
    }
}

impl From<[f32; 2]> for Vec2 {
    fn from(value: [f32; 2]) -> Self {
        Self {
            x: value[0],
            y: value[1],
        }
    }
}

impl From<Vec2> for [f32; 2] {
    fn from(value: Vec2) -> Self {
        [value.x, value.y]
    }
}

impl Add<Vec2> for Point2 {
    type Output = Point2;

    fn add(self, rhs: Vec2) -> Self::Output {
        Point2 {
            x: self.x + rhs.x,
            y: self.y + rhs.y,
        }
    }
}

impl Sub<Vec2> for Point2 {
    type Output = Point2;

    fn sub(self, rhs: Vec2) -> Self::Output {
        Point2 {
            x: self.x - rhs.x,
            y: self.y - rhs.y,
        }
    }
}

impl Sub<Point2> for Point2 {
    type Output = Vec2;

    fn sub(self, rhs: Point2) -> Self::Output {
        Vec2 {
            x: self.x - rhs.x,
            y: self.y - rhs.y,
        }
    }
}

impl Add<Vec2> for Vec2 {
    type Output = Vec2;

    fn add(self, rhs: Vec2) -> Self::Output {
        Vec2 {
            x: self.x + rhs.x,
            y: self.y + rhs.y,
        }
    }
}

impl Sub<Vec2> for Vec2 {
    type Output = Vec2;

    fn sub(self, rhs: Vec2) -> Self::Output {
        Vec2 {
            x: self.x - rhs.x,
            y: self.y - rhs.y,
        }
    }
}

impl Mul<f32> for Vec2 {
    type Output = Vec2;

    fn mul(self, rhs: f32) -> Self::Output {
        Vec2 {
            x: self.x * rhs,
            y: self.y * rhs,
        }
    }
}

impl Rect2 {
    /// Sentinel empty inverted rectangle suitable for `extend_with` accumulation.
    pub const NOTHING: Self = Self {
        min: Point2 {
            x: f32::INFINITY,
            y: f32::INFINITY,
        },
        max: Point2 {
            x: f32::NEG_INFINITY,
            y: f32::NEG_INFINITY,
        },
    };

    /// Creates a rectangle from minimum and maximum corners.
    pub const fn from_min_max(min: Point2, max: Point2) -> Self {
        Self { min, max }
    }

    /// Creates a rectangle from top-left origin and size.
    pub fn from_min_size(min: Point2, size: Vec2) -> Self {
        Self {
            min,
            max: Point2 {
                x: min.x + size.x,
                y: min.y + size.y,
            },
        }
    }

    /// Returns rectangle extent `(width, height)`.
    pub fn size(self) -> Vec2 {
        Vec2 {
            x: self.max.x - self.min.x,
            y: self.max.y - self.min.y,
        }
    }

    /// Returns rectangle width.
    pub fn width(self) -> f32 {
        self.max.x - self.min.x
    }

    /// Returns rectangle height.
    pub fn height(self) -> f32 {
        self.max.y - self.min.y
    }

    /// Returns rectangle center point.
    pub fn center(self) -> Point2 {
        Point2 {
            x: (self.min.x + self.max.x) * 0.5,
            y: (self.min.y + self.max.y) * 0.5,
        }
    }

    /// Returns `true` when width and height are both strictly positive.
    pub fn is_positive(self) -> bool {
        self.max.x > self.min.x && self.max.y > self.min.y
    }

    /// Returns `true` if `point` lies within `[min, max]`.
    pub fn contains(self, point: Point2) -> bool {
        point.x >= self.min.x
            && point.x <= self.max.x
            && point.y >= self.min.y
            && point.y <= self.max.y
    }

    /// Expands bounds in-place to include `point`.
    pub fn extend_with(&mut self, point: Point2) {
        self.min.x = self.min.x.min(point.x);
        self.min.y = self.min.y.min(point.y);
        self.max.x = self.max.x.max(point.x);
        self.max.y = self.max.y.max(point.y);
    }
}