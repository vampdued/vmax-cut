//! Pure-Rust H.264 / H.265 (HEVC) NAL unit inspection and x265 extradata option parsing.
//!
//! Ported from `skeskinen/smartcut` v1.7 (MIT License) `nal_tools.py` & `video_cutter.py`.
//! Handles both 4-byte length-prefixed (AVCC/HVCC in MP4/MKV) and Annex-B (`00 00 01` / `00 00 00 01`)
//! bitstreams so GOP keyframe filtering and HEVC open-GOP CRA/RASL detection are bit-exact.

/// Returns true if `data` starts with an Annex-B 3-byte or 4-byte start code.
pub fn is_annexb(data: &[u8]) -> bool {
    data.starts_with(&[0x00, 0x00, 0x01]) || data.starts_with(&[0x00, 0x00, 0x00, 0x01])
}

/// Extract the highest-priority H.265/HEVC NAL unit type from packet bytes.
///
/// Priority order:
/// 1. Safe keyframes: BLA (`16..=18`) and IDR (`19..=20`) — returned immediately.
/// 2. CRA (`21`) — open-GOP random access point (needs RASL leading-picture handling).
/// 3. Other picture NAL types (`0..=15`, including RADL `6..=7` and RASL `8..=9`).
/// 4. First metadata/parameter-set NAL type (`32..=40`, e.g. VPS/SPS/PPS/AUD).
pub fn get_h265_nal_unit_type(packet_data: &[u8]) -> Option<u8> {
    if packet_data.len() < 6 {
        return None;
    }
    let data_len = packet_data.len();

    // 1. Try 4-byte big-endian length-prefixed format (MP4/ISOBMFF/MKV HVCC).
    // Guard against Annex-B start codes (0x00000001 -> length 1) by requiring nal_length > 4.
    let first_len = u32::from_be_bytes([
        packet_data[0],
        packet_data[1],
        packet_data[2],
        packet_data[3],
    ]) as usize;

    if first_len > 4 && first_len <= data_len - 4 {
        let mut nal_types = Vec::new();
        let mut i = 0usize;
        while i + 4 < data_len {
            let nal_len = u32::from_be_bytes([
                packet_data[i],
                packet_data[i + 1],
                packet_data[i + 2],
                packet_data[i + 3],
            ]) as usize;
            if nal_len < 2 || nal_len > data_len - i - 4 {
                break;
            }
            if i + 5 < data_len {
                let nal_type = (packet_data[i + 4] >> 1) & 0x3F;
                if matches!(nal_type, 16..=20) {
                    return Some(nal_type);
                }
                nal_types.push(nal_type);
            }
            i += 4 + nal_len;
        }
        if let Some(best) = select_h265_priority(&nal_types) {
            return Some(best);
        }
    }

    // 2. Fallback: Annex-B start codes (`00 00 00 01` or `00 00 01`).
    let mut nal_types = Vec::new();
    let mut pos = 0usize;
    while pos + 5 <= data_len {
        let idx4 = find_subslice(&packet_data[pos..], &[0x00, 0x00, 0x00, 0x01]).map(|o| pos + o);
        let idx3 = find_subslice(&packet_data[pos..], &[0x00, 0x00, 0x01]).map(|o| pos + o);
        let (start_idx, prefix_len) = match (idx4, idx3) {
            (None, None) => break,
            (Some(i4), None) => (i4, 4),
            (None, Some(i3)) => (i3, 3),
            (Some(i4), Some(i3)) => {
                if i4 <= i3 {
                    (i4, 4)
                } else {
                    (i3, 3)
                }
            }
        };
        if start_idx + prefix_len + 2 <= data_len {
            let nal_type = (packet_data[start_idx + prefix_len] >> 1) & 0x3F;
            if matches!(nal_type, 16..=20) {
                return Some(nal_type);
            }
            nal_types.push(nal_type);
        }
        pos = start_idx + prefix_len;
    }

    select_h265_priority(&nal_types)
}

fn select_h265_priority(nal_types: &[u8]) -> Option<u8> {
    if nal_types.is_empty() {
        return None;
    }
    if nal_types.contains(&21) {
        return Some(21);
    }
    if let Some(&pic) = nal_types.iter().find(|&&t| t <= 15) {
        return Some(pic);
    }
    Some(nal_types[0])
}

/// Extract the highest-priority H.264/AVC NAL unit type from packet bytes.
///
/// Priority order:
/// 1. IDR (`5`) — returned immediately.
/// 2. Non-IDR picture slices (`1..=4`).
/// 3. First metadata/parameter-set NAL type (`6..=9`, e.g. SEI/SPS/PPS/AUD).
pub fn get_h264_nal_unit_type(packet_data: &[u8]) -> Option<u8> {
    if packet_data.len() < 5 {
        return None;
    }
    let data_len = packet_data.len();

    // 1. Try 4-byte length-prefixed AVCC format.
    let first_len = u32::from_be_bytes([
        packet_data[0],
        packet_data[1],
        packet_data[2],
        packet_data[3],
    ]) as usize;

    if first_len > 4 && first_len <= data_len - 4 {
        let mut nal_types = Vec::new();
        let mut i = 0usize;
        while i + 4 < data_len {
            let nal_len = u32::from_be_bytes([
                packet_data[i],
                packet_data[i + 1],
                packet_data[i + 2],
                packet_data[i + 3],
            ]) as usize;
            if nal_len < 1 || nal_len > data_len - i - 4 {
                break;
            }
            if i + 4 < data_len {
                let nal_type = packet_data[i + 4] & 0x1F;
                if nal_type == 5 {
                    return Some(5);
                }
                nal_types.push(nal_type);
            }
            i += 4 + nal_len;
        }
        if let Some(best) = select_h264_priority(&nal_types) {
            return Some(best);
        }
    }

    // 2. Fallback: Annex-B start codes.
    let mut nal_types = Vec::new();
    let mut pos = 0usize;
    while pos + 4 <= data_len {
        let idx4 = find_subslice(&packet_data[pos..], &[0x00, 0x00, 0x00, 0x01]).map(|o| pos + o);
        let idx3 = find_subslice(&packet_data[pos..], &[0x00, 0x00, 0x01]).map(|o| pos + o);
        let (start_idx, prefix_len) = match (idx4, idx3) {
            (None, None) => break,
            (Some(i4), None) => (i4, 4),
            (None, Some(i3)) => (i3, 3),
            (Some(i4), Some(i3)) => {
                if i4 <= i3 {
                    (i4, 4)
                } else {
                    (i3, 3)
                }
            }
        };
        if start_idx + prefix_len + 1 <= data_len {
            let nal_type = packet_data[start_idx + prefix_len] & 0x1F;
            if nal_type == 5 {
                return Some(5);
            }
            nal_types.push(nal_type);
        }
        pos = start_idx + prefix_len;
    }

    select_h264_priority(&nal_types)
}

fn select_h264_priority(nal_types: &[u8]) -> Option<u8> {
    if nal_types.is_empty() {
        return None;
    }
    if let Some(&pic) = nal_types.iter().find(|&&t| (1..=4).contains(&t)) {
        return Some(pic);
    }
    Some(nal_types[0])
}

/// Safe H.264 keyframe NAL types for cutting: IDR (5), SEI (6), SPS (7), PPS (8).
pub fn is_safe_h264_keyframe_nal(nal_type: Option<u8>) -> bool {
    match nal_type {
        None => true,
        Some(t) => matches!(t, 5 | 6 | 7 | 8),
    }
}

/// Safe H.265 keyframe NAL types for cutting: BLA (16-18), IDR (19-20), CRA (21), VPS/SPS/PPS (32-34).
pub fn is_safe_h265_keyframe_nal(nal_type: Option<u8>) -> bool {
    match nal_type {
        None => true,
        Some(t) => matches!(t, 16..=21 | 32..=34),
    }
}

/// RASL (Random Access Skipped Leading) pictures: types 8 (`RASL_N`) and 9 (`RASL_R`).
pub fn is_rasl_nal_type(nal_type: Option<u8>) -> bool {
    matches!(nal_type, Some(8 | 9))
}

/// RADL (Random Access Decodable Leading) pictures: types 6 (`RADL_N`) and 7 (`RADL_R`).
pub fn is_radl_nal_type(nal_type: Option<u8>) -> bool {
    matches!(nal_type, Some(6 | 7))
}

/// Leading picture (either RASL or RADL) displayed before the associated IRAP/CRA.
pub fn is_leading_picture_nal_type(nal_type: Option<u8>) -> bool {
    is_rasl_nal_type(nal_type) || is_radl_nal_type(nal_type)
}

/// Parse `options: ...` from x265 extradata SEI so re-encoded HEVC edges match the source bitstream,
/// then append `repeat-headers=1` and `info=0` (prevents parameter-set collisions and misleading SEI).
pub fn build_x265_params_from_extradata(extradata: Option<&[u8]>, lossless: bool) -> String {
    let mut params = Vec::new();
    if let Some(bytes) = extradata
        && let Some(pos) = find_subslice(bytes, b"options: ")
    {
        let tail = &bytes[pos + b"options: ".len()..];
        let trimmed = tail.split(|&b| b == 0).next().unwrap_or(tail);
        if let Ok(opt_str) = std::str::from_utf8(trimmed) {
            for token in opt_str.split(' ') {
                let t = token.trim();
                if t.is_empty() {
                    continue;
                }
                let normalized = t.replace(':', ",");
                if normalized.contains('=') {
                    params.push(normalized);
                } else {
                    params.push(format!("{normalized}=1"));
                }
            }
        }
    }
    params.push("repeat-headers=1".to_string());
    params.push("info=0".to_string());
    params.push("log-level=error".to_string());
    if lossless {
        params.push("lossless=1".to_string());
    }
    params.join(":")
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_hvcc_nal(nal_type: u8, payload_len: usize) -> Vec<u8> {
        let total_len = (2 + payload_len) as u32;
        let mut v = total_len.to_be_bytes().to_vec();
        v.push((nal_type & 0x3F) << 1);
        v.push(0x01);
        v.resize(v.len() + payload_len, 0xAA);
        v
    }

    fn make_avcc_nal(nal_type: u8, payload_len: usize) -> Vec<u8> {
        let total_len = (1 + payload_len) as u32;
        let mut v = total_len.to_be_bytes().to_vec();
        v.push(0x60 | (nal_type & 0x1F));
        v.resize(v.len() + payload_len, 0xBB);
        v
    }

    #[test]
    fn test_h265_hvcc_prioritizes_idr_over_vps_sps_and_detects_cra_rasl() {
        // VPS(32) + IDR_W_RADL(19) -> returns 19
        let mut pkt = make_hvcc_nal(32, 6);
        pkt.extend(make_hvcc_nal(19, 8));
        assert_eq!(get_h265_nal_unit_type(&pkt), Some(19));
        assert!(is_safe_h265_keyframe_nal(Some(19)));

        // AUD(35) + CRA(21) -> returns 21
        let mut cra_pkt = make_hvcc_nal(35, 6);
        cra_pkt.extend(make_hvcc_nal(21, 8));
        assert_eq!(get_h265_nal_unit_type(&cra_pkt), Some(21));
        assert!(is_safe_h265_keyframe_nal(Some(21)));

        // RASL_R(9) & RADL_N(6)
        let rasl = make_hvcc_nal(9, 8);
        let radl = make_hvcc_nal(6, 8);
        assert!(is_rasl_nal_type(get_h265_nal_unit_type(&rasl)));
        assert!(is_leading_picture_nal_type(get_h265_nal_unit_type(&rasl)));
        assert!(is_radl_nal_type(get_h265_nal_unit_type(&radl)));
        assert!(!is_rasl_nal_type(get_h265_nal_unit_type(&radl)));
    }

    #[test]
    fn test_h264_avcc_and_annexb_detection() {
        // AVCC: SPS(7) + IDR(5) -> returns 5
        let mut avcc = make_avcc_nal(7, 8);
        avcc.extend(make_avcc_nal(5, 10));
        assert_eq!(get_h264_nal_unit_type(&avcc), Some(5));
        assert!(is_safe_h264_keyframe_nal(Some(5)));
        assert!(!is_annexb(&avcc));

        // Annex-B 4-byte + 3-byte start codes: AUD(9) + non-IDR(1)
        let annexb = vec![
            0x00, 0x00, 0x00, 0x01, 0x09, 0xF0, 0x00, 0x00, 0x01, 0x41, 0x9A,
        ];
        assert!(is_annexb(&annexb));
        assert_eq!(get_h264_nal_unit_type(&annexb), Some(1));
        assert!(!is_safe_h264_keyframe_nal(Some(1)));
    }

    #[test]
    fn test_x265_extradata_param_extraction() {
        let fake_sei = b"\x00\x01x265 (build 199) - options: cpuid=1111039 frame-threads=3 wpp no-pmode sar=1:1\x00";
        let params = build_x265_params_from_extradata(Some(fake_sei), false);
        assert!(params.contains("cpuid=1111039"));
        assert!(params.contains("wpp=1"));
        assert!(params.contains("sar=1,1"));
        assert!(params.contains("repeat-headers=1"));
        assert!(params.contains("info=0"));
    }
}
