//! Pure-Rust segment store with Keep/Cut inversion, split, merge, and v1/v2 JSON & CSV I/O.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::{APP_VERSION, PROJECT_SCHEMA_VERSION};
use crate::core::models::{
    CutMode, PROJECT_EXTENSION, ProjectEditorState, ProjectExportState, ProjectExtras, Segment,
    SegmentRecord,
};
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
/// Tolerance for IEEE 754 floating-point subtraction near `MIN_SEGMENT_DURATION`.
const DURATION_EPSILON: f64 = 1e-6;

fn is_auto_time_name(name: &str) -> bool {
    name.starts_with("Segment ") && name.contains('\u{2013}')
}

/// Parse an optional trailing `" (N)"` split suffix (`N >= 1`), returning `(base, Some(N))`.
fn split_numeric_suffix(name: &str) -> (&str, Option<usize>) {
    let trimmed = name.trim();
    if let Some(without_close) = trimmed.strip_suffix(')')
        && let Some((base, num_str)) = without_close.rsplit_once(" (")
        && !base.is_empty()
        && let Ok(n) = num_str.parse::<usize>()
        && n >= 1
    {
        return (base, Some(n));
    }
    (trimmed, None)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProjectFile {
    #[serde(default = "default_schema_version")]
    schema_version: u32,
    #[serde(default)]
    app: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    app_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    saved_at_unix: Option<u64>,
    #[serde(default)]
    video_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    video_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    media_duration_sec: Option<f64>,
    #[serde(default)]
    cut_mode: CutMode,
    #[serde(default)]
    segments: Vec<SegmentRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    editor_state: Option<ProjectEditorState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    export_settings: Option<ProjectExportState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recovery_source_project: Option<String>,
}

/// Result of loading a `.vmaxcut` or legacy `.json` project file, including resolved video path,
/// existence flag, v3 editor/export state extras, and legacy v1 frame-only records.
#[derive(Debug, Clone)]
pub struct LoadedProject {
    pub video_path: PathBuf,
    pub video_exists: bool,
    pub cut_mode: CutMode,
    pub segments: Vec<Segment>,
    pub v1_frame_records: Option<Vec<SegmentRecord>>,
    pub extras: ProjectExtras,
}

/// Compute the default directory and filename (`<stem>.vmaxcut`) for the Save / Save As dialog.
pub fn default_project_save_target(
    video_path: &Path,
    current_project_path: Option<&Path>,
    force_save_as: bool,
) -> (Option<PathBuf>, String) {
    let base_path = if force_save_as {
        current_project_path.unwrap_or(video_path)
    } else {
        video_path
    };
    let dir = base_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf);
    let stem = base_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("project");
    (dir, format!("{stem}.{PROJECT_EXTENSION}"))
}

/// Return the sibling `<video_stem>.vmaxcut` path next to `video_path`.
pub fn sibling_project_path_for_video(video_path: &Path) -> Option<PathBuf> {
    let stem = video_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let parent = video_path.parent().unwrap_or_else(|| Path::new(""));
    Some(parent.join(format!("{stem}.{PROJECT_EXTENSION}")))
}

/// Compute a portable POSIX-style relative path from `base_dir` to `target` when both share
/// the same root/drive prefix; returns `None` across different drives or mixed path roots.
pub fn compute_relative_path(base_dir: &Path, target: &Path) -> Option<String> {
    let base_comps: Vec<Component<'_>> = base_dir.components().collect();
    let target_comps: Vec<Component<'_>> = target.components().collect();
    if base_comps.is_empty() || target_comps.is_empty() {
        return None;
    }
    match (base_comps.first(), target_comps.first()) {
        (Some(Component::Prefix(a)), Some(Component::Prefix(b))) if a != b => return None,
        (Some(Component::Prefix(_)), _) | (_, Some(Component::Prefix(_))) => {
            if base_comps.first() != target_comps.first() {
                return None;
            }
        }
        (Some(Component::RootDir), Some(Component::RootDir)) => {}
        (Some(Component::RootDir), _) | (_, Some(Component::RootDir)) => return None,
        _ => {}
    }

    let mut common = 0usize;
    while common < base_comps.len()
        && common < target_comps.len()
        && base_comps[common] == target_comps[common]
    {
        common += 1;
    }

    let mut parts: Vec<String> = Vec::new();
    for comp in &base_comps[common..] {
        if matches!(comp, Component::Normal(_)) {
            parts.push("..".to_string());
        }
    }
    for comp in &target_comps[common..] {
        match comp {
            Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
            Component::ParentDir => parts.push("..".to_string()),
            _ => {}
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

fn default_schema_version() -> u32 {
    PROJECT_SCHEMA_VERSION
}

#[derive(Debug, Default, Clone)]
pub struct SegmentStore {
    segments: Vec<Segment>,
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
        SEGMENT_PALETTE[0].to_string()
    }

    #[allow(dead_code)]
    pub fn clear(&mut self) {
        self.segments.clear();
    }

    pub fn get_by_uid(&self, uid: &str) -> Option<(usize, &Segment)> {
        self.segments.iter().enumerate().find(|(_, s)| s.uid == uid)
    }

    pub fn add(&mut self, segment: Segment, index: Option<usize>) -> Result<usize, String> {
        if segment.duration() + DURATION_EPSILON < MIN_SEGMENT_DURATION {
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
        if updated.duration() + DURATION_EPSILON < MIN_SEGMENT_DURATION {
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

        if split_sec <= seg.start_sec + MIN_SEGMENT_DURATION - DURATION_EPSILON
            || split_sec >= seg.end_sec - MIN_SEGMENT_DURATION + DURATION_EPSILON
        {
            return Err("Playhead must be strictly inside the segment to split.".to_string());
        }
        let (left_name, right_name) = if is_auto_time_name(&seg.name) {
            (String::new(), String::new())
        } else {
            match split_numeric_suffix(&seg.name) {
                (base, Some(k)) => (format!("{base} ({k})"), format!("{base} ({})", k + 1)),
                (base, None) => (format!("{base} (1)"), format!("{base} (2)")),
            }
        };
        let mut left = Segment::new(seg.start_sec, split_sec, seg.color.clone(), left_name);
        let mut right = Segment::new(split_sec, seg.end_sec, seg.color.clone(), right_name);
        left.enabled = seg.enabled;
        right.enabled = seg.enabled;
        Ok((left, right))
    }

    /// Return true if the selected segments have a gap larger than `tolerance_sec` between them.
    pub fn selection_has_gap(&self, uids: &[String], tolerance_sec: f64) -> bool {
        if uids.len() < 2 {
            return false;
        }
        let uid_set: HashSet<&str> = uids.iter().map(String::as_str).collect();
        let mut selected: Vec<&Segment> = self
            .segments
            .iter()
            .filter(|s| uid_set.contains(s.uid.as_str()))
            .collect();
        if selected.len() < 2 {
            return false;
        }
        selected.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
        let mut running_end = selected[0].end_sec;
        for nxt in &selected[1..] {
            if nxt.start_sec > running_end + tolerance_sec {
                return true;
            }
            running_end = running_end.max(nxt.end_sec);
        }
        false
    }

    /// Validate and return a joined segment spanning `[earliest_start..latest_end]`.
    /// When `allow_gap` is false, requires segments to be adjacent or overlapping within
    /// `tolerance_sec`. Preserves the earliest segment's label (or restores the shared base
    /// name when healing split parts such as `"Song (1)"` and `"Song (2)"`).
    pub fn compute_join(
        &self,
        uids: &[String],
        allow_gap: bool,
        tolerance_sec: f64,
    ) -> Result<Segment, String> {
        if uids.len() < 2 {
            return Err("Select at least two segments to join.".to_string());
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
            if !allow_gap && nxt.start_sec > running_end + tolerance_sec {
                return Err("Segments must be adjacent or overlapping to join.".to_string());
            }
            running_end = running_end.max(nxt.end_sec);
        }

        let start = selected[0].start_sec;
        let joined_name = if is_auto_time_name(&selected[0].name) {
            String::new()
        } else {
            let (first_base, first_num) = split_numeric_suffix(&selected[0].name);
            let all_same_split_family = first_num.is_some()
                && selected.iter().all(|s| {
                    let (b, n) = split_numeric_suffix(&s.name);
                    n.is_some() && b == first_base
                });
            if all_same_split_family {
                first_base.to_string()
            } else {
                selected[0].name.clone()
            }
        };
        let mut merged = Segment::new(start, running_end, selected[0].color.clone(), joined_name);
        merged.enabled = selected.iter().any(|s| s.enabled);
        Ok(merged)
    }

    /// Validate that selected segments are adjacent or overlapping and return the joined segment.
    pub fn compute_merge(&self, uids: &[String], tolerance_sec: f64) -> Result<Segment, String> {
        self.compute_join(uids, false, tolerance_sec)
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

    /// Apply `(uid, enabled)` states in O(N) and return the previous `(uid, old_enabled)` states for undo.
    pub fn apply_enabled_states(&mut self, states: &[(String, bool)]) -> Vec<(String, bool)> {
        let targets: HashMap<&str, bool> = states.iter().map(|(u, b)| (u.as_str(), *b)).collect();
        let mut prev = Vec::with_capacity(states.len());
        for seg in &mut self.segments {
            if let Some(&target) = targets.get(seg.uid.as_str()) {
                prev.push((seg.uid.clone(), seg.enabled));
                seg.enabled = target;
            }
        }
        prev
    }

    /// Return effective `(start_sec, end_sec)` export ranges honoring Keep vs. Cut mode
    /// and per-segment export checkboxes (`Segment::enabled`).
    pub fn export_ranges(&self, media_duration: f64) -> Vec<(f64, f64)> {
        self.export_ranges_with_scope(media_duration, true)
    }

    /// Return effective `(start_sec, end_sec, name)` tuples in exact chronological order,
    /// honoring Keep vs. Cut mode. In Cut mode, complement ranges carry an empty name so
    /// output templates cleanly number them (`Segment 01`, `Segment 02`, ...).
    pub fn export_ranges_with_names(
        &self,
        media_duration: f64,
        checked_only: bool,
    ) -> Vec<(f64, f64, String)> {
        if self.cut_mode == CutMode::Keep {
            let mut ordered: Vec<&Segment> = self
                .segments
                .iter()
                .filter(|s| !checked_only || s.enabled)
                .collect();
            ordered.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
            return ordered
                .into_iter()
                .filter(|s| s.duration() + DURATION_EPSILON >= MIN_SEGMENT_DURATION)
                .map(|s| {
                    (
                        clamp_time(s.start_sec, media_duration),
                        clamp_time(s.end_sec, media_duration),
                        s.name.clone(),
                    )
                })
                .filter(|(st, en, _)| en - st + DURATION_EPSILON >= MIN_SEGMENT_DURATION)
                .collect();
        }
        self.export_ranges_with_scope(media_duration, checked_only)
            .into_iter()
            .map(|(st, en)| (st, en, String::new()))
            .collect()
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
                .filter(|s| s.duration() + DURATION_EPSILON >= MIN_SEGMENT_DURATION)
                .map(|s| {
                    (
                        clamp_time(s.start_sec, media_duration),
                        clamp_time(s.end_sec, media_duration),
                    )
                })
                .filter(|(st, en)| en - st + DURATION_EPSILON >= MIN_SEGMENT_DURATION)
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
            if st - cursor + DURATION_EPSILON >= MIN_SEGMENT_DURATION {
                kept.push((cursor, st));
            }
            cursor = cursor.max(en);
        }
        if media_duration - cursor + DURATION_EPSILON >= MIN_SEGMENT_DURATION {
            kept.push((cursor, media_duration));
        }
        kept
    }

    pub fn save_project_json(&self, path: &Path, video_path: &Path) -> Result<(), String> {
        self.save_project_json_with_extras(path, video_path, &ProjectExtras::default())
    }

    pub fn save_project_json_with_extras(
        &self,
        path: &Path,
        video_path: &Path,
        extras: &ProjectExtras,
    ) -> Result<(), String> {
        let video_rel_path = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .and_then(|dir| compute_relative_path(dir, video_path));
        let saved_at_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .ok();
        let payload = ProjectFile {
            schema_version: PROJECT_SCHEMA_VERSION,
            app: "VMAX Cut".to_string(),
            app_version: Some(APP_VERSION.to_string()),
            saved_at_unix,
            video_path: video_path.to_string_lossy().into_owned(),
            video_rel_path,
            media_duration_sec: extras.media_duration_sec,
            cut_mode: self.cut_mode,
            segments: self.segments.iter().map(Segment::to_record).collect(),
            editor_state: extras.editor_state.clone(),
            export_settings: extras.export_settings.clone(),
            recovery_source_project: extras
                .recovery_source_project
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
        };
        let json = serde_json::to_string_pretty(&payload)
            .map_err(|e| format!("Failed to serialize project: {e}"))?;
        crate::config::atomic_write_string(path, &json)
            .map_err(|e| format!("Failed to save project: {e}"))
    }

    pub fn load_project_json(path: &Path, fallback_fps: f64) -> Result<LoadedProject, String> {
        let raw = fs::read_to_string(path).map_err(|e| format!("Failed to read project: {e}"))?;
        let trimmed = raw.trim_start_matches('\u{feff}');
        let parsed: ProjectFile =
            serde_json::from_str(trimmed).map_err(|e| format!("Invalid project file: {e}"))?;

        if parsed.schema_version == 0 || parsed.schema_version > PROJECT_SCHEMA_VERSION {
            return Err(format!(
                "This project requires a newer version of VMAX Cut (schema v{}, supported up to v{PROJECT_SCHEMA_VERSION}).",
                parsed.schema_version
            ));
        }
        if !parsed.app.trim().is_empty() && !parsed.app.trim().eq_ignore_ascii_case("VMAX Cut") {
            return Err("Not a valid VMAX Cut project file.".to_string());
        }
        if parsed.video_path.trim().is_empty()
            && parsed
                .video_rel_path
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
        {
            return Err(
                "Not a valid VMAX Cut project file (missing source video path).".to_string(),
            );
        }

        let has_v1_frames = parsed
            .segments
            .iter()
            .any(|r| r.start_sec.is_none() && r.start_frame.is_some());
        let mut segments = Vec::with_capacity(parsed.segments.len());
        for rec in &parsed.segments {
            segments.push(Segment::from_record(rec, fallback_fps)?);
        }

        let abs_candidate = PathBuf::from(&parsed.video_path);
        let rel_candidate = parsed.video_rel_path.as_deref().and_then(|rel| {
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|dir| dir.join(rel))
        });

        let (resolved_path, video_exists) = if let Some(ref rel_p) = rel_candidate
            && rel_p.exists()
        {
            (rel_p.clone(), true)
        } else if abs_candidate.exists() {
            (abs_candidate, true)
        } else {
            (abs_candidate, false)
        };

        Ok(LoadedProject {
            video_path: resolved_path,
            video_exists,
            cut_mode: parsed.cut_mode,
            segments,
            v1_frame_records: if has_v1_frames {
                Some(parsed.segments)
            } else {
                None
            },
            extras: ProjectExtras {
                media_duration_sec: parsed.media_duration_sec,
                editor_state: parsed.editor_state,
                export_settings: parsed.export_settings,
                recovery_source_project: parsed
                    .recovery_source_project
                    .filter(|s| !s.trim().is_empty())
                    .map(PathBuf::from),
            },
        })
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
        assert_eq!(merged.name, "Scene");
    }

    #[test]
    fn test_split_preserves_color_avoids_nested_suffixes_and_join_bridges_gaps() {
        let mut store = SegmentStore::new();
        let s = Segment::new(0.0, 30.0, "#22C55E", "Song");
        let uid = s.uid.clone();
        store.add(s, None).unwrap();

        let (left, right) = store.compute_split(&uid, 10.0).unwrap();
        assert_eq!(left.name, "Song (1)");
        assert_eq!(right.name, "Song (2)");
        assert_eq!(right.color, "#22C55E");

        let right_uid = right.uid.clone();
        store.replace_all(vec![left, right]);
        let (mid, tail) = store.compute_split(&right_uid, 20.0).unwrap();
        assert_eq!(mid.name, "Song (2)");
        assert_eq!(tail.name, "Song (3)");

        let a = Segment::new(5.0, 10.0, "#22C55E", "Intro");
        let b = Segment::new(20.0, 25.0, "#F59E0B", "Outro");
        let uids = vec![a.uid.clone(), b.uid.clone()];
        store.replace_all(vec![a, b]);
        assert!(store.selection_has_gap(&uids, 0.05));
        assert!(store.compute_merge(&uids, 0.05).is_err());
        let joined = store.compute_join(&uids, true, 0.05).unwrap();
        assert!((joined.start_sec - 5.0).abs() < 1e-6);
        assert!((joined.end_sec - 25.0).abs() < 1e-6);
        assert_eq!(joined.name, "Intro");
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

        let loaded_proj = SegmentStore::load_project_json(&tmp, 0.0).unwrap();
        let _ = fs::remove_file(&tmp);
        assert_eq!(loaded_proj.video_path, PathBuf::from("clip.mp4"));
        assert_eq!(loaded_proj.cut_mode, CutMode::Keep);
        assert_eq!(loaded_proj.segments.len(), 1);
        assert!((loaded_proj.segments[0].start_sec - 1.5).abs() < 1e-6);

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
            auto_detected: false,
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
