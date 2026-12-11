use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OutcomeAccounting {
    pub attempted: u64,
    pub accepted: u64,
    pub refused: u64,
    pub repeated: u64,
    pub unacknowledged: u64,
    pub independently_accepted: u64,
    pub cost_micro_usd: u64,
}

impl OutcomeAccounting {
    pub fn validate(&self) -> Vec<String> {
        let mut issues = Vec::new();
        if self.independently_accepted > self.accepted {
            issues.push(format!(
                "independently_accepted {} exceeds accepted {}",
                self.independently_accepted, self.accepted
            ));
        }
        let accounted = [
            self.accepted,
            self.refused,
            self.repeated,
            self.unacknowledged,
        ]
        .into_iter()
        .map(u128::from)
        .sum::<u128>();
        if accounted > u128::from(self.attempted) {
            issues.push(
                "accepted + refused + repeated + unacknowledged exceeds attempted".to_string(),
            );
        } else if accounted < u128::from(self.attempted) {
            issues.push("attempted outcomes are not fully accounted for".into());
        }
        issues
    }

    pub fn cost_per_outcome(&self) -> Option<f64> {
        (self.independently_accepted > 0)
            .then(|| self.cost_micro_usd as f64 / self.independently_accepted as f64)
    }
}
