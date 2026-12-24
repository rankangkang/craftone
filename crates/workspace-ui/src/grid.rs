//! The two grid layouts, virtual rows and sticky headings.
use egui::{Rect, Sense, pos2, vec2};
/// The rows (of a layout's `rows`, top to bottom) that meet the y range `top..=bottom`, found by
/// binary search.
pub fn rows_between(rows: &[GridRow], top: f32, bottom: f32) -> &[GridRow] {
    let first = rows.partition_point(|r| r.bottom < top);
    let rest = rows.get(first..).unwrap_or(&[]);
    let n = rest.partition_point(|r| r.top <= bottom);
    rest.get(..n).unwrap_or(&[])
}

/// Height of a date header row (points).
pub const HEADER_H: f32 = 40.0;

/// Cell rectangles (one per photo, in order), date-header rectangles (one per group, top to
/// bottom), the rows of cells (top to bottom, for finding the visible ones by binary search) and
/// the total height of the grid content.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridLayout {
    pub cells: Vec<Rect>,
    pub headers: Vec<Rect>,
    pub rows: Vec<GridRow>,
    pub height: f32,
}

/// The cell straight above (`down` false) or below cell `i`: in the adjacent row, the one whose
/// centre is nearest horizontally (justified rows don't line up in columns). None in the first /
/// last row or for an index outside the layout.
pub fn vertical_neighbor(lay: &GridLayout, i: usize, down: bool) -> Option<usize> {
    let row = lay.rows.partition_point(|r| r.end <= i);
    if i < lay.rows.get(row)?.start {
        return None;
    }
    let next = if down { row.checked_add(1)? } else { row.checked_sub(1)? };
    let target = lay.rows.get(next)?;
    let x = lay.cells.get(i)?.center().x;
    (target.start..target.end).filter_map(|k| Some((k, (lay.cells.get(k)?.center().x - x).abs()))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, _)| k)
}

/// One row of cells: `cells[start..end]`, between `top` and `bottom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridRow {
    pub top: f32,
    pub bottom: f32,
    pub start: usize,
    pub end: usize,
}

/// Lay out the grid: `aspects` (width / height per photo; ignored for the square grid) in
/// `groups` (`(start, count)` runs; empty = one group without a header), `avail_w` wide, rows
/// about `target` high (square cells about `target` wide). Every group starts on a new row
/// below its header. Justified rows fill the width exactly except a group's last row, which keeps
/// the target height.
pub fn layout(aspects: &[f32], groups: &[(usize, usize)], avail_w: f32, target: f32, square: bool) -> GridLayout {
    arrange(aspects, groups, avail_w, target, square, false)
}

pub fn arrange(aspects: &[f32], groups: &[(usize, usize)], avail_w: f32, target: f32, square: bool, contact: bool) -> GridLayout {
    let n = aspects.len();
    let whole = [(0, n)];
    let (groups, headed) = if groups.is_empty() { (&whole[..], false) } else { (groups, true) };
    let gap = if contact || square { 1.0 } else { 6.0 };
    // Fit the picture itself before adding its mount and the decision line.
    let (side, extra) = if contact { (16., 48.) } else { (0., 0.) };
    let target = if square { target } else { (target - extra).max(24.) };
    let mut out = GridLayout { cells: vec![Rect::NOTHING; n], headers: Vec::with_capacity(groups.len()), rows: Vec::new(), height: 0.0 };
    let mut y = 4.0f32;
    for &(start, count) in groups {
        let end = (start + count).min(n);
        if headed {
            out.headers.push(Rect::from_min_size(pos2(0.0, y), vec2(avail_w + 8.0, HEADER_H)));
            y += HEADER_H;
        }
        if start >= end {
            continue;
        }
        if square {
            let cols = ((avail_w + gap) / (target + gap)).floor().max(1.0);
            let cw = (avail_w - gap * (cols - 1.0)) / cols;
            for i in start..end {
                let k = (i - start) as f32;
                let (c, r) = (k % cols, (k / cols).floor());
                out.cells[i] = Rect::from_min_size(pos2(4.0 + c * (cw + gap), y + r * (cw + gap)), vec2(cw, cw));
            }
            let per_row = (cols as usize).max(1);
            for (r, row_start) in (start..end).step_by(per_row).enumerate() {
                let top = y + r as f32 * (cw + gap);
                out.rows.push(GridRow { top, bottom: top + cw, start: row_start, end: (row_start + per_row).min(end) });
            }
            let rows = ((end - start) as f32 / cols).ceil();
            y += rows * (cw + gap);
        } else {
            // justified rows: accumulate aspect ratios until the row is full
            let mut i = start;
            while i < end {
                let mut sum = 0.0;
                let mut j = i;
                while j < end {
                    sum += aspects[j].max(0.05);
                    let room = avail_w - gap * (j - i) as f32 - side * (j - i + 1) as f32;
                    if room <= 0. && j > i {
                        sum -= aspects[j].max(0.05);
                        break;
                    }
                    let h = room / sum;
                    j += 1;
                    if h <= target {
                        // Avoid a solitary final frame when it would still fit at a
                        // comparable size. Panoramas retain a row of their own.
                        if contact && j + 1 == end {
                            let next = aspects[j].max(0.05);
                            if (room - side - gap) / (sum + next) >= h * 0.74 {
                                sum += next;
                                j += 1;
                            }
                        }
                        break;
                    }
                }
                let row_h = (avail_w - gap * (j - i - 1) as f32 - side * (j - i) as f32).max(1.) / sum;
                let h = if j < end || row_h <= target { row_h } else { target };
                let mut x = 4.0;
                for k in i..j {
                    let w = aspects[k].max(0.05) * h + side;
                    out.cells[k] = Rect::from_min_size(pos2(x, y), vec2(w, h + extra));
                    x += w + gap;
                }
                out.rows.push(GridRow { top: y, bottom: y + h + extra, start: i, end: j });
                y += h + extra + gap;
                i = j;
            }
        }
        if headed {
            y += 8.0;
        }
    }
    out.height = y;
    out
}

pub struct Window<'a> {
    pub rows: &'a [GridRow],
    pub origin: egui::Pos2,
    pub prefetch: Rect,
    pub headers: Vec<(usize, Rect, bool)>,
}

pub fn scroll(restored: Option<f32>) -> egui::ScrollArea {
    let area = egui::ScrollArea::vertical().id_salt("grid-scroll").auto_shrink([false, false]);
    let area = if let Some(y) = restored { area.vertical_scroll_offset(y) } else { area };
    area.scroll_source(super::sheet::WHEEL_OFF)
}

pub fn window<'a>(ui: &mut egui::Ui, lay: &'a GridLayout, viewport: Rect, scroll_to: Option<Rect>, pages: &[f32], wheel: egui::Vec2) -> Window<'a> {
    let total_h = lay.height + 12.0;
    let limit = (total_h - viewport.height()).max(0.0);
    let target = pages.iter().fold(viewport.top(), |y, step| (y + step * viewport.height()).clamp(0.0, limit));
    let delta = wheel + vec2(0.0, viewport.top() - target);
    if delta != egui::Vec2::ZERO {
        ui.scroll_with_delta_animation(delta, egui::style::ScrollAnimation::none());
    }
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), total_h), Sense::hover());
    let origin = area.min;
    if let Some(r) = scroll_to {
        ui.scroll_to_rect(r.translate(origin.to_vec2()), None);
    }
    // only the rows on screen and a screen above and below it (their thumbnails are prefetched)
    let prefetch = viewport.expand2(vec2(0.0, viewport.height()));
    let mut headers = Vec::new();
    // date headers (top to bottom); the current group's header sticks to the top while its
    // photos scroll by
    let first = lay.headers.partition_point(|h| h.bottom() < viewport.top());
    for (g, hr) in lay.headers.iter().enumerate().skip(first) {
        if hr.top() > viewport.bottom() {
            break;
        }
        headers.push((g, hr.translate(origin.to_vec2()), false));
    }
    let sticky = lay.headers.partition_point(|h| h.top() <= viewport.top()).checked_sub(1);
    if let Some(g) = sticky
        && let Some(head) = lay.headers.get(g)
        && head.top() < viewport.top()
    {
        // pushed up by the next header as it arrives
        let next_top = lay.headers.get(g + 1).map(|h| h.top()).unwrap_or(f32::INFINITY);
        let y = viewport.top().min(next_top - HEADER_H);
        let hr = Rect::from_min_size(pos2(0.0, y), vec2(area.width(), HEADER_H)).translate(origin.to_vec2());
        headers.push((g, hr, true));
    }
    Window { rows: rows_between(&lay.rows, prefetch.top(), prefetch.bottom()), origin, prefetch, headers }
}
