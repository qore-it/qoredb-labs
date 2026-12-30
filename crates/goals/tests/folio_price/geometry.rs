//! Minimal GF(4) affine-plane parallel-class geometry for the price checks.

pub struct GeometryStats {
    pub points: usize,
    pub classes: usize,
    pub lines_per_class: usize,
    pub line_size: usize,
    pub pairs_covered: usize,
    pub pairs_per_class: [usize; 5],
    pub neighbor_partition: bool,
}

fn gf_mul(a: u8, b: u8) -> u8 {
    let mut r = 0u8;
    let mut x = a & 3;
    let mut y = b & 3;
    for _ in 0..2 {
        if y & 1 != 0 {
            r ^= x;
        }
        y >>= 1;
        let hi = x & 2 != 0;
        x = (x << 1) & 3;
        if hi {
            x ^= 3; // x^2 = x + 1 in GF(4)
        }
    }
    r & 3
}

fn line_points(class: usize, index: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for x in 0..4u8 {
        for y in 0..4u8 {
            let on = if class == 4 {
                usize::from(x) == index
            } else {
                usize::from(y) == usize::from(gf_mul(class as u8, x) ^ index as u8)
            };
            if on {
                out.push(usize::from(x) * 4 + usize::from(y));
            }
        }
    }
    out
}

pub fn validate() -> GeometryStats {
    let mut lines = Vec::with_capacity(5);
    for class in 0..5 {
        let class_lines: Vec<Vec<usize>> = (0..4).map(|i| line_points(class, i)).collect();
        for line in &class_lines {
            assert_eq!(line.len(), 4, "line size");
            for i in 0..line.len() {
                for j in i + 1..line.len() {
                    assert_ne!(line[i], line[j], "distinct line points");
                }
            }
        }
        let mut seen = [0u8; 16];
        for line in &class_lines {
            for &point in line {
                seen[point] += 1;
            }
        }
        assert_eq!(seen, [1u8; 16], "class partition");
        lines.push(class_lines);
    }

    let mut pair_count = 0usize;
    let mut pairs_per_class = [0usize; 5];
    for a in 0..16usize {
        for b in a + 1..16usize {
            let mut classes_with_pair = Vec::new();
            for (class, class_lines) in lines.iter().enumerate() {
                let hits = class_lines
                    .iter()
                    .filter(|line| line.contains(&a) && line.contains(&b))
                    .count();
                if hits > 0 {
                    assert_eq!(hits, 1, "pair shared by two lines in one class");
                    classes_with_pair.push(class);
                }
            }
            assert_eq!(classes_with_pair.len(), 1, "pair belongs to one class");
            pairs_per_class[classes_with_pair[0]] += 1;
            pair_count += 1;
        }
    }
    assert_eq!(pair_count, 120);
    assert_eq!(pairs_per_class, [24; 5]);

    let mut neighbor_partition = true;
    for site in 0..16usize {
        let mut peer_hits = [0u8; 16];
        for class_lines in &lines {
            let line = class_lines
                .iter()
                .find(|line| line.contains(&site))
                .expect("site on one line per class");
            for &neighbor in line {
                if neighbor != site {
                    peer_hits[neighbor] += 1;
                }
            }
        }
        for (peer, &hits) in peer_hits.iter().enumerate() {
            if peer == site {
                assert_eq!(hits, 0);
            } else {
                neighbor_partition &= hits == 1;
            }
        }
    }
    assert!(neighbor_partition);

    GeometryStats {
        points: 16,
        classes: 5,
        lines_per_class: 4,
        line_size: 4,
        pairs_covered: pair_count,
        pairs_per_class,
        neighbor_partition,
    }
}
