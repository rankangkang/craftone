//! Small, toolkit-independent rectangle math for pure layout calculations.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl Rect {
    pub const ZERO: Self = Self { min_x: 0.0, min_y: 0.0, max_x: 0.0, max_y: 0.0 };

    pub const fn new(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self { min_x, min_y, max_x, max_y }
    }

    pub fn from_min_size(min_x: f32, min_y: f32, width: f32, height: f32) -> Self {
        Self::new(min_x, min_y, min_x + width, min_y + height)
    }

    pub fn from_center_size(center_x: f32, center_y: f32, width: f32, height: f32) -> Self {
        Self::new(center_x - width / 2.0, center_y - height / 2.0, center_x + width / 2.0, center_y + height / 2.0)
    }

    pub fn from_two_pos(a_x: f32, a_y: f32, b_x: f32, b_y: f32) -> Self {
        Self::new(a_x.min(b_x), a_y.min(b_y), a_x.max(b_x), a_y.max(b_y))
    }

    pub fn union(self, other: Self) -> Self {
        Self::new(self.min_x.min(other.min_x), self.min_y.min(other.min_y), self.max_x.max(other.max_x), self.max_y.max(other.max_y))
    }

    pub fn intersect(self, other: Self) -> Self {
        Self::new(self.min_x.max(other.min_x), self.min_y.max(other.min_y), self.max_x.min(other.max_x), self.max_y.min(other.max_y))
    }

    pub fn shrink(self, by: f32) -> Self {
        Self::new(self.min_x + by, self.min_y + by, self.max_x - by, self.max_y - by)
    }

    pub fn expand(self, by: f32) -> Self {
        Self::new(self.min_x - by, self.min_y - by, self.max_x + by, self.max_y + by)
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        (self.min_x..=self.max_x).contains(&x) && (self.min_y..=self.max_y).contains(&y)
    }

    pub fn intersects(self, other: Self) -> bool {
        self.min_x <= other.max_x && self.max_x >= other.min_x && self.min_y <= other.max_y && self.max_y >= other.min_y
    }

    pub fn width(&self) -> f32 {
        self.max_x - self.min_x
    }

    pub fn height(&self) -> f32 {
        self.max_y - self.min_y
    }

    pub fn area(&self) -> f32 {
        self.width() * self.height()
    }

    pub fn center_x(&self) -> f32 {
        (self.min_x + self.max_x) / 2.0
    }

    pub fn center_y(&self) -> f32 {
        (self.min_y + self.max_y) / 2.0
    }

    pub fn left(&self) -> f32 {
        self.min_x
    }

    pub fn right(&self) -> f32 {
        self.max_x
    }

    pub fn top(&self) -> f32 {
        self.min_y
    }

    pub fn bottom(&self) -> f32 {
        self.max_y
    }
}

#[cfg(test)]
mod tests {
    use super::Rect;

    #[test]
    fn centers_and_sizes_follow_min_max_bounds() {
        let r = Rect::new(10.0, 20.0, 50.0, 80.0);
        assert_eq!((r.width(), r.height()), (40.0, 60.0));
        assert_eq!((r.center_x(), r.center_y()), (30.0, 50.0));
        let c = Rect::from_center_size(30.0, 50.0, 40.0, 60.0);
        assert_eq!(c, r);
    }
}
