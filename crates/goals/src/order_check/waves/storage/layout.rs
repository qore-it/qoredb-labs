use super::*;
use crate::order_check::history::Run;
use crate::order_check::ledger::ballots;
use qoredb_goals::canonical::{is_sha256, sha256_hex};
use qoredb_goals::order::layout::Readback;

const WINDOWS: usize = 3;
const VALUES: u64 = 24;
const COMPLETE_HEADER: usize = 512;
const SLICE_HEADER: usize = 71;

#[derive(Default)]
struct Stats {
    values: u64,
    payload_bytes: u64,
    input_bytes: u64,
    inputs: Vec<u8>,
}

fn letter(verdict: &str) -> Result<&'static str> {
    Ok(match verdict {
        "Committed" => "C",
        "Exists" => "E",
        "ReadOnly" => "R",
        "Conflict" => "F",
        "Policy" => "P",
        _ => return Err(bad("unknown layout vote verdict")),
    })
}

fn put_raw(key: &str, payload: &str) -> Result<Value> {
    Ok(json!({
        "entity": key,
        "event_time": null,
        "operation": {"kind": "put", "payload": payload}
    }))
}

fn book(stats: &mut Stats, payload_len: usize, canonical: &str) -> Result<()> {
    let payload = u64::try_from(payload_len).map_err(|_| bad("layout payload length overflow"))?;
    let input = u64::try_from(canonical.len()).map_err(|_| bad("layout input length overflow"))?;
    stats.values = stats
        .values
        .checked_add(1)
        .ok_or_else(|| bad("layout vote count overflow"))?;
    stats.payload_bytes = stats
        .payload_bytes
        .checked_add(payload)
        .ok_or_else(|| bad("layout payload byte overflow"))?;
    stats.input_bytes = stats
        .input_bytes
        .checked_add(input)
        .ok_or_else(|| bad("layout input byte overflow"))?;
    stats.inputs.extend_from_slice(canonical.as_bytes());
    Ok(())
}

fn validate_run(run: &Run) -> Result<()> {
    require(
        run.inputs.len() == WIDTH
            && run.heads.len() == WIDTH
            && run.claims.len() == WIDTH
            && run.commands.len() == WIDTH
            && run.keys.len() == WIDTH,
        "wrong layout vote width",
    )?;
    let outcomes = run.plan["outcomes"]
        .as_array()
        .ok_or_else(|| bad("missing layout outcome plan"))?;
    require(outcomes.len() == WIDTH, "layout outcome count changed")?;
    for i in 0..WIDTH {
        let recorded = outcomes[i]["verdict"]
            .as_str()
            .ok_or_else(|| bad("missing layout recorded verdict"))?;
        require(
            run.claims[i].1 == recorded,
            "layout claim and outcome disagree",
        )?;
    }
    Ok(())
}

struct SliceRow {
    row: Value,
    canonical: String,
    payload_len: usize,
}

fn slice_row(run: &Run, i: usize) -> Result<SliceRow> {
    let canonical = serde_json::to_string(&run.inputs[i])?;
    let digest = sha256_hex(canonical.as_bytes());
    let verdict = letter(run.claims[i].1)?;
    let payload = format!("Q69:{verdict}:{digest}:{canonical}");
    let header = payload
        .len()
        .checked_sub(canonical.len())
        .ok_or_else(|| bad("slice vote shorter than canonical input"))?;
    require(
        header == SLICE_HEADER
            && is_sha256(&digest)
            && payload.as_bytes().get(SLICE_HEADER..) == Some(canonical.as_bytes()),
        "slice vote header changed",
    )?;
    let head = run.heads[i]["digest"]
        .as_str()
        .ok_or_else(|| bad("missing generated vote head"))?;
    require(is_sha256(head), "invalid generated vote head")?;
    let payload_len = payload.len();
    let row = put_raw(&format!("vote/{head}"), &payload)?;
    Ok(SliceRow {
        row,
        canonical,
        payload_len,
    })
}

pub(in crate::order_check) fn q69_rows(run: &Run) -> Result<Vec<Value>> {
    validate_run(run)?;
    (0..WIDTH).map(|i| Ok(slice_row(run, i)?.row)).collect()
}

fn votes(run: &Run, slices: bool, stats: &mut Stats) -> Result<Vec<Value>> {
    validate_run(run)?;
    let mut rows = Vec::with_capacity(WIDTH);
    if slices {
        for i in 0..WIDTH {
            let SliceRow {
                row,
                canonical,
                payload_len,
            } = slice_row(run, i)?;
            book(stats, payload_len, &canonical)?;
            rows.push(row);
        }
        return Ok(rows);
    }
    let complete = ballots(run, Arm::InlineSeal)?;
    require(complete.len() == WIDTH, "missing complete vote payload")?;
    for (input, row) in run.inputs.iter().zip(complete) {
        let canonical = serde_json::to_string(input)?;
        let payload = row["operation"]["payload"]
            .as_str()
            .ok_or_else(|| bad("missing complete vote payload string"))?;
        let header = payload
            .len()
            .checked_sub(canonical.len())
            .ok_or_else(|| bad("complete vote shorter than canonical input"))?;
        require(
            header <= COMPLETE_HEADER,
            "complete vote header exceeds bound",
        )?;
        book(stats, payload.len(), &canonical)?;
        rows.push(row);
    }
    Ok(rows)
}

pub(in crate::order_check) fn layout_ledger(
    s: &Sample,
    h: &Expected,
    cfg: &Value,
    volumes: &[Option<Value>; 2],
    slices: bool,
    readback: &[Readback; 2],
) -> Result<()> {
    require(
        s.case.path == Schedule::InlineSeal && s.steps.len() == WINDOWS && h.runs.len() == WINDOWS,
        "layout ledger requires three inline windows",
    )?;
    for id in 0..2 {
        let owners = volumes[id]
            .as_ref()
            .ok_or_else(|| bad("unidentified storage owner"))?;
        let rb = &readback[id];
        require(
            usize::from(rb.member) == id
                && rb.values == VALUES
                && (1..=1 << 30).contains(&rb.payload_bytes)
                && (1..=1 << 30).contains(&rb.input_bytes)
                && is_sha256(&rb.input_sha256),
            "invalid layout readback bounds",
        )?;
        let mut stats = Stats::default();
        let (seq, bytes) = charges(s, h, cfg, id, owners, |run| votes(run, slices, &mut stats))?;
        let digest = sha256_hex(&stats.inputs);
        require(
            stats.values == VALUES
                && stats.payload_bytes == rb.payload_bytes
                && stats.input_bytes == rb.input_bytes
                && rb.input_sha256 == digest,
            "layout readback disagrees with stored votes",
        )?;
        require(
            usize::from(s.totals[id].member) == id
                && seq == s.totals[id].ledger_end
                && bytes == s.totals[id].ledger_bytes
                && (1..=1 << 30).contains(&s.totals[id].ledger_bytes),
            "serialized layout approval or proof charges disagree",
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
