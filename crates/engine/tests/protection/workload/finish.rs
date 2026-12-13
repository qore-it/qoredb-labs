//! The post-promotion audit and the closing write.

use super::check::{
    bytes, feed, feed_head, follow, page, point, put, redacted, refuse_stale, relabel, update,
    view, writes_of,
};
use super::{FEED, HORIZON, Outcome, PAGE, Tally, Workload};
use crate::Client;
use qoredb::VersionId;
use qoredb::handoff::branches::{Edit, Request, Select, View, Write};
use qoredb::quorum::{Command, Read};
use std::time::Instant;

impl Workload {
    /// Post-promotion audit, then one further write at sequence 73.
    pub fn finish(&mut self, c: &mut impl Client) -> Outcome {
        assert_eq!(self.next, 65, "finish follows ordinal 64");
        assert!(self.pins.iter().all(Option::is_some));
        let (joint, saved) = self.joint.clone().expect("the joint write");
        let mut t = Tally::default();
        let retried = c
            .commit(&joint)
            .unwrap_or_else(|failure| panic!("joint retry without the donor: {failure:?}"));
        assert_eq!(
            retried, saved,
            "donor loss must preserve the exact joint receipt"
        );
        t.payload_bytes += bytes(&joint);

        let head = self.model.through();
        assert_eq!(head, 72, "eight seed plus 64 ordered transactions");
        let mut current = Vec::with_capacity(3);
        for branch in 0..3u32 {
            let cut = view(c, branch);
            assert_eq!(cut.cut.through, head, "every branch serves the head");
            current.push(cut);
        }
        for cut in &current {
            page(c, &self.model, &mut t, cut, &self.red, PAGE);
            point(c, &self.model, &mut t, cut, 2, Select::Latest);
            point(c, &self.model, &mut t, cut, 2, Select::Effective(HORIZON));
            feed(c, &self.model, &mut t, cut, FEED);
        }
        assert_eq!(
            point(c, &self.model, &mut t, &current[0], 1, Select::Latest)
                .expect("parent key one")
                .edit
                .text(),
            Some("blue"),
            "the parent never saw the private deletion"
        );
        assert!(
            matches!(
                point(c, &self.model, &mut t, &current[1], 1, Select::Latest)
                    .expect("fork key one")
                    .edit,
                Edit::Put(_)
            ),
            "the fork at cut one keeps the red version"
        );
        assert!(
            matches!(
                point(c, &self.model, &mut t, &current[2], 1, Select::Latest)
                    .expect("private key one")
                    .edit,
                Edit::Delete(_)
            ),
            "the deletion stays on its sibling"
        );
        for cut in &current[..2] {
            assert!(
                point(c, &self.model, &mut t, cut, 131, Select::Latest).is_none(),
                "a sibling insert must not leak"
            );
        }
        assert_eq!(
            point(c, &self.model, &mut t, &current[2], 131, Select::Latest)
                .expect("sibling insert")
                .edit,
            Edit::Put("red blue".into())
        );
        assert_eq!(
            point(c, &self.model, &mut t, &current[0], 129, Select::Latest)
                .expect("erased key")
                .edit,
            Edit::Erased
        );
        assert_eq!(
            point(c, &self.model, &mut t, &current[0], 130, Select::Latest)
                .expect("denied key")
                .edit,
            Edit::Denied
        );
        let items = feed_head(c, &self.model, &mut t, &current[0], FEED);
        let denied = items
            .iter()
            .flat_map(|delivery| &delivery.changes)
            .find(|change| change.key == 130)
            .expect("the denied change is delivered");
        assert_eq!(denied.edit, Edit::Denied, "feeds carry the redaction");
        let erased = items
            .iter()
            .flat_map(|delivery| &delivery.changes)
            .find(|change| change.key == 129)
            .expect("the erased change is delivered");
        assert_eq!(erased.edit, Edit::Erased, "feeds carry the erasure");
        assert_eq!(
            point(
                c,
                &self.model,
                &mut t,
                &current[1],
                2,
                Select::Exact(VersionId {
                    transaction: 8,
                    ordinal: 0,
                })
            )
            .expect("pinned version")
            .id,
            VersionId {
                transaction: 8,
                ordinal: 0
            },
            "the exact pinned version is addressable"
        );

        let raw_rank = self.old_rank.clone().expect("old ranked cut");
        let raw_private = self.old_private.clone().expect("old private cut");
        let old_rank = relabel(c, &raw_rank);
        let old_private = relabel(c, &raw_private);
        let rank = page(c, &self.model, &mut t, &old_rank, &self.red, PAGE);
        assert_eq!(
            rank.iter().map(|hit| hit.doc.key).collect::<Vec<_>>(),
            vec![2, 1],
            "the nonmatching insert still reverses rank"
        );
        assert_eq!(
            point(c, &self.model, &mut t, &old_rank, 2, Select::Latest)
                .expect("pinned key two")
                .id,
            VersionId {
                transaction: 1,
                ordinal: 1
            }
        );
        point(
            c,
            &self.model,
            &mut t,
            &old_rank,
            2,
            Select::Effective(HORIZON),
        );
        feed(c, &self.model, &mut t, &old_rank, FEED);
        assert!(
            matches!(
                point(c, &self.model, &mut t, &old_private, 1, Select::Latest)
                    .expect("old private deletion")
                    .edit,
                Edit::Delete(_)
            ),
            "the old sibling cut keeps its deletion"
        );
        assert!(
            point(c, &self.model, &mut t, &old_private, 131, Select::Latest).is_none(),
            "the sibling insert follows the pinned cut"
        );
        feed(c, &self.model, &mut t, &old_private, FEED);
        let followed = follow(c, &self.model, &mut t, &old_rank, &current[1], FEED);
        assert_eq!(
            followed.first().map(|delivery| delivery.position),
            Some(8),
            "the subscriber resumes after the pinned cut"
        );
        let followed = follow(c, &self.model, &mut t, &old_private, &current[2], FEED);
        assert_eq!(
            followed.first().map(|delivery| delivery.position),
            Some(7),
            "the private subscriber resumes after its pinned cut"
        );
        for pin in [&raw_rank, &raw_private] {
            refuse_stale(
                c,
                &mut t,
                pin.branch,
                Read::Page(pin.clone(), self.red.clone(), None, PAGE),
            );
            refuse_stale(
                c,
                &mut t,
                pin.branch,
                Read::Point(pin.clone(), 2, Select::Latest),
            );
            refuse_stale(c, &mut t, pin.branch, Read::Feed(pin.clone(), None, FEED));
        }

        let base = current[0].clone();
        let action = update(vec![put(7, 200, "red close"), put(145, 200, "ash close")]);
        let command = Command {
            actor: base.branch,
            request: Request {
                id: 165,
                base,
                action,
            },
        };
        let result = c.commit(&command);
        let ack = Instant::now();
        let receipt = result.unwrap_or_else(|failure| panic!("closing write: {failure:?}"));
        t.payload_bytes += bytes(&command);
        assert_eq!(
            receipt.sequence,
            head + 1,
            "the closing write extends the head"
        );
        assert_eq!(receipt.sequence, 73);
        assert_eq!(receipt.events, 2);
        self.model.accept(receipt.sequence, &command.request);
        let next = view(c, 0);
        assert_eq!(next.cut.through, 73);
        for write in writes_of(&command.request.action) {
            let doc = point(c, &self.model, &mut t, &next, write.key, Select::Latest)
                .expect("the closing write is visible");
            assert_eq!(doc.id.transaction, 73);
        }
        page(c, &self.model, &mut t, &next, &self.red, PAGE);
        point(c, &self.model, &mut t, &next, 2, Select::Effective(HORIZON));
        let previous = relabel(c, self.pins[0].as_ref().expect("pinned cursor"));
        let delivered = follow(c, &self.model, &mut t, &previous, &next, FEED);
        assert_eq!(
            delivered.iter().map(|d| d.position).collect::<Vec<_>>(),
            vec![73],
            "the subscriber sees the closing write"
        );
        self.pins[0] = Some(next);
        t.into_outcome(receipt, Some(retried), ack)
    }

    /// Stale old pins and redacted policy contents at the two policy events.
    pub(super) fn check_policy(
        &self,
        c: &mut impl Client,
        t: &mut Tally,
        ordinal: u64,
        current: &View,
    ) {
        for pin in self.pins.iter().flatten() {
            refuse_stale(
                c,
                t,
                pin.branch,
                Read::Page(pin.clone(), self.red.clone(), None, PAGE),
            );
            refuse_stale(
                c,
                t,
                pin.branch,
                Read::Point(pin.clone(), 2, Select::Latest),
            );
            refuse_stale(c, t, pin.branch, Read::Feed(pin.clone(), None, FEED));
        }
        let key = if ordinal == 17 { 130 } else { 129 };
        let doc =
            point(c, &self.model, t, current, key, Select::Latest).expect("the policy key exists");
        if ordinal == 17 {
            assert_eq!(doc.edit, Edit::Denied, "deny hides key 130");
            assert_eq!(
                point(c, &self.model, t, current, 129, Select::Latest)
                    .expect("key 129")
                    .edit
                    .text(),
                Some("secret")
            );
        } else {
            assert_eq!(doc.edit, Edit::Erased, "erase hides key 129");
            assert_eq!(
                point(c, &self.model, t, current, 130, Select::Latest)
                    .expect("key 130")
                    .edit,
                Edit::Denied
            );
        }
        let items = feed_head(c, &self.model, t, current, FEED);
        assert!(
            items
                .iter()
                .flat_map(|delivery| &delivery.changes)
                .any(|change| change.key == key && redacted(change)),
            "the subscriber sees the policy redaction of key {key}"
        );
    }

    pub(super) fn writes(&self, ordinal: u64) -> Vec<Write> {
        let slot = u8::try_from((ordinal - 1) % 4).unwrap();
        let (low, high) = (3 + slot, 141 + slot);
        let time = 100 + i64::try_from(ordinal).unwrap();
        if ordinal == 19 {
            return vec![
                put(low, time, &["q"; 32].join(" ")),
                put(high, time, &["z"; 32].join(" ")),
            ];
        }
        vec![
            put(low, time, &format!("red {ordinal}")),
            put(high, time, &format!("ash {ordinal}")),
        ]
    }
}
