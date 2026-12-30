//! Exhaust balanced chronological assignments without using the
//! generating function to select them or to place the delayed names.
use super::moment::{Calendar, page_terms};
use serde_json::{Value, json};

// Choose every subset that waits for final publication. Others may
// use a temporary singleton on arrival and then one final rewrite.
fn optimum(labels: &[usize], deadlines: &[usize], m: usize, h: usize) -> usize {
    let mut best = labels.len();
    for repeat in 0usize..1 << labels.len() {
        let writes = repeat.count_ones() as usize;
        if writes >= best {
            continue;
        }
        let fits = (0..m).all(|cut| {
            (0..labels.len())
                .filter(|&i| repeat & (1 << i) == 0 && labels[i] <= cut && cut < deadlines[i])
                .count()
                <= h
        });
        if fits {
            best = writes;
        }
    }
    best
}

fn count(m: usize, d: usize, b: usize) -> Value {
    let n = m * d;
    let mut cases = 0;
    let mut states = vec![vec![0usize; n + 1]; d + 1];
    let mut sums = [0u128; 4];
    for mut word in 0..m.pow(n as u32) {
        let mut labels = vec![0; n];
        let mut counts = vec![0; m];
        for entry in &mut labels {
            *entry = word % m;
            counts[*entry] += 1;
            word /= m;
        }
        if counts.iter().any(|&x| x != d) {
            continue;
        }
        cases += 1;
        let deadlines = labels
            .chunks(b)
            .flat_map(|page| std::iter::repeat_n(*page.iter().max().unwrap(), b))
            .collect::<Vec<_>>();
        let costs = labels
            .iter()
            .zip(&deadlines)
            .map(|(a, z)| z - a)
            .collect::<Vec<_>>();
        let scores: [usize; 4] =
            std::array::from_fn(|i| costs.iter().map(|lag| (i + 1).saturating_sub(*lag)).sum());
        for (sum, score) in sums.iter_mut().zip(scores) {
            *sum += 1u128 << score;
        }
        for (h, hist) in states.iter_mut().enumerate() {
            let r = optimum(&labels, &deadlines, m, h);
            hist[r] += 1;
            for (i, score) in scores.iter().enumerate() {
                assert!(score + h * (m - 1) >= (i + 1) * (n - r));
            }
        }
    }
    let cal = Calendar::new(m as u128, d as u128, b as u32);
    for (i, &sum) in sums.iter().enumerate() {
        let z = page_terms(m as u128, i as u32 + 1)
            .map(|(a, c)| a.pow(b as u32) - c.pow(b as u32))
            .sum::<u128>();
        assert!(sum <= z.pow((n / b) as u32));
    }
    for (h, hist) in states.iter().enumerate() {
        let hardest = hist.iter().rposition(|&v| v != 0).unwrap();
        assert!(cal.floor(0, h as u128, false).unwrap().0 <= hardest as u128);
        assert_eq!(hist.iter().sum::<usize>(), cases);
    }
    json!({"days":m,"per_day":d,"slots":b,"assignments":cases,"repeat_histograms_by_front":states})
}

pub fn verify() -> Value {
    let labels = [0, 1, 0, 1];
    let waits = [0, 1, 2].map(|h| optimum(&labels, &[1; 4], 2, h));
    assert_eq!(waits, [2, 1, 0]);
    let rows = [
        (1, 4, 2),
        (2, 2, 1),
        (2, 2, 2),
        (3, 2, 3),
        (4, 2, 2),
        (4, 2, 4),
    ]
    .map(|(m, d, b)| count(m, d, b));
    json!({"two_crossed_pages":waits,"rows":rows})
}
