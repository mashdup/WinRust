//! Decoding of NTFS data-run lists, shared by the MFT reader.
//! Kept free of Windows calls so it can be tested on any host with `rustc --test`.

/// Little-endian integer of `n` bytes at `o`, or None when the slice is too short.
fn le(b: &[u8], o: usize, n: usize) -> Option<u64> {
    let s = b.get(o..o.checked_add(n)?)?;
    Some(s.iter().rev().fold(0u64, |a, &x| (a << 8) | x as u64))
}

/// The LCN delta of a run offset field of `n` bytes, sign-extended.
fn delta(v: u64, n: usize) -> i64 {
    let shift = 64 - 8 * n as u32;
    ((v << shift) as i64) >> shift
}

/// Decodes a run list into (lcn, clusters) pairs; sparse runs have lcn 0.
/// None for a truncated list or a header whose fields cannot be decoded.
pub fn decode(b: &[u8]) -> Option<Vec<(u64, u64)>> {
    let (mut p, mut lcn, mut runs) = (0, 0i64, vec![]);
    while let Some(&h) = b.get(p) {
        if h == 0 {
            break;
        }
        let (ln, on) = ((h & 15) as usize, (h >> 4) as usize);
        if ln > 8 || on > 8 {
            return None; // the fields are at most 8 bytes; a damaged run list says nothing usable
        }
        let clusters = le(b, p + 1, ln)?;
        let off = le(b, p + 1 + ln, on)?;
        let d = if on == 0 { 0 } else { delta(off, on) };
        lcn = lcn.checked_add(d)?;
        runs.push((if on == 0 { 0 } else { lcn as u64 }, clusters));
        p += 1 + ln + on;
    }
    Some(runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_are_decoded_with_signed_offsets() {
        // 2 clusters at LCN 0x10, a sparse run of 3, then 1 cluster one back (delta -1)
        let b = [0x11, 0x02, 0x10, 0x03, 0x03, 0x00, 0x00, 0x11, 0x01, 0xFF, 0x00];
        assert_eq!(decode(&b), Some(vec![(0x10, 2), (0, 3), (0xF, 1)]));
    }

    #[test]
    fn a_header_with_more_than_eight_length_bytes_is_rejected() {
        // ln = 9: a cluster count wider than the u64 it is stored in
        assert_eq!(decode(&[0x09]), None);
    }

    #[test]
    fn an_overflowing_lcn_is_rejected() {
        // a run at i64::MAX followed by a +1 delta cannot be represented
        let b = [0x81, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F, 0x11, 0x01, 0x01];
        assert_eq!(decode(&b), None);
    }

    #[test]
    fn a_header_with_more_than_eight_offset_bytes_is_rejected() {
        // on = 9: no u64 LCN can be stored in a 9-byte offset field
        assert_eq!(decode(&[0x91, 0x01, 1, 2, 3, 4, 5, 6, 7, 8, 9]), None);
    }
}
