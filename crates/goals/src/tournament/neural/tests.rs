use super::*;
use std::collections::BTreeSet;

fn valid(program: &[u8; ROLES]) -> bool {
    (0..ROLES).all(|i| (program[i] as usize) < ARITY[i] as usize)
}

fn first_token_prob(generator: &Generator, token: usize) -> i64 {
    let prefix = [0u8; ROLES];
    let fwd = generator.forward_step(&prefix, 0);
    sample_probs(&fwd.probs, fwd.arity)[token]
}

#[test]
fn grammar_exploration_and_feature_layout() {
    for i in 1..ROLES {
        assert_eq!(TOKEN_BASE[i], TOKEN_BASE[i - 1] + ARITY[i - 1] as usize);
    }
    assert_eq!(
        TOKEN_BASE[ROLES - 1] + ARITY[ROLES - 1] as usize,
        TOKEN_FEATURES
    );

    let mut generator = Generator::new(0);
    let mut seen = BTreeSet::new();
    for _ in 0..4096 {
        let program = generator.draw();
        assert!(valid(&program));
        seen.insert(program);
    }
    assert!(seen.len() > 32, "program diversity was {}", seen.len());

    let target = [0u8; ROLES];
    for _ in 0..128 {
        generator.observe(target, 100);
    }
    let mut retained = false;
    for _ in 0..512 {
        let program = generator.draw();
        assert!(valid(&program));
        if program != target {
            retained = true;
        }
    }
    assert!(retained, "exploration floor failed after reinforcement");
}

#[test]
fn deterministic_replay_and_fingerprint() {
    let mut a = Generator::new(0);
    let mut b = Generator::new(0);
    assert_eq!(a.fingerprint(), b.fingerprint());
    let fp = a.fingerprint();
    assert_eq!(fp.len(), 64);
    assert!(
        fp.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    );
    assert_eq!(a.work(), 0);
    assert_eq!(a.updates(), 0);

    for i in 0..64 {
        let pa = a.draw();
        let pb = b.draw();
        assert_eq!(pa, pb);
        let reward = (i * 37 % 201) - 100;
        a.observe(pa, reward);
        b.observe(pb, reward);
    }
    assert_eq!(a.work(), b.work());
    assert_eq!(a.updates(), 64);
    assert_eq!(a.fingerprint(), b.fingerprint());
    assert_ne!(a.fingerprint(), Generator::new(0).fingerprint());
    assert_ne!(
        Generator::new(0).fingerprint(),
        Generator::new(1).fingerprint()
    );
}

#[test]
fn reward_trains_every_layer_and_moves_behavior() {
    let program = [0u8, 1, 0, 1, 0, 1, 0, 1];
    assert!(valid(&program));
    let mut trained = Generator::new(7);
    let before = trained.clone();
    trained.observe(program, 100);
    assert_ne!(trained.w1, before.w1);
    assert_ne!(trained.b1, before.b1);
    assert_ne!(trained.w2, before.w2);
    assert_ne!(trained.b2, before.b2);
    assert_ne!(trained.fingerprint(), before.fingerprint());
    assert_eq!(trained.updates(), 1);

    let target = [0u8; ROLES];
    let mut positive = Generator::new(13);
    let mut negative = Generator::new(13);
    let baseline = Generator::new(13);
    for _ in 0..64 {
        positive.observe(target, 100);
        negative.observe(target, -100);
    }
    let base_p = first_token_prob(&baseline, 0);
    let pos_p = first_token_prob(&positive, 0);
    let neg_p = first_token_prob(&negative, 0);
    assert!(pos_p > base_p, "positive reward should increase preference");
    assert!(neg_p < base_p, "negative reward should decrease preference");
    assert!(pos_p > neg_p);
    assert_ne!(positive.fingerprint(), negative.fingerprint());

    let mut zero = Generator::new(7);
    let zero_before = zero.clone();
    zero.observe(program, 0);
    assert_eq!(zero.fingerprint(), zero_before.fingerprint());
    assert_eq!(zero.updates(), 1);
}

#[test]
fn bounded_reward_extremes_and_work_limits() {
    assert!(draw_work() < 100_000);
    assert!(observe_work() < 100_000);

    let mut generator = Generator::new(0);
    let mut largest = 0u64;
    for _ in 0..4096 {
        let before = generator.work();
        let program = generator.draw();
        assert!(valid(&program));
        let spent = generator.work() - before;
        assert_eq!(spent, draw_work());
        assert!(spent < 100_000);
        largest = largest.max(spent);
    }
    for i in 0..128 {
        let program = generator.draw();
        let before = generator.work();
        let reward = match i % 3 {
            0 => i32::MIN,
            1 => i32::MAX,
            _ => (i * 53 % 201) - 100,
        };
        generator.observe(program, reward);
        let spent = generator.work() - before;
        assert_eq!(spent, observe_work());
        assert!(spent < 100_000);
        largest = largest.max(spent);
    }
    assert!(largest < 100_000);
    assert_eq!(generator.updates(), 128);
    assert!(generator.work() > 0);

    for w in generator.w1.iter().flatten() {
        assert!(*w >= -WEIGHT_MAX && *w <= WEIGHT_MAX);
    }
    for w in generator.b1.iter().chain(generator.b2.iter()) {
        assert!(*w >= -WEIGHT_MAX && *w <= WEIGHT_MAX);
    }
    for w in generator.w2.iter().flatten() {
        assert!(*w >= -WEIGHT_MAX && *w <= WEIGHT_MAX);
    }

    let sample = [2u8, 2, 1, 1, 4, 4, 4, 4];
    assert!(valid(&sample));
    let mut high = Generator::new(55);
    let mut hundred = Generator::new(55);
    high.observe(sample, i32::MAX);
    hundred.observe(sample, 100);
    assert_eq!(high.fingerprint(), hundred.fingerprint());
    let mut low = Generator::new(55);
    let mut neg_hundred = Generator::new(55);
    low.observe(sample, i32::MIN);
    neg_hundred.observe(sample, -100);
    assert_eq!(low.fingerprint(), neg_hundred.fingerprint());
}
