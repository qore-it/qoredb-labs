//! Reconstruct each native selected envelope and check its phase accounting.
use super::*;
use crate::order_check::native::oracle;
use order::causal as data;
use order::wave::Shape;

const LIMIT: u64 = 120_000_000_000;
const PAGE: usize = 4096;
const MODES: [u8; 3] = [0, 16, 255];
const SEAL: usize = 136;
const ZERO: &str = "0000000000000000000000000000000000000000000000000000000000000000";

struct Frame {
    bytes: u64,
    sha256: String,
}

struct Image {
    bytes: Vec<u8>,
    sha256: String,
    frames: [Frame; 3],
}

struct Mode {
    policy: u8,
    packed: [u64; 3],
    files: [Image; 2],
}

#[derive(Clone, Copy)]
struct Counts {
    transcript: u64,
    all_bytes: u64,
    all_tokens: u64,
    committed_bytes: u64,
    committed_tokens: u64,
    committed_docs: u64,
}

struct ShapeData {
    records_sha: [String; 3],
    windows: [Counts; 3],
    modes: [Mode; 3],
}

pub(super) struct Expected {
    shapes: [ShapeData; 2],
}

fn shape_index(shape: Shape) -> Result<usize> {
    match shape {
        Shape::Guarded => Ok(0),
        Shape::Reply => Ok(1),
        _ => Err(bad("unknown causal wave shape")),
    }
}

fn policy_index(policy: u8) -> Option<usize> {
    MODES.iter().position(|&mode| mode == policy)
}

fn edit_text(edit: &Value) -> Result<Option<&str>> {
    match edit {
        Value::Object(fields) if fields.len() == 1 => {
            if let Some(value) = fields.get("Put").or_else(|| fields.get("Restore")) {
                return value
                    .as_str()
                    .map(Some)
                    .ok_or_else(|| bad("invalid native edit text"));
            }
            if fields.contains_key("Delete") {
                return Ok(None);
            }
            Err(bad("unknown native edit"))
        }
        Value::String(kind) if kind == "Denied" || kind == "Erased" => Ok(None),
        _ => Err(bad("unknown native edit")),
    }
}

fn counts(run: &history::Run) -> Result<Counts> {
    require(
        run.inputs.len() == 8 && run.claims.len() == 8,
        "native window width changed",
    )?;
    let mut out = Counts {
        transcript: 0,
        all_bytes: 0,
        all_tokens: 0,
        committed_bytes: 0,
        committed_tokens: 0,
        committed_docs: 0,
    };
    for (input, &(_, verdict)) in run.inputs.iter().zip(&run.claims) {
        let size = u64::try_from(serde_json::to_vec(input)?.len())
            .map_err(|_| bad("native transcript size overflow"))?;
        out.transcript = out
            .transcript
            .checked_add(size)
            .ok_or_else(|| bad("native transcript byte overflow"))?;
        let committed = verdict == "Committed";
        let writes = input
            .get("writes")
            .and_then(Value::as_array)
            .ok_or_else(|| bad("missing native writes"))?;
        for write in writes {
            let edit = write
                .get("edit")
                .ok_or_else(|| bad("missing native edit"))?;
            if let Some(text) = edit_text(edit)? {
                let bytes =
                    u64::try_from(text.len()).map_err(|_| bad("native feature byte overflow"))?;
                let tokens = u64::try_from(text.split_ascii_whitespace().count())
                    .map_err(|_| bad("native feature token overflow"))?;
                out.all_bytes = out
                    .all_bytes
                    .checked_add(bytes)
                    .ok_or_else(|| bad("native feature byte overflow"))?;
                out.all_tokens = out
                    .all_tokens
                    .checked_add(tokens)
                    .ok_or_else(|| bad("native feature token overflow"))?;
                if committed {
                    out.committed_bytes = out
                        .committed_bytes
                        .checked_add(bytes)
                        .ok_or_else(|| bad("native feature byte overflow"))?;
                    out.committed_tokens = out
                        .committed_tokens
                        .checked_add(tokens)
                        .ok_or_else(|| bad("native feature token overflow"))?;
                }
            }
            if committed {
                out.committed_docs = out
                    .committed_docs
                    .checked_add(1)
                    .ok_or_else(|| bad("native document count overflow"))?;
            }
        }
    }
    require(
        out.committed_bytes <= out.all_bytes && out.committed_tokens <= out.all_tokens,
        "native committed feature total exceeds supply",
    )?;
    Ok(out)
}

fn widths(trailer: &[u8]) -> Result<[u8; 8]> {
    let docs = *trailer
        .first()
        .ok_or_else(|| bad("missing native metadata"))?;
    let mut left = trailer
        .get(1 + 3 * usize::from(docs)..)
        .ok_or_else(|| bad("lost native lengths"))?;
    let mut result = [0u8; 8];
    for slot in &mut result {
        require(left.len() >= 3, "incomplete native filter")?;
        let width = left[0];
        let count = usize::from(u16::from_be_bytes([left[1], left[2]]));
        let size = count
            .checked_mul(usize::from(width))
            .ok_or_else(|| bad("native filter size overflow"))?
            .div_ceil(8);
        *slot = width;
        left = left
            .get(3 + size..)
            .ok_or_else(|| bad("truncated packed signatures"))?;
    }
    require(left.is_empty(), "unused signature bytes")?;
    Ok(result)
}

fn check_widths(values: [u8; 8], policy: u8) -> Result<()> {
    for width in values {
        let valid = match policy {
            0 => width == 0,
            16 => width == 0 || width == 16,
            255 => matches!(width, 0 | 8 | 12 | 16),
            _ => false,
        };
        require(valid, "native trailer width differs from policy")?;
    }
    Ok(())
}

fn packed(trailer: &[u8], docs: u64) -> Result<u64> {
    let count = *trailer
        .first()
        .ok_or_else(|| bad("missing native metadata"))?;
    require(
        u64::from(count) == docs,
        "native metadata doc count differs",
    )?;
    let metadata = 1usize
        .checked_add(
            usize::try_from(docs)
                .map_err(|_| bad("native document count overflow"))?
                .checked_mul(3)
                .ok_or_else(|| bad("native metadata size overflow"))?,
        )
        .ok_or_else(|| bad("native metadata size overflow"))?;
    let fixed = metadata
        .checked_add(24)
        .ok_or_else(|| bad("native trailer size overflow"))?;
    let bytes = trailer
        .len()
        .checked_sub(fixed)
        .ok_or_else(|| bad("native packed size underflow"))?;
    u64::try_from(bytes).map_err(|_| bad("native packed size overflow"))
}

fn image(
    member: u8,
    policy: u8,
    records: &[Vec<u8>],
    trailers: &[Vec<u8>; 3],
    tip: &str,
) -> Result<Image> {
    let mut previous = ZERO.to_owned();
    let mut bytes = Vec::new();
    let mut frames = Vec::with_capacity(3);
    for (record, trailer) in records.iter().zip(trailers) {
        let length = u32::try_from(record.len()).map_err(|_| bad("native record too large"))?;
        let mut part = b"Q71R".to_vec();
        part.extend([member, policy]);
        part.extend(length.to_le_bytes());
        part.extend(previous.as_bytes());
        part.extend(record);
        part.extend(trailer);
        let digest = sha256_hex(&part);
        part.extend(digest.as_bytes());
        let frame_sha256 = sha256_hex(&part);
        require(
            record.len() <= 6 * PAGE && part.len() <= 7 * PAGE && part.len() - record.len() <= PAGE,
            "native envelope length mismatch",
        )?;
        previous = frame_sha256.clone();
        frames.push(Frame {
            bytes: u64::try_from(part.len()).map_err(|_| bad("native frame overflow"))?,
            sha256: frame_sha256,
        });
        bytes.extend(part);
    }
    let mut seal = b"Q71S".to_vec();
    seal.extend([member, policy, 0, 1]);
    seal.extend(previous.as_bytes());
    seal.extend(tip.as_bytes());
    require(seal.len() == SEAL, "missing final native seal")?;
    bytes.extend(seal);
    let frames: [Frame; 3] = frames
        .try_into()
        .map_err(|_| bad("expected three native frames"))?;
    let sha256 = sha256_hex(&bytes);
    Ok(Image {
        bytes,
        sha256,
        frames,
    })
}

fn shape(domain: [u8; 16], shape: Shape) -> Result<ShapeData> {
    let h = history::waves::expected(domain, shape)?;
    let base = file::oracle::image(domain, shape)?;
    require(
        h.runs.len() == 3 && h.pages.len() == 3 && base.records.len() == 3,
        "incomplete causal native history",
    )?;
    let tip = h.runs[2].tip["digest"]
        .as_str()
        .ok_or_else(|| bad("missing native tip"))?;
    require(is_sha256(tip), "invalid native tip")?;
    let windows: [Counts; 3] = h
        .runs
        .iter()
        .map(counts)
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| bad("expected three native windows"))?;
    let records_sha: [String; 3] = base
        .records
        .iter()
        .map(|record| sha256_hex(record))
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| bad("expected three native records"))?;
    let mut modes = Vec::with_capacity(MODES.len());
    for &policy in &MODES {
        let result = oracle::expected(&h, policy)?;
        let mut packed_bytes = [0u64; 3];
        for (g, trailer) in result.trailers.iter().enumerate() {
            check_widths(widths(trailer)?, policy)?;
            packed_bytes[g] = packed(trailer, windows[g].committed_docs)?;
        }
        let files = [
            image(0, policy, &base.records, &result.trailers, tip)?,
            image(1, policy, &base.records, &result.trailers, tip)?,
        ];
        modes.push(Mode {
            policy,
            packed: packed_bytes,
            files,
        });
    }
    let modes: [Mode; 3] = modes
        .try_into()
        .map_err(|_| bad("expected three native policies"))?;
    Ok(ShapeData {
        records_sha,
        windows,
        modes,
    })
}

impl Expected {
    pub(super) fn build(domain: [u8; 16]) -> Result<Self> {
        Ok(Self {
            shapes: [shape(domain, Shape::Guarded)?, shape(domain, Shape::Reply)?],
        })
    }

    pub(super) fn check(
        &self,
        root: &Path,
        i: usize,
        s: &order::lifecycle::Sample,
        x: &data::Extra,
        ids: &mut std::collections::BTreeSet<(u64, u64)>,
    ) -> Result<()> {
        let shape = &self.shapes[shape_index(s.base.case.shape)?];
        let final_cut = s
            .ranking
            .get(2)
            .ok_or_else(|| bad("missing final ranked cut"))?;
        require(
            final_cut
                .as_array()
                .is_some_and(|pair| pair.len() == 2 && pair.iter().all(Value::is_array)),
            "final ranked cut is not a query pair",
        )?;
        require(&x.current_hits == final_cut, "live rank changed")?;
        let native = x.arm.policy();
        require(
            x.queries == if native.is_some() { [2, 0] } else { [0, 0] },
            "wrong live query count",
        )?;
        require(
            x.current_ns.iter().all(|&n| (1..=LIMIT).contains(&n)),
            "unbounded or missing live rank timing",
        )?;
        for g in 0..3 {
            require(
                s.base.records[g] == shape.records_sha[g],
                "selected record differs from causal history",
            )?;
        }
        let Some(policy) = native else {
            require(x.builds.is_none(), "overlay work on control")?;
            for member in 0..2 {
                absent(root, &format!("selected-{i:03}-{member}.q71"))?;
            }
            return Ok(());
        };
        let slot = policy_index(policy).ok_or_else(|| bad("unknown native policy"))?;
        let mode = &shape.modes[slot];
        require(mode.policy == policy, "inconsistent native policy")?;
        let builds = x
            .builds
            .as_ref()
            .ok_or_else(|| bad("missing native builds"))?;
        let early = x.arm.early();
        for member in 0..2 {
            let expected = &mode.files[member];
            file::physical(
                root,
                &format!("selected-{i:03}-{member}.q71"),
                &expected.sha256,
                &expected.bytes,
                ids,
            )?;
            for g in 0..3 {
                let build = &builds[member][g];
                let through = ((g + 1) * 8) as u64;
                require(
                    build.member == member as u8
                        && build.through == through
                        && build.early == early
                        && build.policy == policy,
                    "mismatched native build identity or policy",
                )?;
                let window = shape.windows[g];
                let (bytes, tokens, discarded_bytes, discarded_tokens) = if early {
                    (
                        window.all_bytes,
                        window.all_tokens,
                        window
                            .all_bytes
                            .checked_sub(window.committed_bytes)
                            .ok_or_else(|| bad("native discarded byte underflow"))?,
                        window
                            .all_tokens
                            .checked_sub(window.committed_tokens)
                            .ok_or_else(|| bad("native discarded token underflow"))?,
                    )
                } else {
                    (window.committed_bytes, window.committed_tokens, 0, 0)
                };
                require(
                    build.transcript_bytes == window.transcript
                        && build.reparsed_bytes == if early { 0 } else { window.transcript }
                        && build.feature_bytes == bytes
                        && build.feature_tokens == tokens
                        && build.discarded_bytes == discarded_bytes
                        && build.discarded_tokens == discarded_tokens
                        && build.packed_bytes == mode.packed[g]
                        && build.frame_bytes == expected.frames[g].bytes
                        && build.frame_sha256 == expected.frames[g].sha256,
                    "wrong native build counts, bytes or digest",
                )?;
                let stamp = &s.base.voters[member][g];
                require(
                    stamp.member == member as u8
                        && stamp.offered_at == g as u64 * 8
                        && stamp.accepted_through == through
                        && stamp.applied_through == through
                        && stamp.record_sha256 == shape.records_sha[g],
                    "native stamp differs from selected window",
                )?;
                let feature_bound = if early { stamp.stage_ns } else { stamp.bind_ns };
                require(
                    build.feature_ns > 0 && build.feature_ns <= feature_bound,
                    "native feature time outside stamp",
                )?;
                require(
                    build.encode_ns > 0 && build.encode_ns <= stamp.bind_ns,
                    "native encode time outside stamp",
                )?;
                let total = build
                    .feature_ns
                    .checked_add(build.encode_ns)
                    .ok_or_else(|| bad("native build timing overflow"))?;
                if !early {
                    require(total <= stamp.bind_ns, "native bind phases exceed stamp")?;
                }
            }
        }
        Ok(())
    }
}

fn absent(root: &Path, name: &str) -> Result<()> {
    match root.join(name).symlink_metadata() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(_) => Err(bad("unexpected selected native file on control")),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests;
