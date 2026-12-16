//! Fixed-cost sensitivity for two unavailable groups, not a new storage format.
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{env, error::Error, fs, io::Read, path::Path};

#[cfg(test)]
#[path = "extent-domains/tests.rs"]
mod tests;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const MAX_REPORT: u64 = 32 * 1024 * 1024;

fn number(v: &Value) -> Result<u64> {
    v.as_u64()
        .ok_or_else(|| "missing or invalid unsigned count".into())
}

fn array(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "missing array".into())
}

fn sum(values: &[u64]) -> Result<u64> {
    values
        .iter()
        .try_fold(0u64, |a, b| a.checked_add(*b))
        .ok_or_else(|| "rate overflow".into())
}

struct Sample {
    lengths: Vec<u64>,
    masks: Vec<u8>,
    logical: u64,
    history: u64,
    repair: u64,
    audit: u64,
    shared: u64,
    link: u64,
    foreground: u64,
    replay: u64,
    cold: u64,
    catalog: u64,
}

fn mask_stream(schedule: &Value, lengths: &[u64]) -> Result<Vec<u8>> {
    match schedule["mode"].as_str() {
        Some("balanced") if schedule["plan"].is_null() => {
            let mut buckets = [0u64; 8];
            Ok(lengths
                .iter()
                .map(|n| {
                    let i = (0..8).min_by_key(|&i| buckets[i]).expect("eight buckets");
                    buckets[i] += n.div_ceil(2);
                    i as u8 | ((i.count_ones() as u8 & 1) << 3)
                })
                .collect())
        }
        Some("online" | "window") => {
            let masks = array(&schedule["plan"]["masks"])?;
            if masks.len() != lengths.len() {
                return Err("one mask per range is required".into());
            }
            masks
                .iter()
                .map(|x| match x.as_u64() {
                    Some(n @ 0..=15) => Ok(n as u8),
                    _ => Err("invalid slot mask".into()),
                })
                .collect()
        }
        _ => Err("unknown control placement".into()),
    }
}

fn grouped<'a>(v: &'a Value, key: &str) -> Result<&'a Value> {
    let arms = array(v)?;
    let mut candidates = arms.iter().filter(|r| {
        matches!(
            (
                r["schedule"]["marker"].as_u64(),
                r["metadata"]["retained_bytes"].as_u64()
            ),
            (Some(108), Some(172)) | (Some(172), Some(236))
        )
    });
    let run = candidates.next().ok_or("missing grouped run")?;
    if arms.len() != 2
        || candidates.next().is_some()
        || run["inventory"]["manifest_sha256"] != key
        || arms.iter().any(|r| {
            r["inventory"]["manifest_sha256"] != key
                || r["inventory"]["ranges"] != run["inventory"]["ranges"]
                || r["inventory"]["object_bytes"] != run["inventory"]["object_bytes"]
                || r["schedule"] != run["schedule"]
        })
    {
        return Err("unmatched inventory or schedule".into());
    }
    Ok(run)
}

impl Sample {
    fn load(report: &Value) -> Result<Self> {
        let cmp = &report["comparison"];
        let digest = cmp["manifest_sha256"]
            .as_str()
            .ok_or("missing range manifest")?;
        if report["schema"] != "qoredb-goals/bench-extent/v1"
            || report["status"] != "passed"
            || digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("expected a passed bench-extent report".into());
        }
        let arm = grouped(&report["runs"], digest)?;
        let schedule = &arm["schedule"];
        let values = array(&schedule["lengths"])?;
        if !(2..=255).contains(&values.len()) {
            return Err("invalid range count".into());
        }
        let lengths = values.iter().map(number).collect::<Result<Vec<_>>>()?;
        let sizes = array(&report["sizes"]["payload_bytes"])?;
        if sizes.len() != lengths.len()
            || lengths.iter().any(|&v| !(1..=8_388_608).contains(&v))
            || sizes
                .iter()
                .any(|v| !matches!(v.as_u64(), Some(128..=8192)))
        {
            return Err("invalid encoded or logical range sizes".into());
        }
        let logical = 6 * sizes
            .iter()
            .map(|v| v.as_u64().expect("checked size"))
            .sum::<u64>();
        let count = lengths.len() as u64;
        if cmp["logical_bytes"] != logical
            || arm["inventory"]["ranges"] != count
            || arm["inventory"]["object_bytes"] != lengths.iter().sum::<u64>()
        {
            return Err("range inventory mismatch".into());
        }
        let masks = mask_stream(schedule, &lengths)?;
        let wrapper = if schedule["mode"] == "balanced" {
            108
        } else {
            172
        };
        let route = 268 + wrapper + 64;
        let policies = array(&cmp["extents"]["policies"])?;
        let mut serial = policies.iter().filter(|p| p["label"] == "extent");
        let policy = serial.next().ok_or("missing serial grouped arm")?;
        let turns = number(&policy["turns"])?;
        if serial.next().is_some()
            || policy["grouped"] != true
            || schedule["marker"] != wrapper
            || !(1..=count).contains(&turns)
        {
            return Err("invalid route or turn count".into());
        }
        let budget = &report["budget"]["values"];
        if budget["schema"] != "qoredb-goals/pack-budget/v1" {
            return Err("unknown budget schema".into());
        }
        let a = &arm["assessment"];
        let sample = Self {
            masks,
            logical,
            history: number(&budget["history_bytes"])?,
            repair: number(&budget["repair_seconds"])?,
            audit: number(&budget["audit_seconds"])?,
            shared: number(&budget["shared_bps"])?,
            link: number(&budget["link_bps"])?,
            foreground: sum(&[
                number(&a["movement_bps"])?,
                number(&a["scan_bps"])?,
                number(&a["point_bps"])?,
            ])?,
            replay: number(&arm["metadata"]["audit_replay_bytes"])?,
            cold: 2 * (lengths[0].div_ceil(2) + lengths[lengths.len() - 1].div_ceil(2))
                + 16 * route
                + 4 * 408,
            catalog: 408 * count + 57 * turns + 2 * route,
            lengths,
        };
        if sample.history == 0
            || sample.link == 0
            || sample.shared == 0
            || sample.repair == 0
            || sample.audit <= sample.repair
        {
            return Err("positive budgets and a handback window are required".into());
        }
        let (base, links) = sample.project(2)?;
        let cost = &policy["cost"];
        if schedule["loads"]["links"] != json!(links)
            || base["peak_link_bytes"] != arm["row"]["peak_link_bytes"]
            || base["stored_bytes"] != arm["row"]["coded_bytes"]
            || base["link_bps"] != cost["link_bps"]
            || cost["cold_open_bytes"] != sample.cold
            || cost["catalog_bytes_per_sweep"] != sample.catalog
            || cost["logical_bytes"] != logical
            || cost["history_bytes"] != sample.history
            || cost["rescheduled_shared_bps"] != base["shared_bps"]
        {
            return Err("could not reproduce the measured four-group control".into());
        }
        Ok(sample)
    }

    fn rate(&self, bytes: u64, seconds: u64) -> Result<u64> {
        Ok(u64::try_from(
            (u128::from(bytes) * u128::from(self.history))
                .div_ceil(u128::from(self.logical) * u128::from(seconds)),
        )?)
    }

    fn project(&self, k: usize) -> Result<(Value, Vec<Vec<u64>>)> {
        let n = k + 2;
        let mut links = vec![vec![0u64; 2 * n]; 2 * n];
        let mut largest = 0;
        let mut h = 0;
        for (&length, &mask) in self.lengths.iter().zip(&self.masks) {
            let piece = length.div_ceil(k as u64);
            h += piece;
            largest = largest.max(piece);
            let mut slots: Vec<_> = (0..4)
                .map(|i| 2 * i + usize::from((mask >> i) & 1))
                .collect();
            for group in 4..n {
                let next = [2 * group, 2 * group + 1]
                    .into_iter()
                    .min_by_key(|&slot| {
                        let mut incident: Vec<_> = slots.iter().map(|&j| links[j][slot]).collect();
                        incident.sort_unstable_by(|a, b| b.cmp(a));
                        incident
                    })
                    .expect("two slots");
                slots.push(next);
            }
            for &src in &slots {
                for &dst in &slots {
                    if src != dst {
                        links[src][dst] += piece;
                    }
                }
            }
        }
        let peak = *links.iter().flatten().max().expect("link matrix");
        let link = self.rate(peak, self.repair)?;
        let floor = self.rate(largest.max(h.div_ceil(4)), self.repair)?;
        let stored = n as u64 * h;
        let replace = self.rate(stored + self.cold + self.catalog, self.repair)?;
        let returning = self.rate(k as u64 * h + self.catalog, self.audit - self.repair)?;
        let shared = sum(&[
            self.foreground,
            self.rate(self.replay, self.audit)?,
            replace.max(returning),
        ])?;
        let usable = |x: u64| (u128::from(x) * 4 / 5) as u64;
        // Spread symbols as evenly as possible, then remove the two largest sites.
        let remaining = 2 * (n / 4) + (n % 4).saturating_sub(2);
        let row = json!({
            "independent_groups":n, "slots":2*n, "survivors_required":k,
            "survivors_if_folded_onto_four_sites":remaining,
            "decodable_if_folded":remaining >= k,
            "bytes_per_group":h, "stored_bytes":stored, "peak_link_bytes":peak,
            "floor_link_bps":floor, "link_bps":link, "shared_bps":shared,
            "floor_exceeds_quarter_link":floor > usable(self.link)/4,
            "within_byte_screens_at_quarter_link":link <= usable(self.link)/4 && shared <= usable(self.shared),
            "repair_phase_bps":replace, "return_phase_bps":returning,
            "shared_margin_bps":usable(self.shared).saturating_sub(shared),
            "shared_shortfall_bps":shared.saturating_sub(usable(self.shared)),
            "within_byte_screens":link <= usable(self.link) && shared <= usable(self.shared)
        });
        Ok((row, links))
    }
}

fn main() -> Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let [file] = args.as_slice() else {
        return Err("usage: extent-domains BENCH_EXTENT_REPORT.json".into());
    };
    let path = Path::new(file);
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > MAX_REPORT {
        return Err("expected a regular report up to 32 MiB".into());
    }
    let mut raw = Vec::new();
    fs::File::open(path)?
        .take(MAX_REPORT + 1)
        .read_to_end(&mut raw)?;
    if raw.len() as u64 != meta.len() {
        return Err("report length changed".into());
    }
    let report: Value = serde_json::from_slice(&raw)?;
    let sample = Sample::load(&report)?;
    let rows = (2..=4)
        .map(|k| sample.project(k).map(|r| r.0))
        .collect::<Result<Vec<_>>>()?;
    let answer = json!({
        "schema":"qoredb-goals/extent-domains/v1","planning_only":true,"qualification_evidence":false,
        "report_sha256":sha256_hex(&raw),"manifest_sha256":report["comparison"]["manifest_sha256"],
        "budget":report["budget"]["values"],"logical_bytes":sample.logical,"utilization_percent":80,
        "fixed_foreground_bps":sample.foreground,"fixed_audit_replay_bytes":sample.replay,
        "fixed_cold_open_bytes":sample.cold,"fixed_catalog_bytes":sample.catalog,
        "rows":rows
    });
    println!("{answer}");
    Ok(())
}
