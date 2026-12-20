//! Q8 autoregressive policy with leaky ReLU and bounded reward updates.

use super::ARITY;
use crate::canonical::sha256_hex;

const ROLES: usize = 8;
const HIDDEN: usize = 8;
const OUT: usize = 5;
const TOKEN_BASE: [usize; ROLES] = [0, 3, 6, 8, 10, 15, 20, 25];
const TOKEN_FEATURES: usize = 30;
const POS_BASE: usize = TOKEN_FEATURES;
const FEATURES: usize = TOKEN_FEATURES + ROLES;
const SCALE: i64 = 256;
const WEIGHT_MAX: i64 = 8 * SCALE;
const PREACT_MAX: i64 = 8 * SCALE;
const LOGIT_MAX: i64 = 16 * SCALE;
const UPDATE_DIV: i64 = 2 * SCALE * SCALE;
const EXPLORE_FLOOR: i64 = 24;
const EXP_STEP: i64 = 8 * SCALE / 32;

// round(256 * exp(-i * 0.25)) for i in 0..=32
const EXP_TABLE: [i64; 33] = [
    256, 199, 155, 121, 94, 73, 57, 44, 35, 27, 21, 16, 13, 10, 8, 6, 5, 4, 3, 2, 2, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1,
];

const PARAM_COUNT: u64 = (HIDDEN * FEATURES + HIDDEN + HIDDEN * OUT + OUT) as u64;
const FORWARD_STEP_WORK: u64 = (HIDDEN * FEATURES + HIDDEN * OUT + 4 * (HIDDEN + OUT)) as u64;
const GRADIENT_STEP_WORK: u64 = (HIDDEN * FEATURES + HIDDEN * OUT + 8 * (HIDDEN + OUT)) as u64;
const PARAM_UPDATE_WORK: u64 = PARAM_COUNT * 3;
const SAMPLE_STEP_WORK: u64 = (7 * OUT + 24) as u64;

fn draw_work() -> u64 {
    ROLES as u64 * (FORWARD_STEP_WORK + SAMPLE_STEP_WORK)
}

fn observe_work() -> u64 {
    ROLES as u64 * (FORWARD_STEP_WORK + GRADIENT_STEP_WORK) + PARAM_UPDATE_WORK
}

fn mix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn signed_init(state: &mut u64, amplitude: i64) -> i64 {
    let span = (2 * amplitude + 1) as u64;
    (mix64(state) % span) as i64 - amplitude
}

fn base_probs(logits: &[i64; OUT], arity: usize) -> [i64; OUT] {
    let mut out = [0i64; OUT];
    if arity == 0 {
        return out;
    }
    let max = *logits[..arity].iter().max().expect("nonempty grammar");
    let mut exps = [0i64; OUT];
    let mut sum = 0i64;
    for o in 0..arity {
        let diff = (max - logits[o]).clamp(0, 8 * SCALE);
        let idx = (diff / EXP_STEP).min(32) as usize;
        let e = EXP_TABLE[idx].max(1);
        exps[o] = e;
        sum += e;
    }
    for o in 0..arity {
        out[o] = (exps[o] * SCALE / sum).max(1);
    }
    out
}

fn sample_probs(base: &[i64; OUT], arity: usize) -> [i64; OUT] {
    let mut out = [0i64; OUT];
    let mut sum = 0i64;
    for o in 0..arity {
        let v = base[o].max(EXPLORE_FLOOR);
        out[o] = v;
        sum += v;
    }
    for v in &mut out[..arity] {
        *v = (*v * SCALE / sum).max(1);
    }
    out
}

fn apply_update(old: i64, grad: i64, reward: i64) -> i64 {
    let delta = grad.saturating_mul(reward) / UPDATE_DIV;
    old.saturating_add(delta).clamp(-WEIGHT_MAX, WEIGHT_MAX)
}

fn slope_num(pre: i64) -> i64 {
    if pre >= 0 { 4 } else { 1 }
}

#[derive(Clone, Copy)]
struct Step {
    pre: [i64; HIDDEN],
    h: [i64; HIDDEN],
    probs: [i64; OUT],
    arity: usize,
}

impl Step {
    fn empty() -> Self {
        Self {
            pre: [0; HIDDEN],
            h: [0; HIDDEN],
            probs: [0; OUT],
            arity: 0,
        }
    }
}

#[derive(Clone)]
pub(super) struct Generator {
    w1: [[i64; FEATURES]; HIDDEN],
    b1: [i64; HIDDEN],
    w2: [[i64; HIDDEN]; OUT],
    b2: [i64; OUT],
    rng: u64,
    work: u64,
    updates: usize,
}

impl Generator {
    pub(super) fn new(seed: u64) -> Self {
        let mut state = seed;
        let mut w1 = [[0i64; FEATURES]; HIDDEN];
        for weight in w1.iter_mut().flatten() {
            *weight = signed_init(&mut state, 48);
        }
        let mut b1 = [0i64; HIDDEN];
        for value in &mut b1 {
            *value = (mix64(&mut state) % 129) as i64;
        }
        let mut w2 = [[0i64; HIDDEN]; OUT];
        for weight in w2.iter_mut().flatten() {
            *weight = signed_init(&mut state, 48);
        }
        let mut b2 = [0i64; OUT];
        for value in &mut b2 {
            *value = signed_init(&mut state, 16);
        }
        Self {
            w1,
            b1,
            w2,
            b2,
            rng: state,
            work: 0,
            updates: 0,
        }
    }

    fn forward_step(&self, prefix: &[u8; ROLES], step: usize) -> Step {
        let arity = ARITY[step] as usize;
        let mut x = [0i64; FEATURES];
        for j in 0..step {
            let token = (prefix[j] as usize).min(ARITY[j] as usize - 1);
            x[TOKEN_BASE[j] + token] = SCALE;
        }
        x[POS_BASE + step] = SCALE;

        let mut pre = [0i64; HIDDEN];
        let mut h = [0i64; HIDDEN];
        for k in 0..HIDDEN {
            let mut sum = self.b1[k];
            for j in 0..FEATURES {
                if x[j] != 0 {
                    sum += self.w1[k][j];
                }
            }
            let p = sum.clamp(-PREACT_MAX, PREACT_MAX);
            pre[k] = p;
            h[k] = if p >= 0 { p } else { p / 4 };
        }

        let mut logits = [0i64; OUT];
        for o in 0..arity {
            let mut sum = self.b2[o];
            for k in 0..HIDDEN {
                sum += self.w2[o][k] * h[k] / SCALE;
            }
            logits[o] = sum.clamp(-LOGIT_MAX, LOGIT_MAX);
        }
        let probs = base_probs(&logits, arity);
        Step {
            pre,
            h,
            probs,
            arity,
        }
    }

    pub(super) fn draw(&mut self) -> [u8; ROLES] {
        let mut program = [0u8; ROLES];
        for step in 0..ROLES {
            let fwd = self.forward_step(&program, step);
            let probs = sample_probs(&fwd.probs, fwd.arity);
            let total: i64 = probs[..fwd.arity].iter().sum();
            let r = (mix64(&mut self.rng) % total as u64) as i64;
            let mut acc = 0i64;
            let mut token = 0usize;
            for (o, p) in probs[..fwd.arity].iter().enumerate() {
                acc += p;
                if r < acc {
                    token = o;
                    break;
                }
            }
            program[step] = token as u8;
        }
        self.work = self.work.saturating_add(draw_work());
        program
    }

    pub(super) fn observe(&mut self, program: [u8; ROLES], reward: i32) {
        let reward = reward.clamp(-100, 100) as i64;
        let mut steps = [Step::empty(); ROLES];
        for (step, value) in steps.iter_mut().enumerate() {
            *value = self.forward_step(&program, step);
        }

        let mut gw2 = [[0i64; HIDDEN]; OUT];
        let mut gb2 = [0i64; OUT];
        let mut gw1 = [[0i64; FEATURES]; HIDDEN];
        let mut gb1 = [0i64; HIDDEN];

        for step in 0..ROLES {
            let state = steps[step];
            let arity = state.arity;
            let selected = (program[step] as usize).min(arity - 1);
            let mut g_out = [0i64; OUT];
            for o in 0..arity {
                let target = if o == selected { SCALE } else { 0 };
                g_out[o] = target - state.probs[o];
            }
            for o in 0..arity {
                gb2[o] += g_out[o] * SCALE;
                for k in 0..HIDDEN {
                    gw2[o][k] += g_out[o] * state.h[k];
                }
            }

            let mut g_h = [0i64; HIDDEN];
            for k in 0..HIDDEN {
                let mut acc = 0i64;
                for o in 0..arity {
                    acc += g_out[o] * self.w2[o][k] * slope_num(state.pre[k]);
                }
                g_h[k] = acc / (4 * SCALE);
                gb1[k] += g_h[k] * SCALE;
            }

            let mut x = [0i64; FEATURES];
            for j in 0..step {
                let token = (program[j] as usize).min(ARITY[j] as usize - 1);
                x[TOKEN_BASE[j] + token] = SCALE;
            }
            x[POS_BASE + step] = SCALE;
            for k in 0..HIDDEN {
                for j in 0..FEATURES {
                    if x[j] != 0 {
                        gw1[k][j] += g_h[k] * x[j];
                    }
                }
            }
        }

        for k in 0..HIDDEN {
            for j in 0..FEATURES {
                self.w1[k][j] = apply_update(self.w1[k][j], gw1[k][j], reward);
            }
            self.b1[k] = apply_update(self.b1[k], gb1[k], reward);
        }
        for o in 0..OUT {
            for k in 0..HIDDEN {
                self.w2[o][k] = apply_update(self.w2[o][k], gw2[o][k], reward);
            }
            self.b2[o] = apply_update(self.b2[o], gb2[o], reward);
        }
        self.updates = self.updates.saturating_add(1);
        self.work = self.work.saturating_add(observe_work());
    }

    pub(super) fn work(&self) -> u64 {
        self.work
    }

    pub(super) fn updates(&self) -> usize {
        self.updates
    }

    pub(super) fn fingerprint(&self) -> String {
        let mut bytes = Vec::with_capacity(12 + PARAM_COUNT as usize * 8);
        bytes.extend_from_slice(b"neural-v1\0\0\0");
        for weight in self.w1.iter().flatten() {
            bytes.extend_from_slice(&weight.to_le_bytes());
        }
        for value in &self.b1 {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        for weight in self.w2.iter().flatten() {
            bytes.extend_from_slice(&weight.to_le_bytes());
        }
        for value in &self.b2 {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        sha256_hex(&bytes)
    }
}

#[cfg(test)]
mod tests;
