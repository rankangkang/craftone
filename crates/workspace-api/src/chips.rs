//! Engine-free active-filter chip snapshots, count formatting and fold policy.

use crate::filterbar::FilterPatch;

pub const HEIGHT: f32 = 32.0;
pub const GAP: f32 = 6.0;
/// Room kept for "+N more" and "Clear all".
pub const TAIL: f32 = 170.0;
pub const LEFT_INSET: f32 = 20.0;
pub const RIGHT_INSET: f32 = 16.0;
pub const TEXT_PAD: f32 = 12.0;
pub const CLOSE_ROOM: f32 = 22.0;
pub const LAST_TAIL: f32 = 90.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub id: usize,
    pub label: String,
    pub clear_patch: FilterPatch,
}

impl Chip {
    pub fn automation_id(&self) -> String {
        format!("chip:{}", self.id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub library: u64,
    pub chips: Vec<Chip>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    Remove { library: u64, id: usize },
    ClearAll { library: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountText {
    OfTotal { matching: usize, total: usize },
    Plain { matching: usize },
}

pub const COUNT_OF_TOTAL_KEY: &str = "{matching} of {t} photos";
pub const COUNT_PLAIN_KEY: &str = "{matching} photos";

/// "14 of 120 photos" when a filter narrows the source, else "14 photos".
pub fn count_model(matching: usize, total: Option<usize>, filtering: bool) -> CountText {
    match total {
        Some(total) if filtering && total > matching => CountText::OfTotal { matching, total },
        _ => CountText::Plain { matching },
    }
}

pub fn chip_width(text_width: f32) -> f32 {
    text_width + TEXT_PAD + CLOSE_ROOM
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fold {
    pub shown: usize,
    /// Right edge of the last chip drawn, relative to the bar's left edge, before the gap.
    pub end_x: f32,
    pub widths: Vec<f32>,
}

impl Fold {
    pub fn hidden(&self, total: usize) -> usize {
        total.saturating_sub(self.shown)
    }

    pub fn tail_left(&self) -> f32 {
        if self.widths.is_empty() { LEFT_INSET } else { self.end_x + GAP }
    }
}

/// Decide how many chips fit before the tail controls, preserving the first chip.
pub fn fold(text_widths: &[f32], bar_width: f32) -> Fold {
    let right = bar_width - RIGHT_INSET;
    let mut x = LEFT_INSET;
    let mut widths = Vec::new();
    let mut end_x = x;
    for (index, text_width) in text_widths.iter().enumerate() {
        let width = chip_width(*text_width);
        let reserve = if index + 1 == text_widths.len() { LAST_TAIL } else { TAIL };
        let room = right - x - reserve;
        if index > 0 && width > room {
            break;
        }
        let clamped = width.min((right - x).max(0.0));
        widths.push(clamped);
        end_x = x + clamped;
        x = end_x + GAP;
    }
    Fold { shown: widths.len(), end_x, widths }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_and_fold_preserve_the_classic_rules() {
        assert_eq!(count_model(0, Some(14), true), CountText::OfTotal { matching: 0, total: 14 });
        assert_eq!(count_model(14, Some(14), true), CountText::Plain { matching: 14 });
        assert_eq!(count_model(5, Some(14), false), CountText::Plain { matching: 5 });
        assert_eq!(count_model(3, None, true), CountText::Plain { matching: 3 });

        let two = fold(&[60.0, 70.0], 300.0);
        assert_eq!(two.shown, 1);
        assert_eq!(two.hidden(2), 1);
        let wide = fold(&[60.0, 70.0], 1000.0);
        assert_eq!(wide.shown, 2, "both chips fit in a wide bar");
        assert_eq!(wide.hidden(2), 0);
    }
}
