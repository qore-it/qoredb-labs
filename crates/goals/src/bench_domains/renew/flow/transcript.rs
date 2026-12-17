//! Recreate both directions using the oracle's files, never the worker's digests.
use super::*;
use sha2::{Digest, Sha256};
use std::os::unix::fs::MetadataExt;

pub(super) fn verify(
    trial: &Trial<'_>,
    c: Case,
    wire: &Value,
    time: u64,
    seen: &mut BTreeSet<[u8; 16]>,
) -> Result<()> {
    let a = &trial.arm;
    let nonce: [u8; 16] = serde_json::from_value(wire["nonce"].clone())?;
    ensure(seen.insert(nonce), "reused target reader nonce")?;
    let mut header = b"QTF1".to_vec();
    header.extend([
        u8::from(c.mode == "digest"),
        c.target as u8,
        c.held as u8,
        0,
    ]);
    header.extend(a.run.subject.id.0);
    header.extend(oracle::digest_bytes(&trial.generation)?);
    header.extend(nonce);
    header.extend(trial.geometry.ends[c.completed - 1].to_be_bytes());
    let mut hash = Sha256::new();
    hash.update(b"QoreDB/flow/v1");
    hash.update(&header);
    let slots = 2 * c.target..2 * c.target + 2;
    for slot in slots.clone() {
        let meta = a.tier.join(format!("slot-{slot}")).symlink_metadata()?;
        ensure(meta.is_dir(), "missing target reader directory")?;
        hash.update(meta.dev().to_be_bytes());
        hash.update(meta.ino().to_be_bytes());
    }
    let mut files = Vec::new();
    for (path, bytes) in &a.plan.files {
        let unit = a.plan.file_units[path];
        if unit >= c.completed {
            continue;
        }
        for slot in slots.clone() {
            if path.starts_with(format!("slot-{slot}")) {
                let id = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or_else(|| invalid("bad extent identity"))?;
                files.push((unit, slot, oracle::digest_bytes(id)?, bytes));
            }
        }
    }
    files.sort_unstable_by_key(|(unit, slot, ..)| (*unit, *slot));
    let mut request_bytes = header.len();
    let mut reply_bytes = 32;
    let mut media = 0;
    for (i, (_, slot, id, bytes)) in files.iter().enumerate() {
        let mut request = (i as u32).to_be_bytes().to_vec();
        request.push(*slot as u8);
        request.extend((bytes.len() as u64).to_be_bytes());
        request.extend(id);
        request_bytes += request.len();
        media += bytes.len();
        hash.update(&request);
        if c.mode == "digest" {
            let mut reply = Sha256::new();
            reply.update(b"QoreDB/file/v1");
            reply.update(&header);
            reply.update(&request);
            reply.update(Sha256::digest(bytes));
            hash.update(reply.finalize());
            reply_bytes += 32;
        } else {
            hash.update(bytes);
            reply_bytes += bytes.len();
        }
    }
    let elapsed = number(wire, "elapsed_us")?;
    let transcript: [u8; 32] = hash.finalize().into();
    let prefix = trial.geometry.prefix(c.target, c.completed);
    ensure(
        (1..=time).contains(&elapsed)
            && prefix["files"] == files.len()
            && prefix["read_bytes"] == media
            && *wire
                == json!({"mode":c.mode,"nonce":nonce,"requests":files.len(),"request_bytes":request_bytes,
            "reply_bytes":reply_bytes,"media_bytes":media,"transcript":transcript,"elapsed_us":elapsed}),
        "reader transcript, physical binding, elapsed interval or byte charges differ",
    )
}
