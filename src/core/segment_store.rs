//! Pure-Rust segment store with Keep/Cut inversion, split, merge, and v1/v2 JSON & CSV I/O.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::PROJECT_SCHEMA_VERSION;
use crate::core::models::{CutMode, Segment, SegmentRecord};
use crate::core::timecode::clamp_time;

/// High-contrast, VMAX-harmonized segment accent cycle.
pub const SEGMENT_PALETTE: [&str; 8] = [
    "#2F5BFF", // Max Blue
    "#00B4D8", // Cyan
    "#22C55E", // Emerald
    "#F59E0B", // Amber
    "#A855F7", // Violet
    "#EC4899", // Rose
    "#14B8A6", // Teal
    "#F97316", // Orange
];

/// 10 ms minimum floor to prevent zero-length cuts.
pub const MIN_SEGMENT_DURATION: f64 = 0.01;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProjectFile {
    #[serde(default = "default_schema_version")]
    schema_version: u32,
    #[serde(default = "default_app_name")]
    app: String,
    video_path: String,
    #[serde(default)]
    cut_mode: CutMode,
    #[serde(default)]
    segments: Vec<SegmentRecord>,
}

fn default_schema_version() -> u32 {
    PROJECT_SCHEMA_VERSION
}

fn default_app_name() -> String {
    "VMAX Cut".to_string()
}

#[derive(Debug, Default, Clone)]
pub struct SegmentStore {
    segments: Vec<Segment>,
    color_cursor: usize,
    pub cut_mode: CutMode,
}

impl SegmentStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    pub fn len(&self) -> usize {
        self.segments.len()
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    /// Default new clips to cohesive VMAX Max Blue (`#2F5BFF`), matching pro NLE track uniformity.
    /// Users can still tag individual clips with any color from `SEGMENT_PALETTE` via right-click -> Set Color.
    pub fn next_color(&mut self) -> String {
        self.color_cursor = self.color_cursor.wrapping_add(1);
        SEGMENT_PALETTE[0].to_string()
    }

    #[allow(dead_code)]
    pub fn clear(&mut self) {
        self.segments.clear();
        self.color_cursor = 0;
    }

    pub fn get_by_uid(&self, uid: &str) -> Option<(usize, &Segment)> {
        self.segments.iter().enumerate().find(|(_, s)| s.uid == uid)
    }

    pub fn add(&mut self, segment: Segment, index: Option<usize>) -> Result<usize, String> {
        if segment.duration() < MIN_SEGMENT_DURATION - 1e-9 {
            return Err("Segment duration must be at least 10 ms.".to_string());
        }
        let inserted = match index {
            Some(idx) if idx < self.segments.len() => {
                self.segments.insert(idx, segment);
                idx
            }
            _ => {
                self.segments.push(segment);
                self.segments.len() - 1
            }
        };
        Ok(inserted)
    }

    /// Remove one or more segments by UID; returns `(original_index, Segment)` for undo.
    pub fn remove_by_uids(&mut self, uids: &[String]) -> Vec<(usize, Segment)> {
        let uid_set: HashSet<&str> = uids.iter().map(String::as_str).collect();
        let mut removed = Vec::new();
        let mut kept = Vec::with_capacity(self.segments.len());

        for (idx, seg) in self.segments.drain(..).enumerate() {
            if uid_set.contains(seg.uid.as_str()) {
                removed.push((idx, seg));
            } else {
                kept.push(seg);
            }
        }
        self.segments = kept;
        removed
    }

    /// Restore previously removed segments at their original indices in ascending order.
    pub fn restore_removed(&mut self, mut removed: Vec<(usize, Segment)>) {
        removed.sort_by_key(|(idx, _)| *idx);
        for (idx, seg) in removed {
            let insert_at = idx.min(self.segments.len());
            self.segments.insert(insert_at, seg);
        }
    }

    pub fn update(&mut self, uid: &str, mut updated: Segment) -> Result<Option<Segment>, String> {
        if updated.duration() < MIN_SEGMENT_DURATION - 1e-9 {
            return Err("Segment end time must be greater than start time.".to_string());
        }
        let Some(idx) = self.segments.iter().position(|s| s.uid == uid) else {
            return Ok(None);
        };
        updated.uid = uid.to_string();
        let old = std::mem::replace(&mut self.segments[idx], updated);
        Ok(Some(old))
    }

    pub fn replace_all(&mut self, segments: Vec<Segment>) -> Vec<Segment> {
        std::mem::replace(&mut self.segments, segments)
    }

    /// Validate and return two child segments produced by splitting `uid` at `split_sec`.
    pub fn compute_split(
        &mut self,
        uid: &str,
        split_sec: f64,
    ) -> Result<(Segment, Segment), String> {
        let seg = self
            .get_by_uid(uid)
            .map(|(_, s)| s.clone())
            .ok_or_else(|| "Segment not found.".to_string())?;

        if split_sec <= seg.start_sec + MIN_SEGMENT_DURATION
            || split_sec >= seg.end_sec - MIN_SEGMENT_DURATION
        {
            return Err("Playhead must be strictly inside the segment to split.".to_string());
        }
        let mut left = Segment::new(
            seg.start_sec,
            split_sec,
            seg.color.clone(),
            format!("{} (1)", seg.name),
        );
        let mut right = Segment::new(
            split_sec,
            seg.end_sec,
            self.next_color(),
            format!("{} (2)", seg.name),
        );
        left.enabled = seg.enabled;
        right.enabled = seg.enabled;
        Ok((left, right))
    }

    /// Validate that selected segments are adjacent or overlapping and return the merged segment.
    pub fn compute_merge(&self, uids: &[String], tolerance_sec: f64) -> Result<Segment, String> {
        if uids.len() < 2 {
            return Err("Select at least two segments to merge.".to_string());
        }
        let uid_set: HashSet<&str> = uids.iter().map(String::as_str).collect();
        let mut selected: Vec<&Segment> = self
            .segments
            .iter()
            .filter(|s| uid_set.contains(s.uid.as_str()))
            .collect();
        if selected.len() < 2 {
            return Err("Selected segments not found.".to_string());
        }
        selected.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));

        let mut running_end = selected[0].end_sec;
        for nxt in &selected[1..] {
            if nxt.start_sec > running_end + tolerance_sec {
                return Err("Segments must be adjacent or overlapping to merge.".to_string());
            }
            running_end = running_end.max(nxt.end_sec);
        }

        let start = selected[0].start_sec;
        let mut merged = Segment::new(
            start,
            running_end,
            selected[0].color.clone(),
            format!("Merged ({start:.2}s\u{2013}{running_end:.2}s)"),
        );
        merged.enabled = selected.iter().any(|s| s.enabled);
        Ok(merged)
    }

    pub fn sorted_boundaries(&self) -> Vec<f64> {
        let mut pts = Vec::with_capacity(self.segments.len() * 2);
        for seg in &self.segments {
            pts.push(seg.start_sec);
            pts.push(seg.end_sec);
        }
        pts.sort_by(|a, b| a.total_cmp(b));
        pts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        pts
    }

    pub fn enabled_count(&self) -> usize {
        self.segments.iter().filter(|s| s.enabled).count()
    }

    pub fn enabled_duration(&self) -> f64 {
        self.segments
            .iter()
            .filter(|s| s.enabled)
            .map(Segment::duration)
            .sum()
    }

    /// Apply `(uid, enabled)` states and return the previous `(uid, old_enabled)` states for undo.
    pub fn apply_enabled_states(&mut self, states: &[(String, bool)]) -> Vec<(String, bool)> {
        let mut prev = Vec::with_capacity(states.len());
        for (uid, target) in states {
            if let Some(seg) = self.segments.iter_mut().find(|s| s.uid == *uid) {
                prev.push((uid.clone(), seg.enabled));
                seg.enabled = *target;
            }
        }
        prev
    }

    /// Return effective `(start_sec, end_sec)` export ranges honoring Keep vs. Cut mode
    /// and per-segment export checkboxes (`Segment::enabled`).
    pub fn export_ranges(&self, media_duration: f64) -> Vec<(f64, f64)> {
        self.export_ranges_with_scope(media_duration, true)
    }

    /// Return effective `(start_sec, end_sec)` export ranges; when `checked_only` is `false`,
    /// ignores `Segment::enabled` checkboxes and targets all clips.
    pub fn export_ranges_with_scope(
        &self,
        media_duration: f64,
        checked_only: bool,
    ) -> Vec<(f64, f64)> {
        let mut ordered: Vec<&Segment> = self
            .segments
            .iter()
            .filter(|s| !checked_only || s.enabled)
            .collect();
        ordered.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));

        if self.cut_mode == CutMode::Keep {
            return ordered
                .into_iter()
                .filter(|s| s.duration() >= MIN_SEGMENT_DURATION)
                .map(|s| {
                    (
                        clamp_time(s.start_sec, media_duration),
                        clamp_time(s.end_sec, media_duration),
                    )
                })
                .filter(|(st, en)| en - st >= MIN_SEGMENT_DURATION)
                .collect();
        }

        // Cut mode: merge overlapping cut regions, then return their complement.
        let mut merged_cuts: Vec<(f64, f64)> = Vec::new();
        for s in ordered {
            let st = clamp_time(s.start_sec, media_duration);
            let en = clamp_time(s.end_sec, media_duration);
            if en <= st {
                continue;
            }
            if let Some(last) = merged_cuts.last_mut()
                && st <= last.1
            {
                last.1 = last.1.max(en);
            } else {
                merged_cuts.push((st, en));
            }
        }

        let mut kept = Vec::new();
        let mut cursor = 0.0;
        for (st, en) in merged_cuts {
            if st - cursor >= MIN_SEGMENT_DURATION {
                kept.push((cursor, st));
            }
            cursor = cursor.max(en);
        }
        if media_duration - cursor >= MIN_SEGMENT_DURATION {
            kept.push((cursor, media_duration));
        }
        kept
    }

    /// Precomputed sorted active intervals for O(N + M) two-pointer waveform coloring (Audit Fix #6).
    pub fn active_intervals(&self, media_duration: f64) -> Vec<(f64, f64)> {
        self.export_ranges(media_duration)
    }

    pub fn save_project_json(&self, path: &Path, video_path: &Path) -> Result<(), String> {
        let payload = ProjectFile {
            schema_version: PROJECT_SCHEMA_VERSION,
            app: "VMAX Cut".to_string(),
            video_path: video_path.to_string_lossy().into_owned(),
            cut_mode: self.cut_mode,
            segments: self.segments.iter().map(Segment::to_record).collect(),
        };
        let json = serde_json::to_string_pretty(&payload)
            .map_err(|e| format!("Failed to serialize project: {e}"))?;
        fs::write(path, json).map_err(|e| format!("Failed to save project: {e}"))
    }

    pub fn load_project_json(
        path: &Path,
        fallback_fps: f64,
    ) -> Result<(String, CutMode, Vec<Segment>), String> {
        let raw = fs::read_to_string(path).map_err(|e| format!("Failed to read project: {e}"))?;
        let parsed: ProjectFile =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid project JSON: {e}"))?;
        let mut segments = Vec::with_capacity(parsed.segments.len());
        for rec in &parsed.segments {
            segments.push(Segment::from_record(rec, fallback_fps)?);
        }
        Ok((parsed.video_path, parsed.cut_mode, segments))
    }

    pub fn export_csv(&self, path: &Path) -> Result<(), String> {
        let mut ordered: Vec<&Segment> = self.segments.iter().collect();
        ordered.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
        let mut wtr =
            csv::Writer::from_path(path).map_err(|e| format!("Failed to open CSV: {e}"))?;
        wtr.write_record(["start_sec", "end_sec", "name"])
            .map_err(|e| format!("CSV header error: {e}"))?;
        for seg in ordered {
            wtr.write_record([
                format!("{:.6}", seg.start_sec),
                format!("{:.6}", seg.end_sec),
                seg.name.clone(),
            ])
            .map_err(|e| format!("CSV write error: {e}"))?;
        }
        wtr.flush().map_err(|e| format!("CSV flush error: {e}"))
    }

    /// Parse CSV in seconds (`start_sec,end_sec[,name]`) or legacy integer frames.
    pub fn parse_csv(path: &Path, fallback_fps: f64) -> Result<Vec<Segment>, String> {
        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .from_path(path)
            .map_err(|e| format!("Failed to open CSV: {e}"))?;
        let rows: Vec<csv::StringRecord> = rdr.records().filter_map(Result::ok).collect();
        if rows.is_empty() {
            return Ok(Vec::new());
        }

        let header: Vec<String> = rows[0]
            .iter()
            .map(|c| c.trim().to_ascii_lowercase())
            .collect();
        let is_frame_csv =
            header.iter().any(|h| h == "start_frame") && header.iter().any(|h| h == "end_frame");
        let start_row = usize::from(
            header
                .iter()
                .any(|h| matches!(h.as_str(), "start_sec" | "start_frame" | "start")),
        );

        let mut parsed = Vec::new();
        for (i, row) in rows[start_row..].iter().enumerate() {
            if row.len() < 2 {
                continue;
            }
            let (Ok(mut v0), Ok(mut v1)) =
                (row[0].trim().parse::<f64>(), row[1].trim().parse::<f64>())
            else {
                continue;
            };
            if is_frame_csv {
                if fallback_fps <= 0.0 {
                    continue;
                }
                v0 /= fallback_fps;
                v1 /= fallback_fps;
            }
            if v1 <= v0 {
                continue;
            }
            let name = row.get(2).map(str::trim).unwrap_or("");
            let color = SEGMENT_PALETTE[i % SEGMENT_PALETTE.len()];
            parsed.push(Segment::new(v0, v1, color, name));
        }
        Ok(parsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::SegmentRecord;

    #[test]
    fn test_multi_delete_and_restore() {
        let mut store = SegmentStore::new();
        let s1 = Segment::new(0.0, 5.0, "#2F5BFF", "A");
        let s2 = Segment::new(6.0, 10.0, "#00B4D8", "B");
        let s3 = Segment::new(12.0, 15.0, "#22C55E", "C");
        let uids = vec![s1.uid.clone(), s3.uid.clone()];
        store.add(s1, None).unwrap();
        store.add(s2, None).unwrap();
        store.add(s3, None).unwrap();

        let removed = store.remove_by_uids(&uids);
        let names: Vec<&str> = store.segments().iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["B"]);

        store.restore_removed(removed);
        let names: Vec<&str> = store.segments().iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["A", "B", "C"]);
    }

    #[test]
    fn test_split_and_merge() {
        let mut store = SegmentStore::new();
        let s = Segment::new(10.0, 20.0, "#2F5BFF", "Scene");
        let uid = s.uid.clone();
        store.add(s, None).unwrap();

        let (left, right) = store.compute_split(&uid, 14.5).unwrap();
        assert!((left.start_sec - 10.0).abs() < 1e-6);
        assert!((left.end_sec - 14.5).abs() < 1e-6);
        assert!((right.start_sec - 14.5).abs() < 1e-6);
        assert!((right.end_sec - 20.0).abs() < 1e-6);

        let merge_uids = vec![left.uid.clone(), right.uid.clone()];
        store.replace_all(vec![left, right]);
        let merged = store.compute_merge(&merge_uids, 0.05).unwrap();
        assert!((merged.start_sec - 10.0).abs() < 1e-6);
        assert!((merged.end_sec - 20.0).abs() < 1e-6);
    }

    #[test]
    fn test_cut_mode_inversion() {
        let mut store = SegmentStore::new();
        store
            .add(Segment::new(10.0, 20.0, "#2F5BFF", ""), None)
            .unwrap();
        store
            .add(Segment::new(40.0, 50.0, "#00B4D8", ""), None)
            .unwrap();
        store.cut_mode = CutMode::Cut;
        assert_eq!(
            store.export_ranges(60.0),
            vec![(0.0, 10.0), (20.0, 40.0), (50.0, 60.0)]
        );
    }

    #[test]
    fn test_json_roundtrip_and_v1_migration() {
        let mut store = SegmentStore::new();
        store
            .add(Segment::new(1.5, 4.25, "#2F5BFF", "Intro"), None)
            .unwrap();
        let tmp = std::env::temp_dir().join(format!("vmax_test_{}.json", uuid::Uuid::new_v4()));
        store
            .save_project_json(&tmp, Path::new("clip.mp4"))
            .unwrap();

        let (vid, mode, loaded) = SegmentStore::load_project_json(&tmp, 0.0).unwrap();
        let _ = fs::remove_file(&tmp);
        assert_eq!(vid, "clip.mp4");
        assert_eq!(mode, CutMode::Keep);
        assert_eq!(loaded.len(), 1);
        assert!((loaded[0].start_sec - 1.5).abs() < 1e-6);

        // Legacy v1 frame-based migration
        let legacy_rec = SegmentRecord {
            uid: None,
            start_sec: None,
            end_sec: None,
            start_frame: Some(60),
            end_frame: Some(120),
            color: Some("#ff5757".to_string()),
            name: Some("Old".to_string()),
            enabled: true,
        };
        let legacy = Segment::from_record(&legacy_rec, 30.0).unwrap();
        assert!((legacy.start_sec - 2.0).abs() < 1e-6);
        assert!((legacy.end_sec - 4.0).abs() < 1e-6);
        assert!(legacy.enabled);
    }

    #[test]
    fn test_disabled_segments_excluded_from_export_keep_and_cut_modes() {
        let mut store = SegmentStore::new();
        let s1 = Segment::new(5.0, 15.0, "#2F5BFF", "Keep A");
        let mut s2 = Segment::new(20.0, 30.0, "#2F5BFF", "Skip B");
        s2.enabled = false;
        let s3 = Segment::new(40.0, 50.0, "#2F5BFF", "Keep C");
        store.add(s1, None).unwrap();
        store.add(s2, None).unwrap();
        store.add(s3, None).unwrap();

        assert_eq!(store.enabled_count(), 2);
        assert!((store.enabled_duration() - 20.0).abs() < 1e-6);
        assert_eq!(store.export_ranges(60.0), vec![(5.0, 15.0), (40.0, 50.0)]);

        // In Cut Mode, only enabled clips are removed; disabled clip [20..30] remains kept
        store.cut_mode = CutMode::Cut;
        assert_eq!(
            store.export_ranges(60.0),
            vec![(0.0, 5.0), (15.0, 40.0), (50.0, 60.0)]
        );
    }

    #[test]
    fn test_legacy_json_without_enabled_field_defaults_to_true() {
        let raw = r#"{
            "schema_version": 2,
            "app": "VMAX Cut",
            "video_path": "demo.mp4",
            "cut_mode": "keep",
            "segments": [{"start_sec": 1.0, "end_sec": 3.5, "name": "Legacy"}]
        }"#;
        let parsed: ProjectFile = serde_json::from_str(raw).unwrap();
        let seg = Segment::from_record(&parsed.segments[0], 24.0).unwrap();
        assert!(seg.enabled);
    }

    #[test]
    fn test_export_ranges_with_scope_all_vs_checked() {
        let mut store = SegmentStore::new();
        store
            .add(Segment::new(0.0, 5.0, "#2F5BFF", "A"), None)
            .unwrap();
        let mut b = Segment::new(10.0, 15.0, "#2F5BFF", "B");
        b.enabled = false;
        store.add(b, None).unwrap();

        assert_eq!(store.export_ranges_with_scope(30.0, true), vec![(0.0, 5.0)]);
        assert_eq!(
            store.export_ranges_with_scope(30.0, false),
            vec![(0.0, 5.0), (10.0, 15.0)]
        );
    }
}
