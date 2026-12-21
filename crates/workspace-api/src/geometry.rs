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

    pub fn from_center_size(center_x: f32, center_y: f32, width: f32, height: f32) -> Self {
        Self::new(center_x - width / 2.0, center_y - height / 2.0, center_x + width / 2.0, center_y + height / 2.0)
    }

    pub fn width(&self) -> f32 {
        self.max_x - self.min_x
    }

    pub fn height(&self) -> f32 {
        self.max_y - self.min_y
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
