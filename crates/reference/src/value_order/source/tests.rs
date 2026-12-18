use super::{base_time, normal_keys, write_key, write_time};
use qoredb_goals::order::value;

const COHORTS: usize = 8 * value::COHORTS;

#[test]
fn migrates_175_across_512_cohorts() {
    let mut seen = [false; 4];
    for c in 0..COHORTS {
        for i in 0..24u8 {
            for old in normal_keys(i) {
                for dense in [false, true] {
                    let key = write_key(c, i, old, dense);
                    if old == 175 {
                        let expected = 175 + (((c / 64) + usize::from(c % 16 == 7)) % 4) as u8;
                        assert_eq!(key, expected);
                        seen[usize::from(key - 175)] = true;
                    } else if !dense {
                        assert_eq!(key, old);
                    }
                }
            }
        }
    }
    assert!(seen.iter().all(|&s| s));
    assert!(write_key(7, 23, 175, false) == 176);
    assert!(write_key(64, 23, 175, false) == 176);
    assert!(write_key(128, 23, 175, false) == 177);
    assert!(write_key(192, 23, 175, false) == 178);
}

#[test]
fn exceptional_late_correction_is_sparse() {
    let mut seen = [false; 2];
    for c in 0..COHORTS {
        for i in 0..24u8 {
            for at in 0..4 {
                let time = write_time(c, i, at, false);
                let expected = if i == 6 && at == 3 && c % 16 == 11 {
                    let late = 8 + ((c / 16) % 2) as i64;
                    seen[(late - 8) as usize] = true;
                    late
                } else {
                    base_time(c)
                };
                assert_eq!(time, expected);
            }
        }
    }
    assert_eq!(write_time(11, 6, 3, false), 8);
    assert_eq!(write_time(27, 6, 3, false), 9);
    assert_eq!(write_time(11, 6, 2, false), base_time(11));
    assert_eq!(write_time(11, 5, 3, false), base_time(11));
    assert_eq!(write_time(10, 6, 3, false), base_time(10));
    assert!(seen.iter().all(|&s| s));
}

#[test]
fn dense_changes_keys_and_times() {
    let mut moved = 0;
    let mut changed_time = 0;
    for c in 0..COHORTS {
        for i in 0..24u8 {
            for (at, old) in normal_keys(i).into_iter().enumerate() {
                let key = write_key(c, i, old, true);
                if old == 175 {
                    assert!((175..=178).contains(&key));
                } else if (128..=173).contains(&old)
                    && ((c * 13 + usize::from(i) * 11 + c / 9) % 7) < 3
                {
                    assert_eq!(key, old + 52);
                    moved += 1;
                } else {
                    assert_eq!(key, old);
                }
                let expected = 10
                    + ((c * 7 + usize::from(i) * 17 + at * 3 + (c / 3) * at + c / 17) % 19) as i64;
                assert_eq!(write_time(c, i, at, true), expected);
                if expected != base_time(c) {
                    changed_time += 1;
                }
            }
        }
    }
    assert!(moved > 0);
    assert!(changed_time > 0);
}

#[test]
fn preserves_guard_keys_and_key_bound() {
    for c in 0..COHORTS {
        for i in 0..24u8 {
            for old in normal_keys(i) {
                for dense in [false, true] {
                    let key = write_key(c, i, old, dense);
                    assert!(key <= 225);
                    if old < 128 {
                        assert_eq!(key, old);
                    }
                    if old == 174 {
                        assert_eq!(key, old);
                    }
                }
            }
        }
        assert_eq!(write_key(c, 0, 0, true), 0);
        assert_eq!(write_key(c, 0, 1, true), 1);
        assert_eq!(write_key(c, 1, 2, true), 2);
    }
}
