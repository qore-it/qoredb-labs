use super::*;
use crate::bench_server::protocol::Operation;
use serde::Deserialize;
use std::io::Read;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sizes {
    schema: String,
    pub payload_bytes: Vec<usize>,
}

impl Sizes {
    pub fn load(cli: &Cli) -> Result<(Self, String, Option<String>)> {
        if let Some(file) = cli.flags.get("sizes") {
            ensure(
                ["profile", "rounds", "payload-bytes", "small-bytes"]
                    .iter()
                    .all(|key| !cli.flags.contains_key(*key)),
                "--sizes cannot be combined with profile, rounds, payload-bytes or small-bytes",
            )?;
            let file = Path::new(file);
            let stat = file.symlink_metadata()?;
            ensure(
                stat.is_file() && stat.len() <= 16384,
                "expected a regular sizes file of at most 16 KiB",
            )?;
            let mut raw = Vec::new();
            fs::File::open(file)?.take(16385).read_to_end(&mut raw)?;
            ensure(
                raw.len() as u64 == stat.len(),
                "placement sizes file changed length",
            )?;
            let sizes: Self = serde_json::from_slice(&raw)?;
            sizes.validate()?;
            return Ok((
                sizes,
                "supplied".into(),
                Some(qoredb_goals::canonical::sha256_hex(&raw)),
            ));
        }
        let profile = cli.flags.get("profile").map_or("churn", String::as_str);
        let rounds = number(cli, "rounds", 16)?;
        let large = number(cli, "payload-bytes", 4096)?;
        let small = number(cli, "small-bytes", large / 4)?;
        if matches!(profile, "churn" | "revisions") {
            ensure(
                !cli.flags.contains_key("small-bytes"),
                "--small-bytes requires a variable-size profile",
            )?;
        }
        Ok((
            Self::generate(profile, rounds, large, small)?,
            profile.into(),
            None,
        ))
    }

    fn generate(profile: &str, n: usize, large: usize, small: usize) -> Result<Self> {
        ensure(
            (2..=255).contains(&n)
                && (1024..=8192).contains(&large)
                && (128..large).contains(&small),
            "expected 2..=255 rounds, 1024..=8192 payload bytes and 128..payload-bytes small bytes",
        )?;
        let payload_bytes = (0..n)
            .map(|i| match profile {
                "churn" | "revisions" => Ok(large),
                "periodic" => Ok(if i % 8 == 0 { large } else { small }),
                "alternating" => Ok(if i % 2 == 0 { large } else { small }),
                "burst" => Ok(if i < n.div_ceil(3) { large } else { small }),
                "ramp" => Ok(small + (large - small) * i / (n - 1)),
                _ => Err(GoalError::Invalid("unknown coded placement profile".into())),
            })
            .collect::<Result<Vec<_>>>()?;
        let sizes = Self {
            schema: "qoredb-goals/placement-sizes/v1".into(),
            payload_bytes,
        };
        sizes.validate()?;
        Ok(sizes)
    }

    pub(super) fn validate(&self) -> Result<()> {
        ensure(
            self.schema == "qoredb-goals/placement-sizes/v1"
                && (2..=255).contains(&self.payload_bytes.len())
                && self.payload_bytes.iter().all(|n| (128..=8192).contains(n)),
            "invalid placement schema or expected 2..=255 payload sizes of 128..=8192 bytes",
        )
    }

    pub fn trace(&self, revisions: bool) -> Result<Trace> {
        let high = self
            .payload_bytes
            .iter()
            .copied()
            .max()
            .unwrap_or(0)
            .max(1024);
        let mut trace = Trace::generate(
            if revisions { "middle" } else { "churn" },
            self.payload_bytes.len(),
            high,
            255,
        )?;
        for r in &mut trace.rounds {
            r.before = [4; WIDTH];
            r.after = [4; WIDTH];
        }
        Ok(trace)
    }

    pub fn history(&self, trace: &Trace, plan: Workload) -> Result<History> {
        let mut h = trace.history(plan)?;
        let end = self.payload_bytes.len() - 1;
        for (i, r) in h.writes.iter_mut().enumerate() {
            let Operation::Put { payload } = &mut r.mutations[0].operation else {
                return Err(GoalError::Invalid("expected only generated puts".into()));
            };
            payload.truncate(self.payload_bytes[(i / WIDTH).min(end)]);
        }
        ensure(
            h.payload_bytes() == self.logical() + WIDTH as u64 * self.payload_bytes[end] as u64,
            "scheduled payload sizes did not match generated history",
        )?;
        Ok(h)
    }

    pub fn logical(&self) -> u64 {
        WIDTH as u64 * self.payload_bytes.iter().map(|&n| n as u64).sum::<u64>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sizes_account_for_the_actual_payload_and_exclude_the_hot_tail() {
        let s = Sizes::generate("periodic", 10, 4096, 256).unwrap();
        assert_eq!(
            s.payload_bytes,
            [4096, 256, 256, 256, 256, 256, 256, 256, 4096, 256]
        );
        let trace = s.trace(false).unwrap();
        let h = s
            .history(
                &trace,
                Workload {
                    clients: 11,
                    operations: 6,
                    payload_bytes: 4096,
                    seed: SEED,
                },
            )
            .unwrap();
        assert_eq!(s.logical(), 61440);
        assert_eq!(h.payload_bytes(), 62976);
        for i in [1, 256, usize::MAX] {
            assert!(Sizes::generate("burst", i, 4096, 256).is_err());
        }
        for i in [0, 127, 4096, usize::MAX] {
            assert!(Sizes::generate("ramp", 2, 4096, i).is_err());
        }
        assert!(Sizes::generate("unknown", 2, 8192, 128).is_err());
        assert_eq!(
            Sizes::generate("ramp", 3, 2048, 1024)
                .unwrap()
                .payload_bytes,
            [1024, 1536, 2048]
        );
    }
}
