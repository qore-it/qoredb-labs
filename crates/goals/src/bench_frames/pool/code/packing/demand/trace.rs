use super::*;
use crate::bench_server::protocol::Operation;
use serde::Deserialize;
use std::io::Read;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Round {
    pub edits: [usize; 2],
    pub before: [u8; WIDTH],
    pub after: [u8; WIDTH],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Trace {
    schema: String,
    pub(super) payload_bytes: usize,
    pub(super) rounds: Vec<Round>,
}

impl Trace {
    pub(super) fn load(cli: &Cli) -> Result<(Self, String, Option<String>)> {
        let max = if cli.command == "bench-proof" {
            255
        } else {
            32
        };
        if let Some(path) = cli.flags.get("trace") {
            ensure(
                ["profile", "rounds", "payload-bytes"]
                    .iter()
                    .all(|key| !cli.flags.contains_key(*key)),
                "--trace cannot be combined with profile, rounds or payload-bytes",
            )?;
            let path = Path::new(path);
            let meta = path.symlink_metadata()?;
            ensure(
                meta.is_file() && meta.len() <= 32768,
                "expected a regular demand trace of at most 32 KiB",
            )?;
            let mut bytes = Vec::new();
            fs::File::open(path)?.take(32769).read_to_end(&mut bytes)?;
            ensure(
                bytes.len() as u64 == meta.len(),
                "demand trace changed size",
            )?;
            let trace: Trace = serde_json::from_slice(&bytes)?;
            trace.validate(max)?;
            return Ok((
                trace,
                "supplied".into(),
                Some(qoredb_goals::canonical::sha256_hex(&bytes)),
            ));
        }
        let n = number(cli, "rounds", 12)?;
        let size = number(cli, "payload-bytes", 4096)?;
        let profile = cli.flags.get("profile").map_or("middle", String::as_str);
        Ok((Self::generate(profile, n, size, max)?, profile.into(), None))
    }

    pub(super) fn generate(profile: &str, n: usize, size: usize, max: usize) -> Result<Self> {
        ensure(
            (2..=max).contains(&n) && (1024..=8192).contains(&size),
            &format!("expected 2..={max} rounds and 1024..=8192 payload bytes"),
        )?;
        let mut rounds = Vec::new();
        for r in 0..n {
            let middle = [0, 0, 12, 12, 0, 0];
            let latest = [0, 0, 0, 0, 12, 12];
            let skew = [0, 0, 24, 0, 0, 0];
            let even = [4; WIDTH];
            let (before, after) = match profile {
                "middle" | "weak-first" | "churn" => (middle, middle),
                "skew" => (skew, skew),
                "alternate" if r.is_multiple_of(2) => (middle, middle),
                "alternate" => (latest, latest),
                "drift" => (middle, latest),
                "uniform" => (even, even),
                "blind" => ([0; WIDTH], middle),
                _ => return Err(GoalError::Invalid("unknown demand profile".into())),
            };
            let edits = match profile {
                "weak-first" => [size / 3, 16],
                "churn" => [size; 2],
                _ => [16, size / 32],
            };
            rounds.push(Round {
                edits,
                before,
                after,
            });
        }
        let result = Self {
            schema: "qoredb-goals/demand-trace/v1".into(),
            payload_bytes: size,
            rounds,
        };
        result.validate(max)?;
        Ok(result)
    }

    fn validate(&self, max: usize) -> Result<()> {
        ensure(
            self.schema == "qoredb-goals/demand-trace/v1"
                && (1024..=8192).contains(&self.payload_bytes)
                && (2..=max).contains(&self.rounds.len()),
            "invalid trace schema or size",
        )?;
        for r in &self.rounds {
            ensure(
                r.edits.iter().all(|n| *n <= self.payload_bytes)
                    && r.before.iter().chain(&r.after).all(|&x| x <= 32)
                    && r.before.iter().copied().map(usize::from).sum::<usize>() <= 96
                    && (1..=96).contains(&r.after.iter().copied().map(usize::from).sum::<usize>()),
                "invalid edits or demand counts",
            )?;
        }
        Ok(())
    }

    pub(super) fn history(&self, plan: Workload) -> Result<History> {
        let mut history = History::new(plan, 2, "churn")?;
        let mut last = [String::new(), String::new()];
        for (i, request) in history.writes.iter_mut().enumerate() {
            let round = i / WIDTH;
            let slot = i % WIDTH;
            let key = slot % 2;
            let edits = if slot < 2 {
                self.payload_bytes
            } else {
                self.rounds[round.min(self.rounds.len() - 1)].edits[slot / 2 - 1]
            };
            let text = &mut last[key];
            let keep = self.payload_bytes - edits;
            text.truncate(keep);
            text.push_str(&plan.payload(4, i)[keep..]);
            request.mutations[0].operation = Operation::Put {
                payload: text.clone(),
            };
        }
        Ok(history)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles_change_demand_without_changing_payloads() {
        let plan = Workload {
            operations: 6,
            clients: 4,
            payload_bytes: 4096,
            seed: SEED,
        };
        let train = Trace::generate("middle", 3, 4096, 32).unwrap();
        let shift = Trace::generate("drift", 3, 4096, 32).unwrap();
        assert_eq!(train.rounds[0].before, shift.rounds[0].before);
        assert_ne!(train.rounds[0].after, shift.rounds[0].after);
        assert_eq!(
            json!(train.history(plan).unwrap().writes),
            json!(shift.history(plan).unwrap().writes)
        );
    }

    #[test]
    fn untrusted_counts_and_out_of_range_lengths_are_rejected() {
        for n in [0, 1, 33, usize::MAX] {
            assert!(Trace::generate("middle", n, 4096, 32).is_err());
        }
        assert!(Trace::generate("middle", 255, 4096, 255).is_ok());
        assert!(Trace::generate("middle", 256, 4096, 255).is_err());
        let mut trace = Trace::generate("skew", 4, 1024, 32).unwrap();
        let r = trace.rounds[0].clone();
        for (edits, before, after) in [
            ([1025, 0], r.before, r.after),
            (r.edits, [0; 6], [0; 6]),
            (r.edits, [32; 6], r.after),
            (r.edits, r.before, [0, 0, 0, 33, 2, 3]),
        ] {
            trace.rounds[0] = Round {
                edits,
                before,
                after,
            };
            assert!(trace.validate(32).is_err());
        }
    }
}
