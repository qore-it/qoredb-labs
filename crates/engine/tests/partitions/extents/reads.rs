//! Whole, frame and auto reads over extents, with proofs from the transfer.
use super::support::*;
use qoredb::{TierReadMode, VersionId};

const POSITIONS: usize = 16;
const RANGES: u64 = 4;
const WIDTH: usize = 2;

#[test]
fn grouped_transfers_install_frame_proofs_for_every_read_mode() {
    for mode in [TierReadMode::Whole, TierReadMode::Frame, TierReadMode::Auto] {
        let dir = ramp(POSITIONS);
        let root = dir.path();
        let answers = reference(root);
        assert_eq!(seal_backlog(root, POSITIONS), RANGES);
        let mut server = bind(root, Plan::extents(WIDTH).reads(mode)).unwrap();
        let mut c = server.client();
        ready(&mut c, POSITIONS as u64);
        let state = wait_ranges(&mut c, RANGES);
        assert_eq!(state.extents, RANGES / WIDTH as u64);
        assert!(state.files > 0);

        // Every grouped transfer installs its frame proofs; nothing backfills.
        let proven = proofs(&mut c, POSITIONS as u64, RANGES);
        assert!(!proven.pending);
        assert!(proven.info.proof_bytes > 0);
        assert_eq!(
            proven.backfill_bytes, 0,
            "a grouped transfer proves its own ranges"
        );

        let cut = c.pin("main", None).unwrap();
        assert_answers(&mut c, &cut, &answers);
        let index = 11;
        let selector = Selector::Exact(VersionId {
            transaction: index as u64 + 1,
            ordinal: 0,
        });
        let read_exact = |client: &mut Client| {
            let found = point(client, &cut, &entity(index), selector)
                .unwrap_or_else(|| panic!("missing {mode:?} point"));
            assert_eq!(
                found.version.operation.payload(),
                ramp_put(index).operation.payload()
            );
        };
        let before = c.tier_reads().unwrap();
        read_exact(&mut c);
        let after = c.tier_reads().unwrap();
        match mode {
            TierReadMode::Whole => {
                assert_eq!(after.whole_reads, before.whole_reads + 1);
                assert_eq!(after.frame_reads, before.frame_reads);
            }
            TierReadMode::Frame => {
                assert_eq!(after.frame_reads, before.frame_reads + 1);
                assert_eq!(after.whole_reads, before.whole_reads);
            }
            TierReadMode::Auto => {
                assert_eq!(after.frame_reads, before.frame_reads + 1);
                assert_eq!(after.whole_reads, before.whole_reads);
                read_exact(&mut c);
                let again = c.tier_reads().unwrap();
                assert_eq!(
                    again.frame_reads,
                    before.frame_reads + 2,
                    "each auto point paid one indexed proof read"
                );
                assert_eq!(again.whole_reads, before.whole_reads);
            }
        }

        // Every position reads exactly, including across each extent boundary.
        for transaction in 1..=POSITIONS as u64 {
            let index = transaction as usize - 1;
            let found = point(
                &mut c,
                &cut,
                &entity(index),
                Selector::Exact(VersionId {
                    transaction,
                    ordinal: 0,
                }),
            )
            .unwrap_or_else(|| panic!("missing position {transaction}"));
            assert_eq!(
                found.version.operation.payload(),
                ramp_put(index).operation.payload(),
                "position {transaction} differs in {mode:?}"
            );
        }
        server.stop();
    }
}
