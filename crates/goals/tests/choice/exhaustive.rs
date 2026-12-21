use std::collections::BTreeSet;

use qoredb_goals::tournament::choice::{Loss, distinguish, synthesize};

use super::oracle;

#[derive(Debug, Default)]
pub struct Summary {
    pub layouts: usize,
    pub configs: usize,
    pub channels: usize,
    pub decode_checks: usize,
    pub decode_refusals_expected: usize,
    pub empty_fragment_successes: usize,
    pub partial_fragment_successes: usize,
    pub unconfirmed_rejections: usize,
    pub impossible_symbol_rejections: usize,
    pub monotonic_checks: usize,
    pub distinguish_cross_checks: usize,
    pub distinct_patterns: usize,
    pub alphabet_dist: [[usize; 5]; 3],
}

pub fn run() -> Summary {
    let partitions = oracle::canonical_partitions();
    assert_eq!(partitions.len(), 15);
    let mut cache = oracle::ChannelCache::new(partitions.clone());
    let losses = [Loss::Paired, Loss::Independent, Loss::Blackout];
    let mut summary = Summary::default();
    let mut patterns = BTreeSet::new();

    for &site0 in &partitions {
        for &site1 in &partitions {
            for &site2 in &partitions {
                let layout = [site0, site1, site2];
                summary.layouts += 1;
                let mut alphabets = [[[0usize; 3]; 8]; 3];

                for ready in 0..8u8 {
                    for (loss_index, &loss) in losses.iter().enumerate() {
                        let encoding = synthesize(layout, ready, loss).unwrap_or_else(|error| {
                            panic!(
                                "synthesize failed layout={layout:?} ready={ready} loss={loss:?}: {error}"
                            )
                        });
                        summary.configs += 1;

                        for voter in 0..3usize {
                            summary.channels += 1;
                            let edges = oracle::channel_edges(layout, ready, loss, voter);
                            patterns.insert(edges);
                            let minimum = cache.chromatic4(edges);
                            let vote = encoding.vote[voter];
                            let alphabet = oracle::alphabet(&vote);

                            assert!(
                                oracle::is_canonical(vote),
                                "noncanonical vote layout={layout:?} ready={ready} loss={loss:?} voter={voter} vote={vote:?}"
                            );
                            assert_eq!(
                                alphabet, minimum,
                                "alphabet layout={layout:?} ready={ready} loss={loss:?} voter={voter} edges={edges:x} vote={vote:?}"
                            );
                            assert!(
                                oracle::is_coloring(&vote, edges),
                                "invalid coloring layout={layout:?} ready={ready} loss={loss:?} voter={voter} edges={edges:x} vote={vote:?}"
                            );
                            assert_eq!(
                                encoding.bits[voter],
                                oracle::expected_bits(alphabet),
                                "bits layout={layout:?} ready={ready} loss={loss:?} voter={voter} alphabet={alphabet}"
                            );
                            assert!(encoding.bits[voter] <= 2);
                            alphabets[loss_index][ready as usize][voter] = alphabet;
                            summary.alphabet_dist[loss_index][alphabet] += 1;

                            let rows = oracle::observation_rows(layout, ready, loss, voter);
                            assert!(
                                (1..=64).contains(&rows.len()),
                                "observation row count layout={layout:?} ready={ready} loss={loss:?} voter={voter}"
                            );
                            assert_eq!(
                                oracle::induced_edges(&[0, 1, 2, 3], &rows),
                                edges,
                                "enumerated observations disagree layout={layout:?} ready={ready} loss={loss:?} voter={voter}"
                            );
                            let labels = distinguish(&[0, 1, 2, 3], &rows).unwrap_or_else(|error| {
                                panic!(
                                    "distinguish failed layout={layout:?} ready={ready} loss={loss:?} voter={voter}: {error}"
                                )
                            });
                            assert!(oracle::canonical_labels(&labels));
                            assert_eq!(
                                oracle::label_alphabet(&labels),
                                alphabet,
                                "distinguish alphabet layout={layout:?} ready={ready} loss={loss:?} voter={voter} labels={labels:?} vote={vote:?}"
                            );
                            let label_array: [u8; 4] =
                                labels.as_slice().try_into().expect("four history labels");
                            assert!(oracle::is_coloring(&label_array, edges));
                            summary.distinguish_cross_checks += 1;

                            for visible in oracle::allowed_visible_masks(ready, loss, voter) {
                                for subset in 0u8..8 {
                                    if subset & !visible != 0 {
                                        continue;
                                    }
                                    for state in 0..4u8 {
                                        let symbol = vote[state as usize];
                                        let fragments =
                                            oracle::fragments_for(layout, subset, state);
                                        let got = encoding.decode(voter, symbol, fragments);
                                        let expected =
                                            oracle::decode_expect(&vote, layout, symbol, fragments);
                                        summary.decode_checks += 1;
                                        match (got, expected) {
                                            (Ok(actual), Ok(want)) => {
                                                assert_eq!(
                                                    actual, want,
                                                    "decode mismatch layout={layout:?} ready={ready} loss={loss:?} voter={voter} symbol={symbol} visible={visible} subset={subset} state={state} vote={vote:?}"
                                                );
                                                if subset == 0 {
                                                    summary.empty_fragment_successes += 1;
                                                } else if subset != visible {
                                                    summary.partial_fragment_successes += 1;
                                                }
                                            }
                                            (Err(_), Err(())) => {
                                                summary.decode_refusals_expected += 1;
                                            }
                                            (got, expected) => panic!(
                                                "decode outcome layout={layout:?} ready={ready} loss={loss:?} voter={voter} symbol={symbol} visible={visible} subset={subset} state={state} got={got:?} expected={expected:?}"
                                            ),
                                        }
                                    }
                                }
                            }

                            if ready != 7 {
                                let site = (0..3usize)
                                    .find(|&site| ready & (1 << site) == 0)
                                    .expect("unready site");
                                let mut fragments = [None; 3];
                                fragments[site] = Some(layout[site][0]);
                                let got = encoding.decode(voter, vote[0], fragments);
                                assert!(
                                    got.is_err(),
                                    "unconfirmed source accepted layout={layout:?} ready={ready} loss={loss:?} voter={voter} fragments={fragments:?}"
                                );
                                summary.unconfirmed_rejections += 1;
                            }

                            assert!(
                                encoding.decode(voter, 4, [None; 3]).is_err(),
                                "impossible symbol accepted layout={layout:?} ready={ready} loss={loss:?} voter={voter}"
                            );
                            assert!(
                                encoding.decode(voter, 255, [None; 3]).is_err(),
                                "impossible symbol accepted layout={layout:?} ready={ready} loss={loss:?} voter={voter}"
                            );
                            summary.impossible_symbol_rejections += 2;
                        }
                    }
                }

                for (loss_index, by_ready) in alphabets.iter().enumerate() {
                    for ready in 0..8usize {
                        for bit in 0..3usize {
                            let high = ready | (1 << bit);
                            if high == ready {
                                continue;
                            }
                            for (voter, (&low, &high_value)) in by_ready[ready]
                                .iter()
                                .zip(by_ready[high].iter())
                                .enumerate()
                            {
                                assert!(
                                    high_value <= low,
                                    "ready monotonicity layout={layout:?} loss={loss_index} ready={ready}->{high} voter={voter}"
                                );
                                summary.monotonic_checks += 1;
                            }
                        }
                    }
                    for (voter, &zero) in by_ready[0].iter().enumerate() {
                        assert_eq!(
                            zero, 4,
                            "ready zero alphabet layout={layout:?} loss={loss_index} voter={voter}"
                        );
                    }
                }
                for ready in 0..8usize {
                    for voter in 0..3usize {
                        assert!(
                            alphabets[0][ready][voter] <= alphabets[1][ready][voter],
                            "paired/independent order layout={layout:?} ready={ready} voter={voter}"
                        );
                        assert!(
                            alphabets[1][ready][voter] <= alphabets[2][ready][voter],
                            "independent/blackout order layout={layout:?} ready={ready} voter={voter}"
                        );
                        assert_eq!(
                            alphabets[2][ready][voter], 4,
                            "blackout alphabet layout={layout:?} ready={ready} voter={voter}"
                        );
                        summary.monotonic_checks += 2;
                    }
                }
            }
        }
    }

    summary.distinct_patterns = patterns.len();
    assert_eq!(summary.layouts, 15 * 15 * 15);
    assert_eq!(summary.configs, 15 * 15 * 15 * 8 * 3);
    assert_eq!(summary.channels, 15 * 15 * 15 * 8 * 3 * 3);
    assert_eq!(
        summary.alphabet_dist[0].iter().sum::<usize>(),
        15 * 15 * 15 * 8 * 3
    );
    assert_eq!(
        summary.alphabet_dist[1].iter().sum::<usize>(),
        15 * 15 * 15 * 8 * 3
    );
    assert_eq!(
        summary.alphabet_dist[2].iter().sum::<usize>(),
        15 * 15 * 15 * 8 * 3
    );
    assert_eq!(summary.alphabet_dist[2], [0, 0, 0, 0, 15 * 15 * 15 * 8 * 3]);
    summary
}
