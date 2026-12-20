//! Proposers see grammar and development feedback only. No holdout evaluator is passed here.
use super::{arena::Feedback, grammar::canonical, neural::Generator, *};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) const FEEDBACK: usize = 32;
pub(super) const FROZEN: usize = 16;
pub(super) const WORK_CAP: u64 = 2_000_000;
pub(super) const SEEDS: [u64; 3] = [29, 71, 113];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Method {
    Enumeration,
    Constructive,
    Evolution,
    Neural,
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 32) as usize % n
    }
    fn sample(&mut self) -> Code {
        ARITY.map(|v| self.below(v as usize) as u8)
    }
}

pub(super) fn unrank(mut rank: usize) -> Code {
    ARITY.map(|n| {
        let v = rank % usize::from(n);
        rank /= usize::from(n);
        v as u8
    })
}

fn constructive(rng: &mut Rng, round: usize) -> Code {
    // Rotate producer pairs. Recover from a local journal or a checked mirror by construction.
    let mut c = rng.sample();
    c[0] = [0, 1, 0, 2][rng.below(4)];
    c[3] = 1;
    c[4] = (round % 4) as u8;
    c[5] = ((round / 4 + round) % 4) as u8;
    for r in &mut c[6..] {
        *r = 3 + rng.below(2) as u8;
    }
    c
}

fn breed(rng: &mut Rng, elite: &[(Code, Feedback)]) -> Code {
    let (mut code, f) = elite[rng.below(elite.len())];
    let mate = elite[rng.below(elite.len())].0;
    let at = 1 + rng.below(7);
    code[at..].copy_from_slice(&mate[at..]);
    let j = rng.below(8);
    code[j] = ((usize::from(code[j]) + 1 + rng.below(usize::from(ARITY[j] - 1)))
        % usize::from(ARITY[j])) as u8;
    for i in 0..2 {
        if f.broken[i] {
            code[i + 6] = 3 + rng.below(2) as u8;
        }
        if f.ambiguous && code[i + 4] == 4 {
            code[i + 4] = 3;
        }
    }
    code
}

#[derive(Serialize)]
pub(super) struct Run {
    pub method: Method,
    pub seed: u64,
    pub drafts: usize,
    pub work: u64,
    pub learning: Option<Value>,
    pub training: Vec<(Code, i32)>,
    pub frozen: Vec<Code>,
}

pub(super) fn generate(
    method: Method,
    seed: u64,
    mut feedback: impl FnMut(Code) -> Result<Feedback>,
) -> Result<Run> {
    let mut rng = Rng(seed);
    let mut net = (method == Method::Neural).then(|| Generator::new(seed));
    let initial = net.as_ref().map(Generator::fingerprint);
    let mut elite: Vec<(Code, Feedback)> = vec![];
    let mut seen = BTreeSet::from(CONTROLS);
    let mut training = vec![];
    let mut frozen = vec![];
    let mut work = 0;
    let mut drafts = 0;
    while frozen.len() < FROZEN {
        ensure(drafts < 384, "proposal attempt cap exceeded")?;
        let raw = match method {
            Method::Enumeration => unrank((seed as usize * 337 + 7919 * drafts) % 22500),
            Method::Constructive => constructive(&mut rng, drafts),
            Method::Evolution if elite.len() >= 8 && !drafts.is_multiple_of(5) => {
                breed(&mut rng, &elite)
            }
            Method::Evolution => rng.sample(),
            Method::Neural => net.as_mut().expect("neural search").draw(),
        };
        drafts += 1;
        // Explicit search-work proxy. Also charge dead branches, normalization and repeats.
        work += 128
            + match method {
                Method::Enumeration => 32,
                Method::Constructive => 128,
                Method::Evolution => 256,
                Method::Neural => 0,
            };
        let code = canonical(raw)?;
        if !seen.insert(code) {
            continue;
        }
        if training.len() == FEEDBACK {
            frozen.push(code);
            continue;
        }
        let f = feedback(code)?;
        training.push((code, f.reward));
        match method {
            Method::Neural => net.as_mut().expect("neural search").observe(raw, f.reward),
            Method::Evolution => {
                elite.push((code, f));
                elite.sort_by_key(|(code, f)| (std::cmp::Reverse(f.reward), *code));
                elite.truncate(8);
                work += 256;
            }
            _ => {}
        }
    }
    let learning = net.map(|model| {
        work += model.work();
        json!({"before":initial,"after":model.fingerprint(),"updates":model.updates(),
            "model_work":model.work(),"parameters":357,"runtime_authority":false})
    });
    ensure(work <= WORK_CAP, "proposal computation allowance exceeded")?;
    Ok(Run {
        method,
        seed,
        drafts,
        work,
        learning,
        training,
        frozen,
    })
}
