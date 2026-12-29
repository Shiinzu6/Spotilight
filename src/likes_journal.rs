//! Lecture des ajouts et suppressions encore absents des tables LevelDB.
use super::{le, take};
use std::{fs, io::Read, path::Path};

const BLOCK: usize = 32768;
const HEADER: usize = 7;
const MAX_BATCH: usize = 32 * 1024 * 1024;

// CRC32C du type et des octets du fragment, masqué au format LevelDB.
fn checksum(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut crc = i as u32;
            let mut bit = 0;
            while bit < 8 {
                crc = (crc >> 1) ^ if crc & 1 == 1 { 0x82f63b78 } else { 0 };
                bit += 1;
            }
            table[i] = crc;
            i += 1;
        }
        table
    };
    let crc = data
        .iter()
        .fold(!0u32, |c, &b| (c >> 8) ^ TABLE[(c as u8 ^ b) as usize]);
    (!crc).rotate_right(15).wrapping_add(0xa282ead8)
}

fn string<'a>(s: &mut &'a [u8]) -> Option<&'a [u8]> {
    let mut len = 0;
    for shift in (0..=28).step_by(7) {
        let byte = take(s, 1)?[0];
        if shift == 28 && byte > 15 {
            return None;
        }
        len |= ((byte & 127) as usize) << shift;
        if byte < 128 {
            return take(s, len);
        }
    }
    None
}

fn batch(mut s: &[u8], visit: &mut impl FnMut(&[u8], usize, &[u8])) -> Option<()> {
    let first = usize::try_from(u64::from_le_bytes(take(&mut s, 8)?.try_into().ok()?)).ok()?;
    let count = le(take(&mut s, 4)?);
    if first.checked_add(count.saturating_sub(1))? > usize::MAX >> 8 {
        return None;
    }
    // Ne jamais appliquer la moitié d'un WriteBatch invalide.
    let mut changes = Vec::new();
    for i in 0..count {
        let op = take(&mut s, 1)?[0];
        let key = string(&mut s)?;
        let value = match op {
            0 => &[][..],
            1 => string(&mut s)?,
            _ => return None,
        };
        if key.starts_with(b"!col#col#$spotify:track:")
            || key.starts_with(b"!col#col.trk#$spotify:track:")
        {
            changes.push((key, ((first + i) << 8) | op as usize, value));
        }
    }
    if !s.is_empty() {
        return None;
    }
    for (key, seq, value) in changes {
        visit(key, seq, value);
    }
    Some(())
}

fn read_log(
    mut f: impl Read,
    mut remaining: u64,
    visit: &mut impl FnMut(&[u8], usize, &[u8]),
) -> Option<()> {
    let mut block = [0; BLOCK];
    let mut partial: Option<Vec<u8>> = None;
    while remaining > 0 {
        let n = remaining.min(BLOCK as u64) as usize;
        f.read_exact(&mut block[..n]).ok()?;
        remaining -= n as u64;
        let mut s = &block[..n];
        while s.len() >= HEADER {
            let len = le(&s[4..6]);
            if HEADER + len > s.len() {
                // Une écriture en cours peut s'arrêter au milieu du dernier fragment.
                return (HEADER + len <= BLOCK - (n - s.len()) && remaining == 0).then_some(());
            }
            let record = take(&mut s, HEADER + len)?;
            if checksum(&record[6..]) != le(&record[..4]) as u32 {
                return None;
            }
            let data = &record[HEADER..];
            match record[6] {
                1 if partial.is_none() => batch(data, visit)?,
                2 if partial.is_none() => partial = Some(data.to_vec()),
                op @ (3 | 4) => {
                    let buf = partial.as_mut()?;
                    if buf.len() + data.len() > MAX_BATCH {
                        return None;
                    }
                    buf.extend_from_slice(data);
                    if op == 4 {
                        batch(buf, visit)?;
                        partial = None;
                    }
                }
                _ => return None,
            }
        }
        if n == BLOCK && s.iter().any(|&b| b != 0) {
            return None;
        }
    }
    // Un dernier WriteBatch encore fragmenté n'est pas publié.
    Some(())
}

fn sharing_violation(error: &std::io::Error) -> bool {
    cfg!(windows) && error.raw_os_error() == Some(32)
}

pub(super) fn scan_logs(dir: &Path, mut visit: impl FnMut(&[u8], usize, &[u8])) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.into_iter().all(|entry| {
        let Ok(entry) = entry else { return false };
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("log")
            || !path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit()))
        {
            return true;
        }
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            return false;
        }
        let f = match fs::File::open(path) {
            Ok(f) => f,
            // Spotify Windows locks the live WAL. Keep the committed SSTables
            // and pick up pending changes after compaction or on the next read.
            Err(error) if sharing_violation(&error) => return true,
            Err(_) => return false,
        };
        let Ok(meta) = f.metadata() else { return false };
        read_log(f, meta.len(), &mut visit).is_some()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_sharing_violation_allows_an_unreadable_log() {
        // Ailleurs, LevelDB pose un verrou consultatif et le journal reste lisible.
        assert_eq!(
            sharing_violation(&std::io::Error::from_raw_os_error(32)),
            cfg!(windows)
        );
        assert!(!sharing_violation(&std::io::Error::from_raw_os_error(5)));
        assert!(!sharing_violation(&std::io::Error::from_raw_os_error(2)));
    }
    const KEY: &[u8] = b"!col#col#$spotify:track:0123456789abcdefghijkL#";
    const META: &[u8] = b"!col#col.trk#$spotify:track:0123456789abcdefghijkL#";

    fn record(op: u8, data: &[u8]) -> Vec<u8> {
        let mut v = vec![0; 4];
        v.extend((data.len() as u16).to_le_bytes());
        v.push(op);
        v.extend(data);
        let crc = checksum(&v[6..]);
        v[..4].copy_from_slice(&crc.to_le_bytes());
        v
    }

    fn sample() -> Vec<u8> {
        let mut data = 81u64.to_le_bytes().to_vec();
        data.extend(4u32.to_le_bytes());
        for (k, v) in [
            (KEY, Some("add")),
            (b"!col#col#$spotify:album:other#", Some("album")),
            (META, Some("track")),
            (KEY, None),
        ] {
            data.extend([v.is_some() as u8, k.len() as u8]);
            data.extend(k);
            if let Some(value) = v {
                data.push(value.len() as u8);
                data.extend(value.as_bytes());
            }
        }
        data
    }

    #[test]
    fn only_likes_with_sequence_and_delete() {
        let data = record(1, &sample());
        let mut seen = Vec::new();
        read_log(data.as_slice(), data.len() as u64, &mut |k, t, v| {
            seen.push((k.to_vec(), t, v.to_vec()))
        })
        .unwrap();
        assert_eq!(
            seen,
            vec![
                (KEY.to_vec(), 81 * 256 + 1, b"add".to_vec()),
                (META.to_vec(), 83 * 256 + 1, b"track".to_vec()),
                (KEY.to_vec(), 84 * 256, vec![]),
            ]
        );
    }

    #[test]
    fn truncated_tail_is_not_applied() {
        let mut data = record(1, &sample());
        let first = data.len();
        data.extend(record(1, &sample()));
        for n in first..data.len() {
            let mut visits = 0;
            read_log(&data[..n], n as u64, &mut |_, _, _| visits += 1).unwrap();
            assert_eq!(visits, 3);
        }
    }

    #[test]
    fn fragmented_batch_waits_for_last_piece() {
        let mut b = sample();
        b[8] = 5;
        b.extend([1, 1, b'x', 0x80, 0x80, 4]); // 65536 octets
        b.resize(b.len() + 65536, b'X');
        let split = BLOCK - HEADER;
        let mut data = record(2, &b[..split]);
        data.extend(record(3, &b[split..2 * split]));
        read_log(data.as_slice(), data.len() as u64, &mut |_, _, _| panic!()).unwrap();
        data.extend(record(4, &b[2 * split..]));
        let mut visits = 0;
        read_log(data.as_slice(), data.len() as u64, &mut |_, _, _| {
            visits += 1
        })
        .unwrap();
        assert_eq!(visits, 3);
    }

    #[test]
    fn corrupt_or_inconsistent_records_fail_closed() {
        let mut bad_crc = record(1, &sample());
        bad_crc[0] ^= 1;
        let mut bad_seq = sample();
        bad_seq[..8].fill(0xff);
        let mut bad_count = sample();
        bad_count[8] = 5;
        for data in [
            bad_crc,
            record(1, &bad_count),
            record(1, &bad_seq),
            record(4, &sample()),
            record(5, &sample()),
        ] {
            assert!(
                read_log(data.as_slice(), data.len() as u64, &mut |_, _, _| panic!()).is_none()
            );
        }
    }
}
