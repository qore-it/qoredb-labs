//! Scheduled client operations and independent answer checks.

mod check;
mod steps;

use crate::Client;
use crate::oracle::Oracle;
use qoredb::Receipt;
use qoredb::handoff::branches::{Action, Edit, Query, Request, Select, View, Write};
use qoredb::quorum::Command;
use std::time::Instant;

const PAGE: usize = 4;
const FEED: usize = 8;

#[derive(Debug, serde::Serialize)]
pub struct Step {
    pub receipt: Receipt,
    pub retry: Option<Receipt>,
    pub ack_us: u64,
    pub points: u64,
    pub pages: u64,
    pub deliveries: u64,
    pub feed_pages: u64,
    pub refusals: u64,
    pub redactions: u64,
}

#[derive(Default, Clone, Copy)]
struct Tally {
    points: u64,
    pages: u64,
    deliveries: u64,
    feed_pages: u64,
    refusals: u64,
    redactions: u64,
}

impl Tally {
    fn into_step(self, receipt: Receipt, retry: Option<Receipt>, ack_us: u64) -> Step {
        Step {
            receipt,
            retry,
            ack_us,
            points: self.points,
            pages: self.pages,
            deliveries: self.deliveries,
            feed_pages: self.feed_pages,
            refusals: self.refusals,
            redactions: self.redactions,
        }
    }
}

pub struct Workload {
    model: Oracle,
    cold: u64,
    next: u64,
    joint: Option<Command>,
    joint_receipt: Option<Receipt>,
    reversed: Option<View>,
    sibling: Option<View>,
    pins: [Option<View>; 3],
}

impl Workload {
    pub fn new() -> Self {
        Self {
            model: Oracle::new(),
            cold: 0,
            next: 8,
            joint: None,
            joint_receipt: None,
            reversed: None,
            sibling: None,
            pins: [None, None, None],
        }
    }
}

impl Default for Workload {
    fn default() -> Self {
        Self::new()
    }
}

fn micros(t: Instant) -> u64 {
    t.elapsed().as_micros().try_into().unwrap()
}

fn put(key: u8, time: i64, value: &str) -> Write {
    Write {
        key,
        time,
        edit: Edit::Put(value.into()),
    }
}

fn delete(key: u8) -> Write {
    Write {
        key,
        time: 35,
        edit: Edit::Delete("private".into()),
    }
}

fn update(writes: &[(u8, i64, &str)]) -> Action {
    Action::Update(
        writes
            .iter()
            .map(|&(key, time, text)| put(key, time, text))
            .collect(),
    )
}

fn red() -> Query {
    Query {
        select: Select::Latest,
        start: 0,
        end: 255,
        text: Some("red".into()),
    }
}

fn events(action: &Action) -> usize {
    match action {
        Action::Update(writes) => writes.len(),
        _ => 0,
    }
}

fn writes_of(action: &Action) -> &[Write] {
    match action {
        Action::Update(writes) => writes,
        _ => &[],
    }
}

fn submit(c: &mut impl Client, model: &mut Oracle, id: u64, base: View, action: Action) -> Receipt {
    let request = Request { id, base, action };
    let command = Command {
        actor: request.base.branch,
        request,
    };
    let receipt = c
        .commit(&command)
        .unwrap_or_else(|failure| panic!("commit {id}: {failure:?}"));
    assert_eq!(
        receipt.sequence,
        model.through() + 1,
        "commit {id} must extend the head"
    );
    assert_eq!(receipt.events as usize, events(&command.request.action));
    model.accept(receipt.sequence, &command.request);
    receipt
}
