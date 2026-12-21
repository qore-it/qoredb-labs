//! Fixed generated input for the bounded import sizing rehearsal.

use std::env;
use std::fs::{DirBuilder, File};
use std::io::{self, BufWriter, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

const CHUNKS: usize = 3;
const PER_CHUNK: usize = 192;
const SIZES: [usize; 8] = [512, 4096, 8192, 16384, 32768, 65536, 131072, 196608];
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const REPEATED: &[u8] = b"catalog-event: generated revision, status=active; ";

fn payload(size: usize, nonce: usize, repeated: bool) -> Vec<u8> {
    let mut state = 0x4ae1_7d38_182d_357b_u64 ^ (nonce as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    (0..size)
        .map(|i| {
            if repeated {
                return REPEATED[i % REPEATED.len()];
            }
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            ALPHABET[(state & 63) as usize]
        })
        .collect()
}

fn event(
    out: &mut impl Write,
    entity: &str,
    time: Option<usize>,
    kind: &str,
    value: &[u8],
) -> io::Result<()> {
    write!(out, r#"{{"entity":"{entity}","#)?;
    if let Some(time) = time {
        write!(out, r#""event_time":{time},"#)?;
    }
    write!(out, r#""operation":{{"kind":"{kind}","#)?;
    let key = if kind == "delete" {
        "reason"
    } else {
        "payload"
    };
    write!(out, r#""{key}":""#)?;
    out.write_all(value)?;
    out.write_all(b"\"}}")
}

fn transaction(out: &mut impl Write, index: usize) -> io::Result<()> {
    out.write_all(b"{")?;
    if index % 13 != 0 {
        write!(out, r#""request_id":"generated/{:04}","#, index + 1)?;
    }
    out.write_all(br#""mutations":["#)?;
    let offset = if index % 11 == 0 {
        (index * 8).saturating_sub(45)
    } else {
        index * 8
    };
    let time = (index % 29 != 4).then_some(1_700_000_000 + offset);
    match index % 32 {
        19 => event(out, "session/expiring", time, "delete", b"generated-expiry")?,
        20 => event(
            out,
            "session/expiring",
            time,
            "restore",
            &payload(8192, index * 2, false),
        )?,
        _ => {
            let entity = if index % 5 < 3 {
                "catalog/hot".to_owned()
            } else {
                format!("catalog/cold-{:02}", (index * 7 + index / 5) % 12)
            };
            event(
                out,
                &entity,
                time,
                "put",
                &payload(SIZES[index % SIZES.len()], index * 2, index % 7 < 3),
            )?;
        }
    }
    if index % 32 == 0 {
        out.write_all(b",")?;
        event(
            out,
            "session/expiring",
            time,
            "put",
            &payload(1024, index * 2 + 1, true),
        )?;
    }
    if index % 24 == 7 {
        out.write_all(b",")?;
        event(
            out,
            "catalog/paired",
            time,
            "put",
            &payload(2048, index * 2 + 1, false),
        )?;
    }
    out.write_all(b"]}\n")
}

fn generate(dir: &Path, scale: usize) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(dir)?;
    let mut order = BufWriter::new(File::create_new(dir.join("order.txt"))?);
    for chunk in 0..CHUNKS * scale {
        let name = format!("part-{:05}.ndjson", chunk + 1);
        let mut file = BufWriter::new(File::create_new(dir.join(&name))?);
        file.write_all(b"\n")?;
        for n in 0..PER_CHUNK {
            transaction(&mut file, chunk * PER_CHUNK + n)?;
        }
        file.flush()?;
        writeln!(order, "{name}")?;
    }
    order.flush()
}

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let dir = args.next();
    let scale = match args.next().as_deref() {
        None => Some(1),
        Some(arg) => match arg.to_str() {
            Some("1") => Some(1),
            Some("4") => Some(4),
            Some("16") => Some(16),
            Some("32") => Some(32),
            _ => None,
        },
    };
    match (dir, scale, args.next()) {
        (Some(dir), Some(scale), None) => generate(Path::new(&dir), scale),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: rust-script tools/generated-import-slice.rs FRESH_EXPORT_DIR [1|4|16|32]",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payloads_are_stable_at_a_seed_and_safe_in_json_strings() {
        let dense = payload(19_001, 11, false);
        assert_eq!(dense, payload(19_001, 11, false));
        assert_ne!(dense, payload(19_001, 12, false));
        assert_eq!(dense.len(), 19_001);
        for value in [dense, payload(19_001, 11, true)] {
            assert!(value.iter().all(|b| b.is_ascii_graphic() || *b == b' '));
            assert!(!value.iter().any(|b| matches!(b, b'\"' | b'\\')));
        }
    }

    #[test]
    fn first_lifecycle_put_delete_restore_is_ordered_in_source() {
        let mut start = Vec::new();
        transaction(&mut start, 0).unwrap();
        let mut delete = Vec::new();
        transaction(&mut delete, 19).unwrap();
        let mut restore = Vec::new();
        transaction(&mut restore, 20).unwrap();
        let start = String::from_utf8(start).unwrap();
        let delete = String::from_utf8(delete).unwrap();
        let restore = String::from_utf8(restore).unwrap();
        assert_eq!(start.matches(r#""kind":"put""#).count(), 2);
        assert!(!start.contains("request_id"));
        assert!(delete.contains(r#""kind":"delete","reason":"generated-expiry""#));
        assert!(restore.contains(r#""kind":"restore","payload":"#));
        for row in [start, delete, restore] {
            assert!(row.contains(r#""entity":"session/expiring""#));
            assert!(row.ends_with("]}\n"));
        }
    }
}
