use super::*;
use serde::Deserialize;

const LIVE: &[u8] = include_bytes!("../../../../../docs/research/handoff-live-protocol.md");

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Arm {
    Default,
    Fast,
    Covered,
    Refresh,
}

impl Arm {
    pub fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Fast => "fast",
            Self::Covered => "covered",
            Self::Refresh => "refresh",
        }
    }
    pub fn policy(self) -> Maintenance {
        let (rows, interval_ms) = if matches!(self, Self::Fast | Self::Refresh) {
            (16, 1)
        } else {
            (8, 25)
        };
        Maintenance {
            mode: "auto".into(),
            rows,
            interval_ms,
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
#[serde(untagged)]
pub(super) enum Arms {
    Standard([Arm; 3]),
    Paired([Arm; 2]),
}
impl Arms {
    pub fn slice(&self) -> &[Arm] {
        match self {
            Self::Standard(a) => a,
            Self::Paired(a) => a,
        }
    }
}

#[derive(Default, Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub(super) enum Pattern {
    #[default]
    Uniform,
    Wave,
    Pairs,
}

impl Pattern {
    fn uniform(&self) -> bool {
        *self == Self::Uniform
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    pub rate: u64,
    pub seconds: u64,
    pub arms: Arms,
    #[serde(default, skip_serializing_if = "Pattern::uniform")]
    pub pattern: Pattern,
}

impl Plan {
    pub fn parse(cli: &Cli) -> Result<Self> {
        let reverse = match cli
            .flags
            .get("order")
            .map(String::as_str)
            .unwrap_or("forward")
        {
            "forward" => false,
            "reverse" => true,
            _ => {
                return Err(GoalError::Invalid(
                    "expected forward or reverse order".into(),
                ));
            }
        };
        let plan = if cli.command == "bench-handoff" {
            let pattern = match required(cli, "pattern")? {
                "wave" => Pattern::Wave,
                "pairs" => Pattern::Pairs,
                _ => return Err(GoalError::Invalid("expected wave or pairs".into())),
            };
            let mut arms = [Arm::Fast, Arm::Refresh];
            if reverse {
                arms.reverse();
            }
            Self {
                pattern,
                rate: 600,
                seconds: number(cli, "seconds", 32)? as u64,
                arms: Arms::Paired(arms),
            }
        } else {
            let mut arms = [Arm::Default, Arm::Fast, Arm::Covered];
            if reverse {
                arms.reverse();
            }
            Self {
                rate: number(cli, "rate", 0)? as u64,
                seconds: number(cli, "seconds", 24)? as u64,
                pattern: Pattern::Uniform,
                arms: Arms::Standard(arms),
            }
        };
        plan.validate()?;
        Ok(plan)
    }
    pub fn validate(self) -> Result<()> {
        use Arm::*;
        match self.arms {
            Arms::Standard(a) => ensure(
                (a == [Default, Fast, Covered] || a == [Covered, Fast, Default])
                    && self.pattern == Pattern::Uniform
                    && matches!(self.rate, 600 | 1200)
                    && (2..=32).contains(&self.seconds),
                "backfill requires --rate 600 or 1200 and 2..=32 seconds",
            ),
            Arms::Paired(a) => ensure(
                (a == [Fast, Refresh] || a == [Refresh, Fast])
                    && self.pattern != Pattern::Uniform
                    && self.rate == 600
                    && matches!(self.seconds, 4 | 32),
                "handoff requires matched 600/s arms and 4 or 32 seconds",
            ),
        }
    }
    pub fn paired(self) -> bool {
        matches!(self.arms, Arms::Paired(_))
    }
    pub fn schema(self) -> &'static str {
        if self.paired() {
            "qoredb-goals/handoff-comparison/v1"
        } else {
            "qoredb-goals/backfill/v1"
        }
    }
    pub fn inventory(self, bin: &str, runner: &str, server: Option<&str>) -> Result<Value> {
        self.validate()?;
        ensure(
            server.is_some() == self.paired() && server != Some(bin),
            "wrong service binding",
        )?;
        let mut plan = json!({"schema":"qoredb-goals/backfill-plan/v1","plan":self,
            "protocol_sha256":sha256_hex(PROTOCOL),"binary_sha256":bin,
            "runner_sha256":runner,"seed":SEED,"indexed":PREFIX_INDEX,"cache_bytes":CACHE,
            "writers":8,"readers":2,"deadline_seconds":LIMIT.as_secs(),"synthetic":true});
        if let Some(server) = server {
            plan["schema"] = json!("qoredb-goals/handoff-plan/v1");
            plan["server_sha256"] = json!(server);
            plan["handoff_protocol_sha256"] = json!(sha256_hex(LIVE));
        }
        Ok(plan)
    }
    pub fn count(self) -> u64 {
        self.rate * self.seconds
    }
    pub fn horizon(self) -> u64 {
        self.seconds * 1_000_000
    }
    pub fn due(self, i: u64) -> u64 {
        let j = i % 600;
        match self.pattern {
            Pattern::Uniform => i * 1_000_000 / self.rate,
            Pattern::Wave => {
                i / 600 * 1_000_000
                    + if j < 400 {
                        j * 1250
                    } else {
                        500_000 + (j - 400) * 2500
                    }
            }
            Pattern::Pairs => (i / 2) * 1_000_000 / 300,
        }
    }
    pub fn offered(self, at: u64) -> u64 {
        let (mut lo, mut hi) = (0, self.count());
        while lo < hi {
            let i = lo + (hi - lo) / 2;
            if self.due(i) <= at {
                lo = i + 1;
            } else {
                hi = i;
            }
        }
        lo
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn held_out_schedules_preserve_all_slots_and_ties() {
        for pattern in [Pattern::Wave, Pattern::Pairs] {
            let p = Plan {
                rate: 600,
                seconds: 32,
                arms: Arms::Paired([Arm::Fast, Arm::Refresh]),
                pattern,
            };
            p.validate().unwrap();
            for sec in 0..32 {
                let start = sec * 1_000_000;
                assert_eq!(p.offered(start + 999_999), (sec + 1) * 600);
                let first = if pattern == Pattern::Wave { 400 } else { 300 };
                assert_eq!(p.offered(start + 499_999), sec * 600 + first);
                assert_eq!(p.due(sec * 600 + first), start + 500_000);
            }
            for i in 0..p.count() {
                let due = p.due(i);
                assert_eq!(
                    p.offered(due),
                    if pattern == Pattern::Pairs {
                        i / 2 * 2 + 2
                    } else {
                        i + 1
                    }
                );
                if due != 0 {
                    assert!(p.offered(due - 1) <= i);
                }
            }
            assert_eq!(p.offered(u64::MAX), 19_200);
            let wrong = Plan { seconds: 24, ..p };
            assert!(wrong.validate().is_err());
        }
    }
}
