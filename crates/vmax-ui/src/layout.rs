//! Responsive toolbar overflow geometry (ported from the MIT/Apache-2.0 ToolbarFit pattern).
//!
//! Computes which indivisible toolbar groups fit within `available_width` without squishing
//! controls, and returns the exact indices that should spill into a `⋯` overflow popover.

/// Result of fitting indivisible toolbar groups into a horizontal budget.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolbarFit {
    /// Leading `(group_index, natural_width)` pairs that fit in order.
    pub shown: Vec<(usize, f32)>,
    /// Remaining group indices to expose in an overflow menu (empty when everything fits).
    pub overflow: Vec<usize>,
    /// Reserved width for the overflow trigger button (`0.0` when `overflow` is empty).
    pub overflow_width: f32,
}

impl ToolbarFit {
    /// Returns `true` when every group fits without an overflow trigger.
    pub fn all_visible(&self) -> bool {
        self.overflow.is_empty()
    }
}

/// Fit indivisible toolbar `group_widths` into `available_width` with `spacing` between groups.
///
/// If all groups fit, `overflow` is empty and `overflow_width` is `0.0`.
/// Otherwise, reserves `overflow_trigger_w` (+ spacing if at least one group is shown) and
/// keeps the longest leading prefix of groups that fits without clipping.
pub fn fit_toolbar_groups(
    group_widths: &[f32],
    available_width: f32,
    spacing: f32,
    overflow_trigger_w: f32,
) -> ToolbarFit {
    if group_widths.is_empty() {
        return ToolbarFit::default();
    }
    let avail = available_width.max(0.0);
    let gap = spacing.max(0.0);
    let trig_w = overflow_trigger_w.max(0.0);

    // Fast path: check if all groups fit without any overflow button
    let mut total = 0.0_f32;
    for (idx, &w) in group_widths.iter().enumerate() {
        if idx > 0 {
            total += gap;
        }
        total += w.max(0.0);
    }
    if total <= avail {
        return ToolbarFit {
            shown: group_widths
                .iter()
                .enumerate()
                .map(|(i, &w)| (i, w.max(0.0)))
                .collect(),
            overflow: Vec::new(),
            overflow_width: 0.0,
        };
    }

    // Reserve space for the overflow trigger and take the longest leading prefix that fits
    let mut shown = Vec::new();
    let mut overflow = Vec::new();
    let mut used = 0.0_f32;
    let mut spilling = false;

    for (idx, &raw_w) in group_widths.iter().enumerate() {
        let w = raw_w.max(0.0);
        if spilling {
            overflow.push(idx);
            continue;
        }
        let next_used = if shown.is_empty() { w } else { used + gap + w };
        let needed_with_overflow = next_used + gap + trig_w;
        if needed_with_overflow <= avail {
            shown.push((idx, w));
            used = next_used;
        } else {
            spilling = true;
            overflow.push(idx);
        }
    }

    ToolbarFit {
        shown,
        overflow,
        overflow_width: trig_w,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_groups_fit_without_overflow() {
        let fit = fit_toolbar_groups(&[100.0, 80.0, 60.0], 260.0, 8.0, 28.0);
        assert!(fit.all_visible());
        assert_eq!(fit.shown.len(), 3);
        assert_eq!(fit.overflow_width, 0.0);
    }

    #[test]
    fn narrow_width_spills_trailing_groups_cleanly() {
        let fit = fit_toolbar_groups(&[100.0, 80.0, 60.0], 220.0, 8.0, 28.0);
        // 100 + 8 + 80 + 8 + 28 = 224 > 220 -> only group 0 fits + overflow trigger
        assert_eq!(fit.shown, vec![(0, 100.0)]);
        assert_eq!(fit.overflow, vec![1, 2]);
        assert_eq!(fit.overflow_width, 28.0);
    }
}
