//! The scheduled operations, each verified against the independent replay.

use super::check::{
    feed, follow, old, page, point, ranges, redacted, refuse_stale, relabel, view, visible, whole,
};
use super::{
    FEED, PAGE, Step, Tally, Workload, delete, micros, put, red, submit, update, writes_of,
};
use crate::Client;
use qoredb::handoff::branches::{Action, Edit, Error, Request, Rule, Select, View, Write};
use qoredb::quorum::{Command, Failure, Read};
use std::time::Instant;

impl Workload {
    /// The cold prefix: ids 1..=n alternating the two 009 patches on branch 0.
    pub fn cold(&mut self, c: &mut impl Client, n: u64) {
        assert_eq!(self.model.through(), 0, "cold history must start empty");
        for id in 1..=n {
            let patch = if id % 2 == 0 {
                delete(222)
            } else {
                put(222, 1, "older")
            };
            let base = view(c, 0);
            submit(c, &mut self.model, id, base, Action::Update(vec![patch]));
        }
        self.cold = n;
    }

    /// The seven pre-policy operations of 009, remembering the two old forks.
    pub fn seed(&mut self, c: &mut impl Client) {
        assert_eq!(self.next, 8);
        assert_eq!(
            self.model.through(),
            self.cold,
            "seed follows the cold prefix"
        );
        let base = view(c, 0);
        submit(
            c,
            &mut self.model,
            101,
            base,
            update(&[(1, 30, "red"), (2, 30, "red red ash ash")]),
        );
        let base = view(c, 0);
        submit(
            c,
            &mut self.model,
            102,
            base.clone(),
            update(&[
                (1, 40, "blue"),
                (129, 31, "secret"),
                (130, 32, "restricted"),
            ]),
        );
        for child in [1u32, 2] {
            submit(
                c,
                &mut self.model,
                102 + u64::from(child),
                base.clone(),
                Action::Fork {
                    child,
                    owner: child,
                },
            );
        }
        let base = view(c, 1);
        submit(
            c,
            &mut self.model,
            105,
            base,
            update(&[(140, 50, &["gray"; 14].join(" "))]),
        );
        self.reversed = Some(view(c, 1));
        let base = view(c, 2);
        submit(
            c,
            &mut self.model,
            106,
            base,
            Action::Update(vec![delete(1), put(131, 35, "red blue")]),
        );
        self.sibling = Some(view(c, 2));
        let base = view(c, 1);
        submit(c, &mut self.model, 107, base, update(&[(2, 5, "blue")]));
        for (branch, pin) in self.pins.iter_mut().enumerate() {
            *pin = Some(view(c, branch as u32));
        }
    }

    /// One repair-schedule step at relative position `offset`, 8..=13 in order.
    pub fn advance(&mut self, c: &mut impl Client, offset: u64) -> Step {
        assert!(
            (8..=13).contains(&offset),
            "advance covers 8..=13, not {offset}"
        );
        assert_eq!(offset, self.next, "advance must run 8..=13 in order");
        assert!(self.pins.iter().all(Option::is_some), "seed must run first");
        let command = self.command(c, offset);
        if offset == 10 {
            c.lose_ack(&command);
        }
        let start = Instant::now();
        let receipt = c
            .commit(&command)
            .unwrap_or_else(|failure| panic!("commit at {offset}: {failure:?}"));
        let ack_us = micros(start);
        assert_eq!(
            receipt.sequence,
            self.model.through() + 1,
            "relative {offset} must occupy its scheduled position"
        );
        self.model.accept(receipt.sequence, &command.request);

        let mut t = Tally::default();
        let branch = command.actor;
        let policy = matches!(command.request.action, Action::Policy(_));
        let mut current = Vec::with_capacity(3);
        for b in 0..3 {
            let cut = view(c, b);
            assert_eq!(
                cut.cut.through, receipt.sequence,
                "every branch serves the new head"
            );
            current.push(cut);
        }
        let expect = (!policy).then_some(receipt.sequence);
        self.observe(c, &mut t, branch, &current, expect);
        visible(
            c,
            &self.model,
            &mut t,
            &current[branch as usize],
            writes_of(&command.request.action),
            receipt.sequence,
        );
        if policy {
            for pin in [self.reversed.clone(), self.sibling.clone()].map(Option::unwrap) {
                refuse_stale(
                    c,
                    &mut t,
                    pin.branch,
                    Read::Page(pin.clone(), red(), None, 2),
                );
                refuse_stale(
                    c,
                    &mut t,
                    pin.branch,
                    Read::Point(pin.clone(), 1, Select::Latest),
                );
                refuse_stale(c, &mut t, pin.branch, Read::Feed(pin.clone(), None, FEED));
            }
            let affected = if offset == 8 { 130 } else { 129 };
            let delivered = feed(c, &self.model, &mut t, &current[0], FEED);
            assert!(
                delivered
                    .iter()
                    .flat_map(|delivery| &delivery.changes)
                    .any(|change| change.key == affected && redacted(change)),
                "the subscriber must see the policy redaction of key {affected}"
            );
        }
        self.pins[branch as usize] = Some(current[branch as usize].clone());
        if offset == 10 {
            let mut wrong = command.clone();
            wrong.request.action = Action::Update(vec![put(3, 70, "different")]);
            assert_eq!(
                c.commit(&wrong),
                Err(Failure::Rejected(Error::Mismatch)),
                "the applied bytes own request 110"
            );
            t.refusals += 1;
            self.joint = Some(command);
            self.joint_receipt = Some(receipt);
        }
        self.next = offset + 1;
        let retry = (offset == 10).then_some(receipt);
        t.into_step(receipt, retry, ack_us)
    }

    /// Post-promotion audit with donor 1 gone, then extend to `cold + 14`.
    pub fn finish(&mut self, c: &mut impl Client) -> Step {
        assert_eq!(self.next, 14, "finish follows relative position 13");
        assert!(self.pins.iter().all(Option::is_some));
        let mut t = Tally::default();
        let joint = self.joint.clone().expect("the joint write");
        let expected = self.joint_receipt.expect("the joint receipt");
        let retried = c
            .commit(&joint)
            .unwrap_or_else(|failure| panic!("joint retry with donor 1 gone: {failure:?}"));
        assert_eq!(
            retried, expected,
            "donor loss must preserve the exact receipt"
        );

        let head = self.model.through();
        let mut current = Vec::with_capacity(3);
        for b in 0..3 {
            let cut = view(c, b);
            assert_eq!(cut.cut.through, head);
            current.push(cut);
        }
        for cut in &current {
            whole(c, &self.model, &mut t, cut);
            ranges(c, &self.model, &mut t, cut);
            feed(c, &self.model, &mut t, cut, FEED);
        }
        assert!(point(c, &self.model, &mut t, &current[1], 2, Select::Effective(0)).is_none());
        assert_eq!(
            point(c, &self.model, &mut t, &current[2], 1, Select::Latest)
                .expect("restored sibling")
                .edit,
            Edit::Restore("red blue".into()),
            "sibling restoration"
        );
        assert_eq!(
            point(c, &self.model, &mut t, &current[0], 1, Select::Latest)
                .expect("key one on the parent")
                .edit
                .text(),
            Some("blue"),
            "the private deletion must stay on its sibling"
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

        let reversed = self.reversed.clone().unwrap();
        let sibling = self.sibling.clone().unwrap();
        let old1 = relabel(c, &reversed);
        assert_eq!(
            (old1.branch, old1.cut.clone()),
            (reversed.branch, reversed.cut.clone())
        );
        assert_eq!(
            old1.policy, current[1].policy,
            "the old cut adopts current authorization"
        );
        let old2 = relabel(c, &sibling);
        assert_eq!(
            (old2.branch, old2.cut.clone()),
            (sibling.branch, sibling.cut.clone())
        );
        assert_eq!(old2.policy, current[2].policy);
        for cut in [&old1, &old2] {
            old(c, &self.model, &mut t, cut);
            feed(c, &self.model, &mut t, cut, FEED);
        }
        let rank = page(c, &self.model, &mut t, &old1, &red(), PAGE);
        assert_eq!(
            rank.iter().map(|hit| hit.doc.key).collect::<Vec<_>>(),
            vec![2, 1],
            "the nonmatching insert still reverses rank"
        );
        assert!(
            matches!(
                point(c, &self.model, &mut t, &old2, 1, Select::Latest)
                    .expect("private key")
                    .edit,
                Edit::Delete(_)
            ),
            "the private deletion is isolated on the old sibling cut"
        );
        follow(c, &self.model, &mut t, &old1, &current[1], FEED);
        follow(c, &self.model, &mut t, &old2, &current[2], FEED);
        for pin in [reversed, sibling] {
            refuse_stale(
                c,
                &mut t,
                pin.branch,
                Read::Page(pin.clone(), red(), None, 2),
            );
            refuse_stale(
                c,
                &mut t,
                pin.branch,
                Read::Point(pin.clone(), 1, Select::Latest),
            );
            refuse_stale(c, &mut t, pin.branch, Read::Feed(pin.clone(), None, FEED));
        }

        let command = self.command(c, 14);
        let start = Instant::now();
        let receipt = c
            .commit(&command)
            .unwrap_or_else(|failure| panic!("commit at 14: {failure:?}"));
        let ack_us = micros(start);
        assert_eq!(receipt.sequence, head + 1, "relative 14 extends the head");
        assert_eq!(receipt.events, 2);
        self.model.accept(receipt.sequence, &command.request);
        let previous = self.pins[0].clone().unwrap();
        let refreshed = relabel(c, &previous);
        let next = view(c, 0);
        assert_eq!(next.cut.through, receipt.sequence);
        let delivered = follow(c, &self.model, &mut t, &refreshed, &next, FEED);
        assert!(
            delivered
                .iter()
                .any(|delivery| delivery.position == receipt.sequence),
            "the subscriber must see the extension"
        );
        visible(
            c,
            &self.model,
            &mut t,
            &next,
            writes_of(&command.request.action),
            receipt.sequence,
        );
        self.pins[0] = Some(next);
        self.next = 15;
        t.into_step(receipt, Some(retried), ack_us)
    }

    /// Every ranked, temporal and follow read the repair step must keep exact.
    fn observe(
        &self,
        c: &mut impl Client,
        t: &mut Tally,
        branch: u32,
        current: &[View],
        expect: Option<u64>,
    ) {
        for cut in current {
            page(c, &self.model, t, cut, &red(), PAGE);
            for select in [Select::Effective(5), Select::Effective(30)] {
                point(c, &self.model, t, cut, 2, select);
            }
        }
        let previous = self.pins[branch as usize].clone().expect("previous cut");
        let refreshed = relabel(c, &previous);
        assert_eq!(
            refreshed.cut, previous.cut,
            "refresh must keep the pinned cut"
        );
        assert_eq!(
            refreshed.policy, current[branch as usize].policy,
            "refresh must adopt current authorization"
        );
        let delivered = follow(
            c,
            &self.model,
            t,
            &refreshed,
            &current[branch as usize],
            FEED,
        );
        if let Some(position) = expect {
            assert!(
                delivered
                    .iter()
                    .any(|delivery| delivery.position == position),
                "the subscriber must see the new operation at {position}"
            );
        }
    }

    fn command(&mut self, c: &mut impl Client, offset: u64) -> Command {
        let (actor, action) = match offset {
            8 => (0, Action::Policy(Rule::Deny(130, true))),
            9 => (0, Action::Policy(Rule::Erase(129))),
            10 => (
                1,
                update(&[(3, 70, &"q".repeat(768)), (141, 71, &"z".repeat(768))]),
            ),
            11 => (
                2,
                Action::Update(vec![Write {
                    key: 1,
                    time: 60,
                    edit: Edit::Restore("red blue".into()),
                }]),
            ),
            12 => (0, update(&[(4, 80, "final"), (142, 80, "pair")])),
            13 => (1, update(&[(5, 90, "late"), (143, 90, "tail")])),
            14 => (0, update(&[(6, 100, "closing"), (144, 100, "pair")])),
            other => panic!("no scheduled command at relative {other}"),
        };
        let base = view(c, actor);
        Command {
            actor: base.branch,
            request: Request {
                id: 100 + offset,
                base,
                action,
            },
        }
    }
}
