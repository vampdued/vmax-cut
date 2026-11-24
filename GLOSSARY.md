# VMAX Cut

A single-source video trimmer focused on lossless extraction of songs and scenes from movies and long videos.

## Language

**Source Video**:
The single input video file opened in the workspace for marking and extraction.
_Avoid_: Media asset, input stream, movie file

**Zero-Full-Scan**:
The loading invariant that opening a Source Video reads only container headers and never scans the entire file for keyframes, waveforms, or thumbnails, keeping large remote files (such as 20 GB cloud-mounted movies) instant to open.
_Avoid_: Lazy load, streaming mode

**Segment**:
A marked time interval `[start, end]` sliced from the Source Video, optionally named and toggled for export.
_Avoid_: Clip, range, region

**Cut Mode**:
The interpretation rule for marked Segments during export: **Keep** exports the marked Segments; **Cut** removes them and exports the remaining video.
_Avoid_: Invert mode, trim direction

**Paged Follow**:
The single timeline auto-scroll behavior where the timeline stays still during playback and flips forward one page when the playhead nears the right edge, yielding immediately when the user pans manually.
_Avoid_: Smooth scroll, auto-scroll mode

**Export Tier**:
The ordered fidelity hierarchy for producing output files: **Lossless Copy** (Tier 1, default), **Smart Cut** (Tier 2), and **Re-encode / Intermediate** (Tier 3).
_Avoid_: Export preset, render profile

**Lossless Copy**:
Zero-re-encode stream remuxing that copies original video, audio, and subtitle packets untouched starting on a keyframe.
_Avoid_: Direct copy, fast cut, passthrough

**Keyframe Snap**:
Shifting a Lossless Copy Segment's start point to the nearest preceding keyframe so playback starts cleanly without frozen leading frames.
_Avoid_: Keyframe align, I-frame clamp

**Smart Cut**:
Frame-accurate cutting that stream-copies interior keyframes untouched and re-encodes only the partial boundary GOPs at cut edges.
_Avoid_: Hybrid cut, partial re-encode

**Intermediate**:
An opt-in re-encoded output (such as H.264/HEVC compatibility, ProRes, or FFV1) intended for downstream editing or archival rather than direct playback.
_Avoid_: Transcode, render

**Separate Export**:
The default export shape that writes one output file per Segment, named via the Filename Template.
_Avoid_: Split export, batch cut

**Merged Export**:
An opt-in export shape that stitches all exported Segments into a single continuous output file.
_Avoid_: Concat export, combined export

**Filename Template**:
A configurable token pattern combining source name, Segment title or index, and trim timestamps (`{filename}`, `{segment_name}`, `{index}`, `{start}`, `{end}`) to generate Windows-safe output filenames.
_Avoid_: Output pattern, naming rule

**Track Selection**:
Manual per-stream inclusion checkboxes (defaulting to all video, audio, and subtitle tracks checked) combined with user-configured Language Priority ordering.
_Avoid_: Stream filter, audio preset

**Chapter Marker**:
A named timestamp embedded in the Source Video container (such as MKV or MP4 movie chapters) marking scene or song boundaries, displayed passively on the timeline with one-click import into Segments.
_Avoid_: Bookmark, cue point

**Audio-Only Extraction**:
A secondary utility that exports only the audio stream(s) of marked Segments without video.
_Avoid_: Rip audio, soundtrack export

**Segments Panel**:
The resizable right-hand triage pane listing marked Segments, search filter, and active-Segment In/Out trim controls.
_Avoid_: Sidebar, clip bin, playlist

**Overview Ribbon**:
The permanently 100%-fit upper timeline strip showing all Segments, Chapter Markers, and the active zoom viewport bracket.
_Avoid_: Minimap, top timeline, scrubber bar
