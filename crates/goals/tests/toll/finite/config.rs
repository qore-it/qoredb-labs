//! Small exhaustive parameter grid for the paid-refill game.

use super::game::Config;

struct Base {
    m: usize,
    d: usize,
    p: Vec<u64>,
    num: u64,
    den: u64,
    tmax: usize,
}

fn base(m: usize, d: usize, p: Vec<u64>, num: u64, den: u64, tmax: usize) -> Base {
    Base {
        m,
        d,
        p,
        num,
        den,
        tmax,
    }
}

fn add(out: &mut Vec<Config>, b: &Base, zs: &[u64], hs: &[usize], cs: &[u64]) {
    for &z in zs {
        for &h in hs {
            for &c in cs {
                out.push(Config {
                    m: b.m,
                    d: b.d,
                    p: b.p.clone(),
                    num: b.num,
                    den: b.den,
                    z,
                    h,
                    c,
                    tmax: b.tmax,
                });
            }
        }
    }
}

pub(super) fn configs() -> Vec<Config> {
    let mut out = Vec::new();

    for p in 1..=7u64 {
        let zs: Vec<u64> = (0..=p.min(2)).collect();
        for c in [1, 4] {
            for (num, den) in [(1, 1), (1, 2)] {
                add(
                    &mut out,
                    &base(1, 1, vec![p], num, den, 4),
                    &zs,
                    &[0, 1, 2],
                    &[c],
                );
            }
        }
    }
    for p in [
        vec![1, 1],
        vec![1, 2],
        vec![1, 3],
        vec![2, 2],
        vec![2, 3],
        vec![3, 3],
    ] {
        let zs: Vec<u64> = (0..=2).collect();
        for c in [1, 4] {
            for (num, den) in [(1, 1), (1, 2)] {
                add(
                    &mut out,
                    &base(2, 1, p.clone(), num, den, 4),
                    &zs,
                    &[0, 1, 2],
                    &[c],
                );
            }
        }
    }
    for p in [vec![1, 1, 2], vec![1, 2, 2], vec![1, 1, 3]] {
        let zs: Vec<u64> = (0..=2).collect();
        for (num, den) in [(1, 1), (1, 2)] {
            add(
                &mut out,
                &base(3, 1, p.clone(), num, den, 3),
                &zs,
                &[0, 1, 2],
                &[1],
            );
        }
    }
    for p in [
        vec![1, 1],
        vec![1, 2],
        vec![1, 3],
        vec![2, 2],
        vec![2, 3],
        vec![3, 3],
    ] {
        let zs: Vec<u64> = (0..=2).collect();
        for c in [1, 4] {
            for (num, den) in [(1, 1), (1, 2)] {
                add(
                    &mut out,
                    &base(2, 2, p.clone(), num, den, 4),
                    &zs,
                    &[0, 1, 2],
                    &[c],
                );
            }
        }
    }
    for p in [7u64, 8, 9, 10, 11, 15, 16, 17, 19, 20, 21] {
        add(
            &mut out,
            &base(2, 2, vec![p, p], 1, 1, 3),
            &[0],
            &[1, 2],
            &[4],
        );
    }
    for p in [
        vec![1, 1, 1],
        vec![1, 1, 2],
        vec![1, 2, 2],
        vec![2, 2, 2],
        vec![1, 1, 3],
        vec![1, 2, 3],
    ] {
        let zs: Vec<u64> = (0..=2).collect();
        for (num, den) in [(1, 1), (1, 2)] {
            add(
                &mut out,
                &base(3, 2, p.clone(), num, den, 3),
                &zs,
                &[0, 1, 2],
                &[1],
            );
        }
    }
    for p in [vec![1, 1, 1], vec![1, 1, 2], vec![1, 2, 2], vec![2, 2, 2]] {
        add(&mut out, &base(3, 2, p, 1, 1, 3), &[0, 1], &[0, 1], &[4]);
    }
    for p in [
        vec![3, 4, 5],
        vec![4, 4, 5],
        vec![4, 5, 5],
        vec![5, 5, 5],
        vec![5, 6, 6],
    ] {
        add(&mut out, &base(3, 2, p, 1, 1, 3), &[0], &[1], &[4]);
    }
    for p in [
        vec![7, 8, 9],
        vec![8, 8, 8],
        vec![8, 9, 9],
        vec![10, 10, 12],
        vec![10, 11, 11],
    ] {
        add(&mut out, &base(3, 2, p, 1, 1, 3), &[0], &[2], &[4]);
    }
    for p in [vec![1, 1, 1, 2], vec![1, 2, 2, 3]] {
        for (num, den) in [(1, 1), (1, 2)] {
            add(
                &mut out,
                &base(4, 2, p.clone(), num, den, 3),
                &[0, 1],
                &[0, 1],
                &[1],
            );
        }
    }
    out
}

pub(super) fn partial_selected(cfg: &Config) -> bool {
    cfg.p.iter().all(|&x| x <= 2)
        && cfg.m <= 3
        && cfg.d <= 2
        && cfg.z <= 1
        && (cfg.h <= 1 || (cfg.m <= 2 && cfg.h == 2))
}
