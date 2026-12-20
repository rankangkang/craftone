//! Assisted culling settings and gap-text helpers.

pub const MAX_BURST_GAP: f32 = 86_400.0;

#[derive(Clone, Debug, PartialEq)]
pub struct CullSettings {
    pub reject_below: f32,
    pub pick_best: bool,
    pub stack_groups: bool,
    pub burst_gap: f32,
    pub similarity: f32,
    pub reset_bursts: bool,
}

impl Default for CullSettings {
    fn default() -> Self {
        Self { reject_below: 0.0, pick_best: true, stack_groups: false, burst_gap: 10.0, similarity: 0.93, reset_bursts: false }
    }
}

impl CullSettings {
    pub fn clamp_burst(&mut self) {
        clamp_cull_burst(&mut self.burst_gap, &mut self.similarity);
    }
}

pub fn clamp_cull_burst(gap: &mut f32, similarity: &mut f32) {
    *gap = if gap.is_finite() { gap.clamp(0.0, MAX_BURST_GAP) } else { 10.0 };
    *similarity = if similarity.is_finite() { similarity.clamp(0.0, 1.0) } else { 0.93 };
}

pub fn parse_gap(text: &str, day_label: &str) -> Option<f64> {
    if text.trim() == day_label {
        return Some(86_400.0);
    }
    let mut total = 0.0;
    let mut seen = false;
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.next() {
        let split = word.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(word.len());
        let (num, unit) = word.split_at(split);
        let n: f64 = num.parse().ok().filter(|n: &f64| n.is_finite())?;
        let unit = if unit.is_empty() {
            match words.peek() {
                Some(u) if u.parse::<f64>().is_err() => words.next().unwrap_or_default(),
                _ => "s",
            }
        } else {
            unit
        };
        let scale = match unit.trim_end_matches('.').to_lowercase().as_str() {
            "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
            "m" | "min" | "mins" | "minute" | "minutes" => 60.0,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
            "d" | "day" | "days" => 86_400.0,
            _ => return None,
        };
        total += n * scale;
        seen = true;
    }
    seen.then_some(total)
}

pub fn fmt_gap(v: f64, day_label: &str) -> String {
    let v = v.round() as u64;
    match v {
        0..60 => format!("{v} s"),
        60..3600 if v.is_multiple_of(60) => format!("{} min", v / 60),
        60..3600 => format!("{} min {} s", v / 60, v % 60),
        3600..86400 if v.is_multiple_of(3600) => format!("{} h", v / 3600),
        3600..86400 if v.is_multiple_of(60) => format!("{} h {} min", v / 3600, v % 3600 / 60),
        3600..86400 => format!("{} h {} min {} s", v / 3600, v % 3600 / 60, v % 60),
        _ => day_label.to_owned(),
    }
}
