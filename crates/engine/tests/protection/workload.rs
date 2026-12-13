//! Cross-route foreground writes, temporal reads, ranking and live subscriptions.

use crate::Client;
use crate::oracle::Oracle;
use check::{
    accept, bytes, delete, events, follow, page, point, put, relabel, update, view, writes_of,
};
use qoredb::Receipt;
use qoredb::handoff::branches::{Action, Error, Query, Request, Rule, Select, View};
use qoredb::quorum::{Command, Failure};
use serde::Serialize;
use std::time::Instant;

#[path = "workload/check.rs"]
mod check;
#[path = "workload/finish.rs"]
mod finish;
const PAGE: usize = 2;
const FEED: usize = 8;
const WALKS: usize = 16;
const HORIZON: i64 = 30;
const RANK: (u8, u8) = (1, 8);

#[derive(Serialize, Debug)]
pub struct Outcome {
    pub receipt: Receipt,
    #[serde(skip)]
    pub ack: Instant,
    pub retry: Option<Receipt>,
    pub points: u64,
    pub pages: u64,
    pub deliveries: u64,
    pub feed_pages: u64,
    pub refusals: u64,
    pub redactions: u64,
    pub payload_bytes: u64,
}

#[derive(Default, Clone, Copy)]
struct Tally {
    points: u64,
    pages: u64,
    deliveries: u64,
    feed_pages: u64,
    refusals: u64,
    redactions: u64,
    payload_bytes: u64,
}

impl Tally {
    fn into_outcome(self, receipt: Receipt, retry: Option<Receipt>, ack: Instant) -> Outcome {
        Outcome {
            receipt,
            ack,
            retry,
            points: self.points,
            pages: self.pages,
            deliveries: self.deliveries,
            feed_pages: self.feed_pages,
            refusals: self.refusals,
            redactions: self.redactions,
            payload_bytes: self.payload_bytes,
        }
    }
}

/// The scheduled stream: eight seed decisions, 64 ordered transactions.
pub struct Workload {
    model: Oracle,
    red: Query,
    next: u64,
    pins: [Option<View>; 3],
    old_rank: Option<View>,
    old_private: Option<View>,
    joint: Option<(Command, Receipt)>,
}

impl Workload {
    /// Exactly eight commits: forks at cut 1 keep `key 1 = red` on both
    /// siblings, which the parent overwrote at cut 2 with `blue`.
    pub fn seed(c: &mut impl Client) -> Self {
        let mut model = Oracle::new();
        let base = view(c, 0);
        accept(
            c,
            &mut model,
            1,
            base,
            update(vec![put(1, 30, "red"), put(2, 30, "red red ash ash")]),
        );
        let base = view(c, 0);
        accept(
            c,
            &mut model,
            2,
            base.clone(),
            update(vec![
                put(1, 40, "blue"),
                put(129, 31, "secret"),
                put(130, 32, "restricted"),
            ]),
        );
        accept(
            c,
            &mut model,
            3,
            base.clone(),
            Action::Fork { child: 1, owner: 1 },
        );
        accept(c, &mut model, 4, base, Action::Fork { child: 2, owner: 2 });
        let branch1 = view(c, 1);
        accept(
            c,
            &mut model,
            5,
            branch1,
            update(vec![put(140, 50, &["gray"; 14].join(" "))]),
        );
        let branch2 = view(c, 2);
        accept(c, &mut model, 6, branch2, update(vec![delete(1, 10)]));
        let old_private = view(c, 2);
        let branch2 = view(c, 2);
        accept(
            c,
            &mut model,
            7,
            branch2,
            update(vec![put(131, 35, "red blue")]),
        );
        let old_rank = view(c, 1);
        let branch1 = view(c, 1);
        accept(c, &mut model, 8, branch1, update(vec![put(2, 5, "blue")]));
        let pins = [0u32, 1, 2].map(|branch| Some(view(c, branch)));
        assert_eq!(model.through(), 8, "seed is exactly eight decisions");
        Self {
            model,
            red: Query {
                select: Select::Latest,
                start: RANK.0,
                end: RANK.1,
                text: Some("red".into()),
            },
            next: 1,
            pins,
            old_rank: Some(old_rank),
            old_private: Some(old_private),
            joint: None,
        }
    }

    /// One scheduled foreground operation; ordinals must arrive in order.
    pub fn transact(&mut self, c: &mut impl Client, ordinal: u64) -> Outcome {
        assert!(
            (1..=64).contains(&ordinal),
            "ordinal {ordinal} must be within 1..=64"
        );
        assert_eq!(ordinal, self.next, "transactions must run 1..=64 in order");
        assert!(self.pins.iter().all(Option::is_some), "seed must run first");
        let policy = matches!(ordinal, 17 | 18);
        let branch = if policy {
            0
        } else {
            u32::try_from((ordinal - 1) % 3).unwrap()
        };
        let action = match ordinal {
            17 => Action::Policy(Rule::Deny(130, true)),
            18 => Action::Policy(Rule::Erase(129)),
            _ => update(self.writes(ordinal)),
        };
        let base = view(c, branch);
        let command = Command {
            actor: base.branch,
            request: Request {
                id: 100 + ordinal,
                base,
                action,
            },
        };
        let mut t = Tally::default();
        if ordinal == 19 {
            c.lose_ack(&command);
        }
        let result = c.commit(&command);
        let ack = Instant::now();
        let receipt = result.unwrap_or_else(|failure| panic!("commit at {ordinal}: {failure:?}"));
        t.payload_bytes += bytes(&command);
        let retry = if ordinal == 19 {
            assert_eq!(receipt.events, 2, "the joint write carries two keys");
            let mut wrong = command.clone();
            wrong.request.action = update(vec![put(7, 90, "different")]);
            assert_eq!(
                c.commit(&wrong),
                Err(Failure::Rejected(Error::Mismatch)),
                "the applied bytes own request {}",
                command.request.id
            );
            t.refusals += 1;
            Some(receipt)
        } else {
            None
        };
        assert_eq!(
            receipt.sequence,
            self.model.through() + 1,
            "ordinal {ordinal} must occupy its scheduled position"
        );
        assert_eq!(receipt.events, events(&command.request.action));
        self.model.accept(receipt.sequence, &command.request);

        let current = view(c, branch);
        assert_eq!(
            current.cut.through, receipt.sequence,
            "the affected branch serves the new head"
        );
        for write in writes_of(&command.request.action) {
            let doc = point(c, &self.model, &mut t, &current, write.key, Select::Latest)
                .expect("the written key is visible");
            assert_eq!(
                doc.id.transaction, receipt.sequence,
                "key {} belongs to sequence {}",
                write.key, receipt.sequence
            );
        }
        if policy {
            self.check_policy(c, &mut t, ordinal, &current);
        }
        page(c, &self.model, &mut t, &current, &self.red, PAGE);
        point(
            c,
            &self.model,
            &mut t,
            &current,
            2,
            Select::Effective(HORIZON),
        );
        let pinned = self.pins[branch as usize].as_ref().expect("pinned cursor");
        let previous = relabel(c, pinned);
        assert_eq!(previous.cut, pinned.cut, "refresh keeps the pinned cut");
        let delivered = follow(c, &self.model, &mut t, &previous, &current, FEED);
        let expected: Vec<u64> = if policy {
            vec![]
        } else {
            vec![receipt.sequence]
        };
        assert_eq!(
            delivered.iter().map(|d| d.position).collect::<Vec<_>>(),
            expected,
            "the subscriber must resume at its pinned cursor"
        );
        self.pins[branch as usize] = Some(current);
        self.next = ordinal + 1;
        if ordinal == 19 {
            self.joint = Some((command, receipt));
        }
        t.into_outcome(receipt, retry, ack)
    }
}
