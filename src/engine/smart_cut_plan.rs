//! Pure-Rust rational-arithmetic GOP cut planner, packet timestamp fixer, and subtitle clamper.
//!
//! Ported from `skeskinen/smartcut` v1.7 (MIT License) with exact `Ratio<i64>` arithmetic so
//! NTSC (`30000/1001`, `24000/1001`) and arbitrary container timebases never accumulate float drift.

use num_rational::Ratio;

/// Sentinel for missing/unset DTS when scanning or initializing monotonic tracking.
pub const NO_DTS_SENTINEL: i64 = -100_000_000;

/// One GOP-level work unit for the SmartCut pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutSegment {
    pub require_recode: bool,
    pub start_time: Ratio<i64>,
    pub end_time: Ratio<i64>,
    pub gop_start_dts: i64,
    pub gop_end_dts: i64,
    pub gop_index: usize,
}

/// Convert a floating-point second timestamp to an exact microsecond-resolution rational.
pub fn secs_to_ratio(secs: f64) -> Ratio<i64> {
    let us = (secs * 1_000_000.0).round() as i64;
    Ratio::new(us, 1_000_000)
}

/// Convert an integer timestamp in `time_base` units to seconds as `Ratio<i64>`.
pub fn pts_to_seconds(pts: i64, tb_num: i64, tb_den: i64) -> Ratio<i64> {
    if tb_den <= 0 {
        return Ratio::from_integer(0);
    }
    // Use i128 intermediate via reduced Ratio to avoid overflow on large PTS * num.
    let tb = Ratio::new(tb_num, tb_den);
    let num = (pts as i128) * (*tb.numer() as i128);
    let den = *tb.denom() as i128;
    reduce_i128_ratio(num, den)
}

/// Convert seconds (`Ratio<i64>`) into integer ticks of `time_base = tb_num / tb_den`, truncating toward zero
/// (matching Python `int(seconds / tb)`).
pub fn seconds_to_ticks(seconds: Ratio<i64>, tb_num: i64, tb_den: i64) -> i64 {
    if tb_num <= 0 || tb_den <= 0 {
        return 0;
    }
    // seconds / (tb_num / tb_den) = (seconds.numer * tb_den) / (seconds.denom * tb_num)
    let num = (*seconds.numer() as i128) * (tb_den as i128);
    let den = (*seconds.denom() as i128) * (tb_num as i128);
    (num / den) as i64
}

/// Convert seconds (`Ratio<i64>`) into integer ticks, rounding to nearest (for audio binary search / cut edges).
pub fn seconds_to_ticks_rounded(seconds: Ratio<i64>, tb_num: i64, tb_den: i64) -> i64 {
    if tb_num <= 0 || tb_den <= 0 {
        return 0;
    }
    let num = (*seconds.numer() as i128) * (tb_den as i128);
    let den = (*seconds.denom() as i128) * (tb_num as i128);
    if num >= 0 {
        ((num + den / 2) / den) as i64
    } else {
        ((num - den / 2) / den) as i64
    }
}

/// Rescale `(ts - origin_in) * in_tb / out_tb + offset_out` with exact i128 rational math.
pub fn rescale_offset_ts(
    ts: i64,
    origin_in: i64,
    in_tb: (i64, i64),
    out_tb: (i64, i64),
    segment_start_in_output: Ratio<i64>,
) -> i64 {
    let delta_sec = pts_to_seconds(ts.saturating_sub(origin_in), in_tb.0, in_tb.1);
    let total_sec = add_ratios_safe(delta_sec, segment_start_in_output);
    seconds_to_ticks(total_sec, out_tb.0, out_tb.1)
}

pub fn add_ratios_safe(a: Ratio<i64>, b: Ratio<i64>) -> Ratio<i64> {
    let num =
        (*a.numer() as i128) * (*b.denom() as i128) + (*b.numer() as i128) * (*a.denom() as i128);
    let den = (*a.denom() as i128) * (*b.denom() as i128);
    reduce_i128_ratio(num, den)
}

pub fn sub_ratios_safe(a: Ratio<i64>, b: Ratio<i64>) -> Ratio<i64> {
    let num =
        (*a.numer() as i128) * (*b.denom() as i128) - (*b.numer() as i128) * (*a.denom() as i128);
    let den = (*a.denom() as i128) * (*b.denom() as i128);
    reduce_i128_ratio(num, den)
}

fn gcd_i128(mut a: i128, mut b: i128) -> i128 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a.max(1)
}

fn reduce_i128_ratio(mut num: i128, mut den: i128) -> Ratio<i64> {
    if den < 0 {
        num = -num;
        den = -den;
    }
    let g = gcd_i128(num, den);
    num /= g;
    den /= g;
    // Clamp denominator into i64 microsecond precision if an exotic product ever overflows i64
    if num.abs() > i64::MAX as i128 || den > i64::MAX as i128 {
        let us = (num * 1_000_000) / den;
        return Ratio::new(
            us.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
            1_000_000,
        );
    }
    Ratio::new(num as i64, den as i64)
}

/// Port of `make_adjusted_segment_times` from `smart_cut.py`.
/// Expands segments touching `0` or `duration` so first/last frames are never accidentally clipped,
/// and shifts by container `start_time`.
pub fn make_adjusted_segment_times(
    positive_segments: &[(Ratio<i64>, Ratio<i64>)],
    container_start: Ratio<i64>,
    container_duration: Ratio<i64>,
) -> Vec<(Ratio<i64>, Ratio<i64>)> {
    let eps = Ratio::new(1, 1_000_000);
    let pad = Ratio::from_integer(10);
    positive_segments
        .iter()
        .map(|&(mut s, mut e)| {
            if s <= eps {
                s = -pad;
            }
            if container_duration > Ratio::from_integer(0)
                && e >= sub_ratios_safe(container_duration, eps)
            {
                e = add_ratios_safe(container_duration, pad);
            }
            (
                add_ratios_safe(s, container_start),
                add_ratios_safe(e, container_start),
            )
        })
        .collect()
}

/// Port of `make_cut_segments` from `smart_cut.py`.
/// Classifies every GOP against the requested keep segments into:
/// - Skipped (no overlap)
/// - Lossless remux (`require_recode = false`) when the entire GOP is inside a keep range
/// - Partial-GOP re-encode (`require_recode = true`) at cut edges.
pub fn make_cut_segments(
    gop_start_times_pts_s: &[Ratio<i64>],
    gop_start_times_dts: &[i64],
    gop_end_times_dts: &[i64],
    container_start: Ratio<i64>,
    container_duration: Ratio<i64>,
    positive_segments: &[(Ratio<i64>, Ratio<i64>)],
    keyframe_mode: bool,
) -> Vec<CutSegment> {
    let mut cut_segments = Vec::new();
    let n = gop_start_times_pts_s
        .len()
        .min(gop_start_times_dts.len())
        .min(gop_end_times_dts.len());
    if n == 0 || positive_segments.is_empty() {
        return cut_segments;
    }

    let tail_pad = Ratio::new(1, 10_000);
    let end_sentinel = add_ratios_safe(
        add_ratios_safe(container_start, container_duration),
        tail_pad,
    );
    let mut source_cutpoints = Vec::with_capacity(n + 1);
    source_cutpoints.extend_from_slice(&gop_start_times_pts_s[..n]);
    let last_gop_start = gop_start_times_pts_s[n - 1];
    source_cutpoints.push(if end_sentinel > last_gop_start {
        end_sentinel
    } else {
        add_ratios_safe(last_gop_start, Ratio::from_integer(1))
    });

    let mut p = 0usize;
    for gop_idx in 0..n {
        let i = source_cutpoints[gop_idx];
        let o = source_cutpoints[gop_idx + 1];
        let i_dts = gop_start_times_dts[gop_idx];
        let o_dts = gop_end_times_dts[gop_idx];

        while p < positive_segments.len() && positive_segments[p].1 <= i {
            p += 1;
        }

        if p == positive_segments.len() || o <= positive_segments[p].0 {
            // No overlap with this GOP
            continue;
        } else if keyframe_mode || (i >= positive_segments[p].0 && o <= positive_segments[p].1) {
            // Full GOP lies inside the keep range -> lossless remux
            cut_segments.push(CutSegment {
                require_recode: false,
                start_time: i,
                end_time: o,
                gop_start_dts: i_dts,
                gop_end_dts: o_dts,
                gop_index: gop_idx,
            });
        } else {
            // Partial GOP overlap -> re-encode only this boundary GOP
            if i > positive_segments[p].0 {
                cut_segments.push(CutSegment {
                    require_recode: true,
                    start_time: i,
                    end_time: positive_segments[p].1,
                    gop_start_dts: i_dts,
                    gop_end_dts: o_dts,
                    gop_index: gop_idx,
                });
                p += 1;
            }
            while p < positive_segments.len() && positive_segments[p].1 < o {
                cut_segments.push(CutSegment {
                    require_recode: true,
                    start_time: positive_segments[p].0,
                    end_time: positive_segments[p].1,
                    gop_start_dts: i_dts,
                    gop_end_dts: o_dts,
                    gop_index: gop_idx,
                });
                p += 1;
            }
            if p < positive_segments.len() && positive_segments[p].0 < o {
                cut_segments.push(CutSegment {
                    require_recode: true,
                    start_time: positive_segments[p].0,
                    end_time: o,
                    gop_start_dts: i_dts,
                    gop_end_dts: o_dts,
                    gop_index: gop_idx,
                });
            }
        }
    }

    cut_segments
}

/// Monotonic packet timestamp & duration normalizer (port of `VideoCutter._fix_packet_timestamps`).
#[derive(Debug, Clone)]
pub struct PacketTimestampFixer {
    pub last_dts: i64,
    pub typical_frame_duration: Option<i64>,
}

impl Default for PacketTimestampFixer {
    fn default() -> Self {
        Self {
            last_dts: NO_DTS_SENTINEL,
            typical_frame_duration: None,
        }
    }
}

impl PacketTimestampFixer {
    /// Normalize `(pts, dts, duration)` in-place:
    /// 1. Drops bogus flush DTS (`< -900_000` or `> 1_000_000_000_000`).
    /// 2. Enforces strict `dts > last_dts`.
    /// 3. Enforces `pts >= dts` when PTS is present.
    /// 4. Backfills missing/zero `duration` using the most recent valid frame duration.
    pub fn fix(
        &mut self,
        pts: Option<i64>,
        mut dts: Option<i64>,
        duration: i64,
    ) -> (Option<i64>, i64, i64) {
        if let Some(d) = dts
            && (!(-900_000..=1_000_000_000_000).contains(&d))
        {
            dts = None;
        }

        let mut out_pts = pts;
        let out_dts = match dts {
            Some(mut d) => {
                if d <= self.last_dts {
                    d = self.last_dts + 1;
                }
                if let Some(p) = out_pts
                    && p < d
                {
                    out_pts = Some(d);
                }
                self.last_dts = d;
                d
            }
            None => {
                let fallback = if self.last_dts < 0 {
                    out_pts.unwrap_or(0)
                } else {
                    self.last_dts + 1
                };
                if let Some(p) = out_pts
                    && p < fallback
                {
                    out_pts = Some(fallback);
                }
                self.last_dts = fallback;
                fallback
            }
        };

        let out_dur = if duration > 0 {
            self.typical_frame_duration = Some(duration);
            duration
        } else {
            self.typical_frame_duration.unwrap_or(duration)
        };

        (out_pts, out_dts, out_dur)
    }

    /// Normalize subtitle `(pts, dts, duration)`:
    /// Never backfill missing duration with a previous cue's duration, preventing
    /// cut boundary duration blowups that freeze media players.
    pub fn fix_subtitle(
        &mut self,
        pts: Option<i64>,
        mut dts: Option<i64>,
        duration: i64,
    ) -> (Option<i64>, i64, i64) {
        if let Some(d) = dts
            && (!(-900_000..=1_000_000_000_000).contains(&d))
        {
            dts = None;
        }

        let mut out_pts = pts;
        let out_dts = match dts {
            Some(mut d) => {
                if d <= self.last_dts {
                    d = self.last_dts + 1;
                }
                if let Some(p) = out_pts
                    && p < d
                {
                    out_pts = Some(d);
                }
                self.last_dts = d;
                d
            }
            None => {
                let fallback = if self.last_dts < 0 {
                    out_pts.unwrap_or(0)
                } else {
                    self.last_dts + 1
                };
                if let Some(p) = out_pts
                    && p < fallback
                {
                    out_pts = Some(fallback);
                }
                self.last_dts = fallback;
                fallback
            }
        };

        (out_pts, out_dts, duration.max(1))
    }
}

/// Clamp a subtitle cue's duration so it never bleeds past the cut segment's end boundary.
/// If `duration <= 0`, clamps to `(segment_end_pts - orig_pts).max(1)` so missing-duration
/// cues stop cleanly at the cut point instead of persisting indefinitely or blowing up.
pub fn clamp_subtitle_duration(orig_pts: i64, duration: i64, segment_end_pts: i64) -> i64 {
    let max_dur = (segment_end_pts - orig_pts).max(1);
    if duration <= 0 {
        max_dur
    } else {
        duration.min(max_dur)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_make_cut_segments_splits_edges_and_remuxes_middle_gops() {
        // 4 GOPs: [0..2s], [2..4s], [4..6s], [6..8s]
        let gop_pts: Vec<Ratio<i64>> = [0, 2, 4, 6].into_iter().map(Ratio::from_integer).collect();
        let gop_dts_start = vec![0, 2000, 4000, 6000];
        let gop_dts_end = vec![1960, 3960, 5960, 7960];

        // Keep [1.0s, 6.5s] -> GOP 0 recode [1..2], GOP 1 remux [2..4], GOP 2 remux [4..6], GOP 3 recode [6..6.5]
        let keep = vec![(Ratio::from_integer(1), Ratio::new(13, 2))];
        let segs = make_cut_segments(
            &gop_pts,
            &gop_dts_start,
            &gop_dts_end,
            Ratio::from_integer(0),
            Ratio::from_integer(8),
            &keep,
            false,
        );

        assert_eq!(segs.len(), 4);
        assert!(segs[0].require_recode);
        assert_eq!(
            (segs[0].start_time, segs[0].end_time),
            (Ratio::from_integer(1), Ratio::from_integer(2))
        );
        assert!(!segs[1].require_recode);
        assert_eq!(segs[1].gop_index, 1);
        assert!(!segs[2].require_recode);
        assert_eq!(segs[2].gop_index, 2);
        assert!(segs[3].require_recode);
        assert_eq!(
            (segs[3].start_time, segs[3].end_time),
            (Ratio::from_integer(6), Ratio::new(13, 2))
        );
    }

    #[test]
    fn test_packet_timestamp_fixer_monotonic_and_duration_backfill() {
        let mut fixer = PacketTimestampFixer::default();
        // Garbage negative flush DTS -> falls back to PTS
        let (p1, d1, dur1) = fixer.fix(Some(100), Some(-5_000_000), 40);
        assert_eq!((p1, d1, dur1), (Some(100), 100, 40));

        // Non-monotonic DTS & PTS < DTS -> bumped to last_dts + 1, duration backfilled
        let (p2, d2, dur2) = fixer.fix(Some(95), Some(90), 0);
        assert_eq!((p2, d2, dur2), (Some(101), 101, 40));

        // Huge bogus DTS > 1e12 -> treated as None -> last_dts + 1
        let (p3, d3, dur3) = fixer.fix(Some(140), Some(9_000_000_000_000), 0);
        assert_eq!((p3, d3, dur3), (Some(140), 102, 40));
    }

    #[test]
    fn test_clamp_subtitle_duration() {
        assert_eq!(clamp_subtitle_duration(1000, 5000, 2500), 1500);
        assert_eq!(clamp_subtitle_duration(1000, 800, 2500), 800);
        assert_eq!(clamp_subtitle_duration(2500, 800, 2500), 1);
        // Duration <= 0 clamps to end boundary instead of blowing up into next clip
        assert_eq!(clamp_subtitle_duration(1000, 0, 2500), 1500);
        assert_eq!(clamp_subtitle_duration(1000, -1, 2500), 1500);
    }

    #[test]
    fn test_fix_subtitle_never_backfills_typical_duration() {
        let mut fixer = PacketTimestampFixer::default();
        let _ = fixer.fix(Some(100), Some(100), 5000);
        assert_eq!(fixer.typical_frame_duration, Some(5000));

        // Subtitle fixer does not inherit the 5000ms duration from earlier cues
        let (p, d, dur) = fixer.fix_subtitle(Some(200), Some(200), 150);
        assert_eq!((p, d, dur), (Some(200), 200, 150));
    }
}
