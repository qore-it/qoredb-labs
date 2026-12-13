//! Bound raw packet access under any supplied pattern of unavailable nodes.
use crate::{GoalError, TaskKey, canonical::sha256_hex};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub task: TaskKey,
    pub nodes: u8,
    pub packets: u8,
    /// Zero-sum parity checks, node-major columns over GF(256), modulus 0x11d.
    pub checks: Vec<Vec<u8>>,
    /// Bit i is one iff node i is unavailable.
    pub outages: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub lower: u8,
    /// Column index and multiplier for each raw packet read.
    pub terms: Vec<(u8, u8)>,
}

impl Recipe {
    pub fn exact(&self) -> bool {
        self.terms.len() == usize::from(self.lower)
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Loss {
    pub missing: u8,
    pub reads: Vec<Option<Recipe>>,
    /// A nonzero codeword supported inside the outage, indistinguishable from zero.
    pub ambiguity: Option<Vec<u8>>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub task: TaskKey,
    pub qualification_evidence: bool,
    pub plan_sha256: String,
    pub required: u8,
    pub bases: usize,
    pub losses: Vec<Loss>,
}

const fn product(mut x: u8, mut y: u8) -> u8 {
    let mut p = 0;
    while y != 0 {
        if y & 1 != 0 {
            p ^= x;
        }
        x = (x << 1) ^ if x & 128 == 0 { 0 } else { 29 };
        y >>= 1;
    }
    p
}

fn products() -> &'static [[u8; 256]] {
    static TABLE: std::sync::OnceLock<Vec<[u8; 256]>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        (0..=255)
            .map(|x| std::array::from_fn(|i| product(x, i as u8)))
            .collect()
    })
}

struct Reduced {
    rows: Vec<Vec<u8>>,
    unknown: Vec<usize>,
    pivot: Vec<usize>,
}

impl Reduced {
    // Eliminate unknown columns only. Every row remains a valid parity equation.
    fn new(p: &Plan, known: u8, lane: Option<usize>) -> Self {
        let n = p.checks[0].len();
        let m = usize::from(p.packets);
        let unknown: Vec<_> = (0..n)
            .filter(|&i| known & (1 << (i / m)) == 0 || lane.is_some_and(|j| i % m != j))
            .collect();
        let mut rows = p.checks.clone();
        let mut pivot = vec![];
        let tab = products();
        for &col in &unknown {
            let at = pivot.len();
            let Some(index) = (at..rows.len()).find(|&i| rows[i][col] != 0) else {
                continue;
            };
            rows.swap(at, index);
            let mut row = std::mem::take(&mut rows[at]);
            let scale = tab[usize::from(row[col])]
                .iter()
                .position(|&x| x == 1)
                .unwrap();
            for x in &mut row {
                *x = tab[scale][usize::from(*x)];
            }
            for (i, r) in rows.iter_mut().enumerate() {
                if i != at && r[col] != 0 {
                    let mul = &tab[usize::from(r[col])];
                    for (x, &y) in r.iter_mut().zip(&row) {
                        *x ^= mul[usize::from(y)];
                    }
                }
            }
            rows[at] = row;
            pivot.push(col);
        }
        Self {
            rows,
            unknown,
            pivot,
        }
    }

    fn null_word(&self) -> Option<Vec<u8>> {
        let free = *self.unknown.iter().find(|c| !self.pivot.contains(c))?;
        let mut word = vec![0; self.rows[0].len()];
        word[free] = 1;
        for (&col, row) in self.pivot.iter().zip(&self.rows) {
            word[col] = row[free];
        }
        Some(word)
    }

    fn offer(&self, reads: &mut [Option<Recipe>], k: u8) {
        for (&col, row) in self.pivot.iter().zip(&self.rows) {
            if col >= reads.len() || self.unknown.iter().any(|&i| i != col && row[i] != 0) {
                continue;
            }
            let terms: Vec<_> = row
                .iter()
                .enumerate()
                .filter(|&(i, &x)| i != col && x != 0)
                .map(|(i, &x)| (i as u8, x))
                .collect();
            if reads[col]
                .as_ref()
                .is_none_or(|r| r.terms.len() > terms.len())
            {
                reads[col] = Some(Recipe { lower: k, terms });
            }
        }
    }
}

impl Plan {
    fn validate(&self) -> Result<u8, GoalError> {
        self.task.validate()?;
        let n = usize::from(self.nodes);
        let m = usize::from(self.packets);
        let validations = self.checks.len();
        let mut seen = [false; 256];
        if self.schema != "qoredb-goals/read-space/v1"
            || !(2..=8).contains(&n)
            || !(1..=16).contains(&m)
            || validations == 0
            || !validations.is_multiple_of(m)
            || validations >= n * m
            || self.checks.iter().any(|r| r.len() != n * m)
            || !(1..=64).contains(&self.outages.len())
            || self.outages.iter().any(|&b| {
                usize::from(b) >= 1 << n || std::mem::replace(&mut seen[usize::from(b)], true)
            })
        {
            return Err(GoalError::Invalid(
                "invalid read-space shape, schema or outage list".into(),
            ));
        }
        Ok((n - validations / m) as u8)
    }

    fn bases(&self, k: u8) -> Result<Vec<(u8, Reduced)>, GoalError> {
        let mut bases = vec![];
        for mask in 0..(1u16 << self.nodes) {
            if mask.count_ones() != u32::from(k) {
                continue;
            }
            let b = Reduced::new(self, mask as u8, None);
            if b.pivot.len() != self.checks.len() {
                return Err(GoalError::Invalid(format!(
                    "node set {mask:#x} does not form a basis"
                )));
            }
            bases.push((mask as u8, b));
        }
        Ok(bases)
    }

    fn loss(&self, missing: u8, k: u8, bases: &[(u8, Reduced)]) -> Loss {
        let m = usize::from(self.packets);
        let mut reads: Vec<_> = (0..usize::from(k) * m)
            .map(|i| {
                (missing & (1 << (i / m)) == 0).then(|| Recipe {
                    lower: 1,
                    terms: vec![(i as u8, 1)],
                })
            })
            .collect();
        let available = self.nodes as u32 - missing.count_ones();
        if available < u32::from(k) {
            let ambiguity = Reduced::new(self, !missing, None).null_word();
            return Loss {
                missing,
                reads,
                ambiguity,
            };
        }
        for (mask, b) in bases {
            if mask & missing == 0 {
                b.offer(&mut reads, k);
            }
        }
        if available > u32::from(k) {
            // All k-helper expansions are unique. Any other solution needs k+1 helpers.
            for r in reads.iter_mut().flatten() {
                if r.lower == k && r.terms.len() > usize::from(k) {
                    r.lower = k + 1;
                }
            }
            for lane in 0..m {
                if reads
                    .iter()
                    .skip(lane)
                    .step_by(m)
                    .flatten()
                    .any(|r| !r.exact())
                {
                    Reduced::new(self, !missing, Some(lane)).offer(&mut reads, k + 1);
                }
            }
        } else {
            for r in reads.iter_mut().flatten() {
                r.lower = r.terms.len() as u8;
            }
        }
        Loss {
            missing,
            reads,
            ambiguity: None,
        }
    }
}

pub fn search(bytes: &[u8]) -> Result<Report, GoalError> {
    let plan: Plan = serde_json::from_slice(bytes)?;
    let required = plan.validate()?;
    let bases = plan.bases(required)?;
    let losses = plan
        .outages
        .iter()
        .map(|&m| plan.loss(m, required, &bases))
        .collect();
    Ok(Report {
        schema: "qoredb-goals/read-space-report/v1".into(),
        task: plan.task,
        qualification_evidence: false,
        plan_sha256: sha256_hex(bytes),
        required,
        bases: bases.len(),
        losses,
    })
}
