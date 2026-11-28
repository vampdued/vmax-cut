//! Pure-Rust Zero-Full-Scan keyframe indexer for MP4/MOV (`moov`/`stss`) and Matroska/WebM
//! (`SeekHead`/`Cues`) containers (ADR-0004, T3.1).
//!
//! Reads only container-level index structures via bounded `seek` + `read` calls, never touching
//! `mdat` or `Cluster` payloads. Returns `Ok(None)` for unsupported or unindexed containers
//! (e.g., MPEG-TS, AVI, fragmented MP4, MKV without `Cues`) so callers fall back transparently
//! to viewport-lazy `ffprobe -read_intervals`.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Hard cap on any single container index read (`moov` or `Cues`) to prevent OOM on corrupt files.
const MAX_INDEX_READ_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum number of top-level boxes/elements to traverse before bailing out.
const MAX_TOP_LEVEL_BOXES: usize = 256;

/// Extract sorted, deduplicated video keyframe PTS timestamps (in seconds) directly from
/// container index tables without scanning media payloads.
pub fn extract_keyframes_fast(path: &Path) -> Result<Option<Vec<f64>>, String> {
    let mut file = File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("Failed to stat file: {e}"))?
        .len();
    if file_len < 12 {
        return Ok(None);
    }

    let mut magic = [0u8; 12];
    file.read_exact(&mut magic)
        .map_err(|e| format!("Failed to read header: {e}"))?;
    file.seek(SeekFrom::Start(0))
        .map_err(|e| format!("Failed to rewind header: {e}"))?;

    // Matroska / WebM EBML header magic: 0x1A 0x45 0xDF 0xA3
    if magic[0..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        return parse_mkv_keyframes(&mut file, file_len);
    }

    // ISO BMFF (MP4 / MOV / M4V): top-level box type at bytes 4..8
    let box_type = &magic[4..8];
    if matches!(
        box_type,
        b"ftyp" | b"moov" | b"mdat" | b"free" | b"skip" | b"wide" | b"pnot"
    ) {
        return parse_mp4_keyframes(&mut file, file_len);
    }

    Ok(None)
}

// ============================================================================
// ISO BMFF (MP4 / MOV) Parser
// ============================================================================

#[derive(Debug, Clone, Copy)]
struct Mp4BoxHeader {
    box_type: [u8; 4],
    data_offset: u64,
    data_size: u64,
    next_offset: u64,
}

fn read_mp4_box_header<R: Read + Seek>(
    reader: &mut R,
    pos: u64,
    limit: u64,
) -> Result<Option<Mp4BoxHeader>, String> {
    if pos + 8 > limit {
        return Ok(None);
    }
    reader
        .seek(SeekFrom::Start(pos))
        .map_err(|e| format!("MP4 seek error: {e}"))?;
    let mut hdr = [0u8; 8];
    if reader.read_exact(&mut hdr).is_err() {
        return Ok(None);
    }
    let size32 = u64::from(u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]));
    let box_type = [hdr[4], hdr[5], hdr[6], hdr[7]];

    let (header_len, total_size) = if size32 == 1 {
        if pos + 16 > limit {
            return Ok(None);
        }
        let mut ext = [0u8; 8];
        reader
            .read_exact(&mut ext)
            .map_err(|e| format!("MP4 largesize read error: {e}"))?;
        let largesize = u64::from_be_bytes(ext);
        if largesize < 16 {
            return Ok(None);
        }
        (16u64, largesize)
    } else if size32 == 0 {
        (8u64, limit.saturating_sub(pos))
    } else if size32 < 8 {
        return Ok(None);
    } else {
        (8u64, size32)
    };

    let next_offset = pos.saturating_add(total_size).min(limit);
    let data_offset = pos + header_len;
    let data_size = next_offset.saturating_sub(data_offset);
    Ok(Some(Mp4BoxHeader {
        box_type,
        data_offset,
        data_size,
        next_offset,
    }))
}

fn parse_mp4_keyframes<R: Read + Seek>(
    reader: &mut R,
    file_len: u64,
) -> Result<Option<Vec<f64>>, String> {
    let mut pos = 0u64;
    let mut moov_slice: Option<Vec<u8>> = None;

    for _ in 0..MAX_TOP_LEVEL_BOXES {
        let Some(hdr) = read_mp4_box_header(reader, pos, file_len)? else {
            break;
        };
        if &hdr.box_type == b"moov" {
            if hdr.data_size > MAX_INDEX_READ_BYTES {
                return Ok(None);
            }
            reader
                .seek(SeekFrom::Start(hdr.data_offset))
                .map_err(|e| format!("MP4 moov seek error: {e}"))?;
            let mut buf = vec![0u8; hdr.data_size as usize];
            reader
                .read_exact(&mut buf)
                .map_err(|e| format!("MP4 moov read error: {e}"))?;
            moov_slice = Some(buf);
            break;
        }
        if hdr.next_offset <= pos {
            break;
        }
        pos = hdr.next_offset;
    }

    let Some(moov) = moov_slice else {
        return Ok(None);
    };

    parse_moov_bytes(&moov)
}

fn iter_mem_boxes(buf: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 8 <= buf.len() {
        let size32 =
            u32::from_be_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as u64;
        let btype = [buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]];
        let (hdr_len, total_size) = if size32 == 1 {
            if pos + 16 > buf.len() {
                break;
            }
            let sz = u64::from_be_bytes([
                buf[pos + 8],
                buf[pos + 9],
                buf[pos + 10],
                buf[pos + 11],
                buf[pos + 12],
                buf[pos + 13],
                buf[pos + 14],
                buf[pos + 15],
            ]);
            if sz < 16 {
                break;
            }
            (16usize, usize::try_from(sz).unwrap_or(usize::MAX))
        } else if size32 == 0 {
            (8usize, buf.len() - pos)
        } else if size32 < 8 {
            break;
        } else {
            (8usize, size32 as usize)
        };
        let end = pos.saturating_add(total_size).min(buf.len());
        if pos + hdr_len > end {
            break;
        }
        out.push((btype, &buf[pos + hdr_len..end]));
        if end <= pos {
            break;
        }
        pos = end;
    }
    out
}

fn parse_moov_bytes(moov: &[u8]) -> Result<Option<Vec<f64>>, String> {
    let children = iter_mem_boxes(moov);

    // Fragmented MP4 (`mvex`) stores samples in `moof`/`traf` fragments across the file;
    // fall back to `ffprobe` rather than returning an incomplete keyframe list.
    if children.iter().any(|(t, _)| t == b"mvex") {
        return Ok(None);
    }

    let mvhd_timescale = children
        .iter()
        .find(|(t, _)| t == b"mvhd")
        .and_then(|(_, b)| parse_mvhd_timescale(b))
        .unwrap_or(1000);

    for (btype, trak_bytes) in &children {
        if btype != b"trak" {
            continue;
        }
        if let Some(kfs) = parse_video_trak(trak_bytes, mvhd_timescale) {
            return Ok(Some(kfs));
        }
    }
    Ok(None)
}

fn parse_mvhd_timescale(b: &[u8]) -> Option<u32> {
    if b.is_empty() {
        return None;
    }
    let version = b[0];
    let offset = if version == 1 { 20 } else { 12 };
    if offset + 4 > b.len() {
        return None;
    }
    let ts = u32::from_be_bytes([b[offset], b[offset + 1], b[offset + 2], b[offset + 3]]);
    (ts > 0).then_some(ts)
}

fn parse_mdhd_timescale(b: &[u8]) -> Option<u32> {
    if b.is_empty() {
        return None;
    }
    let version = b[0];
    let offset = if version == 1 { 20 } else { 12 };
    if offset + 4 > b.len() {
        return None;
    }
    let ts = u32::from_be_bytes([b[offset], b[offset + 1], b[offset + 2], b[offset + 3]]);
    (ts > 0).then_some(ts)
}

/// Extract initial presentation offset in seconds from an optional `edts/elst` edit list.
/// Returns `None` on complex multi-edit timelines or non-1.0 `media_rate` so callers fall back to `ffprobe`.
fn parse_elst_offset_sec(edts: &[u8], mvhd_timescale: u32, mdhd_timescale: u32) -> Option<f64> {
    let Some((_, elst)) = iter_mem_boxes(edts).into_iter().find(|(t, _)| t == b"elst") else {
        return Some(0.0);
    };
    if elst.len() < 8 {
        return Some(0.0);
    }
    let version = elst[0];
    let entry_count = u32::from_be_bytes([elst[4], elst[5], elst[6], elst[7]]) as usize;
    let mut pos = 8usize;
    let mut empty_delay_sec = 0.0f64;
    let mut media_offset: Option<f64> = None;

    for _ in 0..entry_count.min(16) {
        let (seg_dur, media_time, rate_int, rate_frac) = if version == 1 {
            if pos + 20 > elst.len() {
                break;
            }
            let sd = u64::from_be_bytes([
                elst[pos],
                elst[pos + 1],
                elst[pos + 2],
                elst[pos + 3],
                elst[pos + 4],
                elst[pos + 5],
                elst[pos + 6],
                elst[pos + 7],
            ]);
            let mt = i64::from_be_bytes([
                elst[pos + 8],
                elst[pos + 9],
                elst[pos + 10],
                elst[pos + 11],
                elst[pos + 12],
                elst[pos + 13],
                elst[pos + 14],
                elst[pos + 15],
            ]);
            let ri = i16::from_be_bytes([elst[pos + 16], elst[pos + 17]]);
            let rf = i16::from_be_bytes([elst[pos + 18], elst[pos + 19]]);
            pos += 20;
            (sd, mt, ri, rf)
        } else {
            if pos + 12 > elst.len() {
                break;
            }
            let sd = u64::from(u32::from_be_bytes([
                elst[pos],
                elst[pos + 1],
                elst[pos + 2],
                elst[pos + 3],
            ]));
            let mt = i64::from(i32::from_be_bytes([
                elst[pos + 4],
                elst[pos + 5],
                elst[pos + 6],
                elst[pos + 7],
            ]));
            let ri = i16::from_be_bytes([elst[pos + 8], elst[pos + 9]]);
            let rf = i16::from_be_bytes([elst[pos + 10], elst[pos + 11]]);
            pos += 12;
            (sd, mt, ri, rf)
        };

        if media_time == -1 {
            if media_offset.is_some() {
                return None;
            }
            empty_delay_sec += seg_dur as f64 / f64::from(mvhd_timescale.max(1));
        } else {
            if rate_int != 1 || rate_frac != 0 || media_offset.is_some() {
                return None;
            }
            let media_shift_sec = media_time as f64 / f64::from(mdhd_timescale.max(1));
            media_offset = Some(empty_delay_sec - media_shift_sec);
        }
    }
    Some(media_offset.unwrap_or(empty_delay_sec))
}

fn parse_video_trak(trak: &[u8], mvhd_timescale: u32) -> Option<Vec<f64>> {
    let trak_children = iter_mem_boxes(trak);
    let (_, mdia) = trak_children.iter().find(|(t, _)| t == b"mdia")?;
    let mdia_children = iter_mem_boxes(mdia);

    // Confirm handler type is `vide`
    let (_, hdlr) = mdia_children.iter().find(|(t, _)| t == b"hdlr")?;
    if hdlr.len() < 12 || &hdlr[8..12] != b"vide" {
        return None;
    }

    let timescale = mdia_children
        .iter()
        .find(|(t, _)| t == b"mdhd")
        .and_then(|(_, b)| parse_mdhd_timescale(b))?;

    let elst_offset_sec = match trak_children.iter().find(|(t, _)| t == b"edts") {
        Some((_, edts)) => parse_elst_offset_sec(edts, mvhd_timescale, timescale)?,
        None => 0.0,
    };

    let (_, minf) = mdia_children.iter().find(|(t, _)| t == b"minf")?;
    let (_, stbl) = iter_mem_boxes(minf)
        .into_iter()
        .find(|(t, _)| t == b"stbl")?;
    let stbl_children = iter_mem_boxes(stbl);

    let (_, stts_bytes) = stbl_children.iter().find(|(t, _)| t == b"stts")?;
    let (_, stss_bytes) = stbl_children.iter().find(|(t, _)| t == b"stss")?;
    let ctts_bytes = stbl_children
        .iter()
        .find(|(t, _)| t == b"ctts")
        .map(|(_, b)| *b);

    let sync_samples = parse_stss(stss_bytes)?;
    if sync_samples.is_empty() {
        return None;
    }
    let stts_entries = parse_stts(stts_bytes)?;
    let ctts_entries = ctts_bytes.and_then(parse_ctts).unwrap_or_default();

    let mut keyframes = Vec::with_capacity(sync_samples.len());
    let mut sync_iter = sync_samples.into_iter().peekable();

    let mut stts_idx = 0usize;
    let mut stts_rem = stts_entries.first().map(|e| e.0).unwrap_or(0);
    let mut ctts_idx = 0usize;
    let mut ctts_rem = ctts_entries.first().map(|e| e.0).unwrap_or(0);

    let mut cur_sample: u32 = 1;
    let mut cur_dts: i128 = 0;

    while let Some(&target_sample) = sync_iter.peek() {
        if target_sample < cur_sample {
            sync_iter.next();
            continue;
        }

        // Advance `stts` and `ctts` in run-length chunks until `cur_sample == target_sample`.
        while cur_sample < target_sample {
            let need = target_sample - cur_sample;
            if stts_idx >= stts_entries.len() {
                break;
            }
            let step = need.min(stts_rem);
            cur_dts += i128::from(step) * i128::from(stts_entries[stts_idx].1);
            cur_sample += step;
            stts_rem -= step;
            if stts_rem == 0 {
                stts_idx += 1;
                stts_rem = stts_entries.get(stts_idx).map(|e| e.0).unwrap_or(0);
            }

            // Advance ctts by the same `step` samples
            let mut c_adv = step;
            while c_adv > 0 && ctts_idx < ctts_entries.len() {
                let c_step = c_adv.min(ctts_rem);
                c_adv -= c_step;
                ctts_rem -= c_step;
                if ctts_rem == 0 {
                    ctts_idx += 1;
                    ctts_rem = ctts_entries.get(ctts_idx).map(|e| e.0).unwrap_or(0);
                }
            }
        }

        if cur_sample != target_sample {
            break;
        }
        let ctts_off = i128::from(ctts_entries.get(ctts_idx).map(|e| e.1).unwrap_or(0));
        let pts_ticks = cur_dts + ctts_off;
        let pts_sec = (pts_ticks as f64 / f64::from(timescale)) + elst_offset_sec;
        if pts_sec >= -1e-4 {
            keyframes.push(pts_sec.max(0.0));
        }
        sync_iter.next();
    }

    finalize_keyframes(keyframes)
}

fn parse_stss(b: &[u8]) -> Option<Vec<u32>> {
    if b.len() < 8 {
        return None;
    }
    let count = u32::from_be_bytes([b[4], b[5], b[6], b[7]]) as usize;
    let max_avail = (b.len() - 8) / 4;
    let n = count.min(max_avail);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let off = 8 + i * 4;
        out.push(u32::from_be_bytes([
            b[off],
            b[off + 1],
            b[off + 2],
            b[off + 3],
        ]));
    }
    out.sort_unstable();
    out.dedup();
    Some(out)
}

fn parse_stts(b: &[u8]) -> Option<Vec<(u32, u32)>> {
    if b.len() < 8 {
        return None;
    }
    let count = u32::from_be_bytes([b[4], b[5], b[6], b[7]]) as usize;
    let max_avail = (b.len() - 8) / 8;
    let n = count.min(max_avail);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let off = 8 + i * 8;
        let sample_count = u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]);
        let sample_delta = u32::from_be_bytes([b[off + 4], b[off + 5], b[off + 6], b[off + 7]]);
        if sample_count > 0 {
            out.push((sample_count, sample_delta));
        }
    }
    Some(out)
}

fn parse_ctts(b: &[u8]) -> Option<Vec<(u32, i64)>> {
    if b.len() < 8 {
        return None;
    }
    let version = b[0];
    let count = u32::from_be_bytes([b[4], b[5], b[6], b[7]]) as usize;
    let max_avail = (b.len() - 8) / 8;
    let n = count.min(max_avail);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let off = 8 + i * 8;
        let sample_count = u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]);
        let offset = if version == 0 {
            i64::from(u32::from_be_bytes([
                b[off + 4],
                b[off + 5],
                b[off + 6],
                b[off + 7],
            ]))
        } else {
            i64::from(i32::from_be_bytes([
                b[off + 4],
                b[off + 5],
                b[off + 6],
                b[off + 7],
            ]))
        };
        if sample_count > 0 {
            out.push((sample_count, offset));
        }
    }
    Some(out)
}

// ============================================================================
// Matroska / WebM (EBML) Parser
// ============================================================================

const EBML_ID_HEADER: u32 = 0x1A45_DFA3;
const EBML_ID_SEGMENT: u32 = 0x1853_8067;
const EBML_ID_SEEK_HEAD: u32 = 0x114D_9B74;
const EBML_ID_SEEK: u32 = 0x4DBB;
const EBML_ID_SEEK_ID: u32 = 0x53AB;
const EBML_ID_SEEK_POSITION: u32 = 0x53AC;
const EBML_ID_INFO: u32 = 0x1549_A966;
const EBML_ID_TIMESTAMP_SCALE: u32 = 0x002A_D7B1;
const EBML_ID_TRACKS: u32 = 0x1654_AE6B;
const EBML_ID_TRACK_ENTRY: u32 = 0xAE;
const EBML_ID_TRACK_NUMBER: u32 = 0xD7;
const EBML_ID_TRACK_TYPE: u32 = 0x83;
const EBML_ID_CLUSTER: u32 = 0x1F43_B675;
const EBML_ID_CUES: u32 = 0x1C53_BB6B;
const EBML_ID_CUE_POINT: u32 = 0xBB;
const EBML_ID_CUE_TIME: u32 = 0xB3;
const EBML_ID_CUE_TRACK_POSITIONS: u32 = 0xB7;
const EBML_ID_CUE_TRACK: u32 = 0xF7;

/// Read an EBML Element ID (keeping the leading marker bit) from a byte slice.
fn read_ebml_id_slice(buf: &[u8]) -> Option<(u32, usize)> {
    let first = *buf.first()?;
    let len = first.leading_zeros() as usize + 1;
    if len == 0 || len > 4 || len > buf.len() {
        return None;
    }
    let mut id = 0u32;
    for &b in &buf[..len] {
        id = (id << 8) | u32::from(b);
    }
    Some((id, len))
}

/// Read an EBML Data Size VINT (stripping the leading marker bit). Returns `None` for size if unknown.
fn read_ebml_size_slice(buf: &[u8]) -> Option<(Option<u64>, usize)> {
    let first = *buf.first()?;
    let len = first.leading_zeros() as usize + 1;
    if len == 0 || len > 8 || len > buf.len() {
        return None;
    }
    let mask = if len == 8 {
        0u8
    } else {
        (1u8 << (8 - len)) - 1
    };
    let mut val = u64::from(first & mask);
    let mut all_ones = (first & mask) == mask;
    for &b in &buf[1..len] {
        val = (val << 8) | u64::from(b);
        if b != 0xFF {
            all_ones = false;
        }
    }
    Some((if all_ones { None } else { Some(val) }, len))
}

fn read_ebml_uint(buf: &[u8]) -> u64 {
    let mut v = 0u64;
    for &b in buf.iter().take(8) {
        v = (v << 8) | u64::from(b);
    }
    v
}

#[derive(Debug, Clone, Copy)]
struct EbmlFileHeader {
    id: u32,
    data_offset: u64,
    data_size: Option<u64>,
}

fn read_ebml_header_at<R: Read + Seek>(
    reader: &mut R,
    pos: u64,
    file_len: u64,
) -> Result<Option<EbmlFileHeader>, String> {
    if pos + 2 > file_len {
        return Ok(None);
    }
    reader
        .seek(SeekFrom::Start(pos))
        .map_err(|e| format!("MKV seek error: {e}"))?;
    let mut tmp = [0u8; 12];
    let to_read = tmp.len().min((file_len - pos) as usize);
    let n = reader
        .read(&mut tmp[..to_read])
        .map_err(|e| format!("MKV header read error: {e}"))?;
    if n < 2 {
        return Ok(None);
    }
    let Some((id, id_len)) = read_ebml_id_slice(&tmp[..n]) else {
        return Ok(None);
    };
    let Some((data_size, sz_len)) = read_ebml_size_slice(&tmp[id_len..n]) else {
        return Ok(None);
    };
    Ok(Some(EbmlFileHeader {
        id,
        data_offset: pos + (id_len + sz_len) as u64,
        data_size,
    }))
}

fn read_ebml_payload<R: Read + Seek>(
    reader: &mut R,
    hdr: EbmlFileHeader,
    file_len: u64,
) -> Result<Option<Vec<u8>>, String> {
    let Some(sz) = hdr.data_size else {
        return Ok(None);
    };
    if sz > MAX_INDEX_READ_BYTES || hdr.data_offset.saturating_add(sz) > file_len {
        return Ok(None);
    }
    reader
        .seek(SeekFrom::Start(hdr.data_offset))
        .map_err(|e| format!("MKV payload seek error: {e}"))?;
    let mut buf = vec![0u8; sz as usize];
    reader
        .read_exact(&mut buf)
        .map_err(|e| format!("MKV payload read error: {e}"))?;
    Ok(Some(buf))
}

fn iter_ebml_children(buf: &[u8]) -> Vec<(u32, &[u8])> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < buf.len() {
        let Some((id, id_len)) = read_ebml_id_slice(&buf[pos..]) else {
            break;
        };
        let Some((Some(sz), sz_len)) = read_ebml_size_slice(&buf[pos + id_len..]) else {
            break;
        };
        let data_start = pos + id_len + sz_len;
        let data_end = data_start
            .saturating_add(usize::try_from(sz).unwrap_or(usize::MAX))
            .min(buf.len());
        if data_start > data_end {
            break;
        }
        out.push((id, &buf[data_start..data_end]));
        if data_end <= pos {
            break;
        }
        pos = data_end;
    }
    out
}

fn parse_mkv_keyframes<R: Read + Seek>(
    reader: &mut R,
    file_len: u64,
) -> Result<Option<Vec<f64>>, String> {
    // 1. Skip EBML header to find Segment
    let Some(ebml_hdr) = read_ebml_header_at(reader, 0, file_len)? else {
        return Ok(None);
    };
    if ebml_hdr.id != EBML_ID_HEADER {
        return Ok(None);
    }
    let Some(ebml_sz) = ebml_hdr.data_size else {
        return Ok(None);
    };
    let seg_pos = ebml_hdr.data_offset.saturating_add(ebml_sz);
    let Some(seg_hdr) = read_ebml_header_at(reader, seg_pos, file_len)? else {
        return Ok(None);
    };
    if seg_hdr.id != EBML_ID_SEGMENT {
        return Ok(None);
    }

    let seg_data_offset = seg_hdr.data_offset;
    let seg_end = seg_hdr
        .data_size
        .map(|s| seg_data_offset.saturating_add(s).min(file_len))
        .unwrap_or(file_len);

    let mut timestamp_scale: u64 = 1_000_000;
    let mut video_track_num: Option<u64> = None;
    let mut cues_abs_offset: Option<u64> = None;
    let mut info_abs_offset: Option<u64> = None;
    let mut tracks_abs_offset: Option<u64> = None;
    let mut parsed_info = false;
    let mut parsed_tracks = false;
    let mut extra_seek_heads: Vec<u64> = Vec::new();
    let mut visited_seek_heads: Vec<u64> = Vec::new();

    // 2. Scan top-level Segment elements ONLY until the first Cluster (Zero-Full-Scan).
    let mut pos = seg_data_offset;
    for _ in 0..MAX_TOP_LEVEL_BOXES {
        if pos >= seg_end {
            break;
        }
        let Some(hdr) = read_ebml_header_at(reader, pos, seg_end)? else {
            break;
        };
        if hdr.id == EBML_ID_CLUSTER {
            break;
        }
        match hdr.id {
            EBML_ID_SEEK_HEAD => {
                visited_seek_heads.push(pos);
                if let Some(buf) = read_ebml_payload(reader, hdr, seg_end)? {
                    for (cid, cbuf) in iter_ebml_children(&buf) {
                        if cid != EBML_ID_SEEK {
                            continue;
                        }
                        let mut seek_id: Option<u32> = None;
                        let mut seek_pos: Option<u64> = None;
                        for (fid, fbuf) in iter_ebml_children(cbuf) {
                            if fid == EBML_ID_SEEK_ID && !fbuf.is_empty() && fbuf.len() <= 4 {
                                seek_id = Some(read_ebml_uint(fbuf) as u32);
                            } else if fid == EBML_ID_SEEK_POSITION {
                                seek_pos = Some(read_ebml_uint(fbuf));
                            }
                        }
                        if let (Some(sid), Some(spos)) = (seek_id, seek_pos) {
                            let abs = seg_data_offset.saturating_add(spos);
                            match sid {
                                EBML_ID_CUES if cues_abs_offset.is_none() => {
                                    cues_abs_offset = Some(abs);
                                }
                                EBML_ID_INFO if info_abs_offset.is_none() => {
                                    info_abs_offset = Some(abs);
                                }
                                EBML_ID_TRACKS if tracks_abs_offset.is_none() => {
                                    tracks_abs_offset = Some(abs);
                                }
                                EBML_ID_SEEK_HEAD
                                    if extra_seek_heads.len() < 4
                                        && !visited_seek_heads.contains(&abs)
                                        && !extra_seek_heads.contains(&abs) =>
                                {
                                    extra_seek_heads.push(abs);
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            EBML_ID_INFO => {
                if let Some(buf) = read_ebml_payload(reader, hdr, seg_end)? {
                    if let Some(ts) = parse_mkv_timestamp_scale(&buf) {
                        timestamp_scale = ts;
                    }
                    parsed_info = true;
                }
            }
            EBML_ID_TRACKS => {
                if let Some(buf) = read_ebml_payload(reader, hdr, seg_end)? {
                    video_track_num = parse_mkv_video_track_number(&buf);
                    parsed_tracks = true;
                }
            }
            EBML_ID_CUES => {
                cues_abs_offset = Some(pos);
            }
            _ => {}
        }

        let Some(sz) = hdr.data_size else {
            break;
        };
        let next = hdr.data_offset.saturating_add(sz);
        if next <= pos {
            break;
        }
        pos = next;
    }

    // 2b. Follow chained/secondary SeekHead pointers (common in mkvmerge outputs).
    let mut sh_idx = 0usize;
    while (cues_abs_offset.is_none() || !parsed_info || !parsed_tracks)
        && sh_idx < extra_seek_heads.len()
        && visited_seek_heads.len() < 6
    {
        let sh_pos = extra_seek_heads[sh_idx];
        sh_idx += 1;
        if visited_seek_heads.contains(&sh_pos) {
            continue;
        }
        visited_seek_heads.push(sh_pos);
        if let Some(hdr) = read_ebml_header_at(reader, sh_pos, seg_end)?
            && hdr.id == EBML_ID_SEEK_HEAD
            && let Some(buf) = read_ebml_payload(reader, hdr, seg_end)?
        {
            for (cid, cbuf) in iter_ebml_children(&buf) {
                if cid != EBML_ID_SEEK {
                    continue;
                }
                let mut seek_id: Option<u32> = None;
                let mut seek_pos: Option<u64> = None;
                for (fid, fbuf) in iter_ebml_children(cbuf) {
                    if fid == EBML_ID_SEEK_ID && !fbuf.is_empty() && fbuf.len() <= 4 {
                        seek_id = Some(read_ebml_uint(fbuf) as u32);
                    } else if fid == EBML_ID_SEEK_POSITION {
                        seek_pos = Some(read_ebml_uint(fbuf));
                    }
                }
                if let (Some(sid), Some(spos)) = (seek_id, seek_pos) {
                    let abs = seg_data_offset.saturating_add(spos);
                    match sid {
                        EBML_ID_CUES if cues_abs_offset.is_none() => cues_abs_offset = Some(abs),
                        EBML_ID_INFO if info_abs_offset.is_none() => info_abs_offset = Some(abs),
                        EBML_ID_TRACKS if tracks_abs_offset.is_none() => {
                            tracks_abs_offset = Some(abs);
                        }
                        EBML_ID_SEEK_HEAD
                            if extra_seek_heads.len() < 4
                                && !visited_seek_heads.contains(&abs)
                                && !extra_seek_heads.contains(&abs) =>
                        {
                            extra_seek_heads.push(abs);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    // 3. Follow SeekHead pointers if Info or Tracks sat after Clusters.
    if !parsed_info
        && let Some(info_pos) = info_abs_offset
        && let Some(hdr) = read_ebml_header_at(reader, info_pos, seg_end)?
        && hdr.id == EBML_ID_INFO
        && let Some(buf) = read_ebml_payload(reader, hdr, seg_end)?
        && let Some(ts) = parse_mkv_timestamp_scale(&buf)
    {
        timestamp_scale = ts;
    }

    if !parsed_tracks
        && let Some(tracks_pos) = tracks_abs_offset
        && let Some(hdr) = read_ebml_header_at(reader, tracks_pos, seg_end)?
        && hdr.id == EBML_ID_TRACKS
        && let Some(buf) = read_ebml_payload(reader, hdr, seg_end)?
    {
        video_track_num = parse_mkv_video_track_number(&buf);
    }

    // 4. Jump straight to Cues and extract video keyframe timestamps.
    let Some(video_track_num) = video_track_num else {
        return Ok(None);
    };
    let Some(cues_pos) = cues_abs_offset else {
        return Ok(None);
    };
    let Some(cues_hdr) = read_ebml_header_at(reader, cues_pos, seg_end)? else {
        return Ok(None);
    };
    if cues_hdr.id != EBML_ID_CUES {
        return Ok(None);
    }
    let Some(cues_buf) = read_ebml_payload(reader, cues_hdr, seg_end)? else {
        return Ok(None);
    };

    let scale_sec = timestamp_scale as f64 / 1_000_000_000.0;
    let mut keyframes = Vec::new();
    for (cid, cbuf) in iter_ebml_children(&cues_buf) {
        if cid != EBML_ID_CUE_POINT {
            continue;
        }
        let mut cue_time: Option<u64> = None;
        let mut matches_video = false;
        for (pid, pbuf) in iter_ebml_children(cbuf) {
            if pid == EBML_ID_CUE_TIME {
                cue_time = Some(read_ebml_uint(pbuf));
            } else if pid == EBML_ID_CUE_TRACK_POSITIONS {
                for (tid, tbuf) in iter_ebml_children(pbuf) {
                    if tid == EBML_ID_CUE_TRACK && read_ebml_uint(tbuf) == video_track_num {
                        matches_video = true;
                    }
                }
            }
        }
        if matches_video && let Some(ct) = cue_time {
            keyframes.push((ct as f64) * scale_sec);
        }
    }

    Ok(finalize_keyframes(keyframes))
}

fn parse_mkv_timestamp_scale(info_buf: &[u8]) -> Option<u64> {
    for (id, buf) in iter_ebml_children(info_buf) {
        if id == EBML_ID_TIMESTAMP_SCALE {
            let v = read_ebml_uint(buf);
            if v > 0 {
                return Some(v);
            }
        }
    }
    None
}

fn parse_mkv_video_track_number(tracks_buf: &[u8]) -> Option<u64> {
    for (id, entry_buf) in iter_ebml_children(tracks_buf) {
        if id != EBML_ID_TRACK_ENTRY {
            continue;
        }
        let mut track_num: Option<u64> = None;
        let mut track_type: Option<u64> = None;
        for (fid, fbuf) in iter_ebml_children(entry_buf) {
            if fid == EBML_ID_TRACK_NUMBER {
                track_num = Some(read_ebml_uint(fbuf));
            } else if fid == EBML_ID_TRACK_TYPE {
                track_type = Some(read_ebml_uint(fbuf));
            }
        }
        if track_type == Some(1) {
            return track_num;
        }
    }
    None
}

fn finalize_keyframes(mut kfs: Vec<f64>) -> Option<Vec<f64>> {
    if kfs.is_empty() {
        return None;
    }
    kfs.retain(|t| t.is_finite() && *t >= 0.0);
    kfs.sort_by(|a, b| a.total_cmp(b));
    kfs.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    (!kfs.is_empty()).then_some(kfs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn test_mp4_64bit_largesize_header_skip() {
        // Synthetic 64-bit `mdat` header claiming 10 GiB followed by nothing.
        let mut buf = Vec::new();
        buf.extend_from_slice(&1u32.to_be_bytes()); // size == 1 -> 64-bit largesize
        buf.extend_from_slice(b"mdat");
        let ten_gib: u64 = 10 * 1024 * 1024 * 1024;
        buf.extend_from_slice(&ten_gib.to_be_bytes());

        let mut cursor = Cursor::new(buf);
        let hdr = read_mp4_box_header(&mut cursor, 0, ten_gib + 64)
            .expect("parse largesize")
            .expect("header present");
        assert_eq!(&hdr.box_type, b"mdat");
        assert_eq!(hdr.data_offset, 16);
        assert_eq!(hdr.next_offset, ten_gib);
    }

    #[test]
    fn test_ebml_vint_id_and_size_decoding() {
        // Segment ID: 0x18538067 (4 bytes)
        let (id, id_len) = read_ebml_id_slice(&[0x18, 0x53, 0x80, 0x67]).expect("segment id");
        assert_eq!(id, EBML_ID_SEGMENT);
        assert_eq!(id_len, 4);

        // 1-byte size: 0x85 -> 5
        let (sz1, len1) = read_ebml_size_slice(&[0x85]).expect("1-byte size");
        assert_eq!(sz1, Some(5));
        assert_eq!(len1, 1);

        // 2-byte size: 0x40 0x7F -> 127
        let (sz2, len2) = read_ebml_size_slice(&[0x40, 0x7F]).expect("2-byte size");
        assert_eq!(sz2, Some(127));
        assert_eq!(len2, 2);

        // Unknown-size 1-byte VINT: 0xFF -> None
        let (sz_unk, len_unk) = read_ebml_size_slice(&[0xFF]).expect("unknown size");
        assert_eq!(sz_unk, None);
        assert_eq!(len_unk, 1);
    }
}
