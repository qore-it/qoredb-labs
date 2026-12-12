use std::cell::Cell;
use std::time::Instant;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
pub(crate) struct PhaseTime {
    pub calls: u64,
    pub ns: u64,
}

impl PhaseTime {
    fn unused(&self) -> bool {
        self.calls == 0 && self.ns == 0
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
pub(crate) struct AckPhases {
    pub payload: PhaseTime,
    pub catalog_commit: PhaseTime,
    pub redo_encoding: PhaseTime,
    pub journal: PhaseTime,
    pub root: PhaseTime,
    pub payload_file_sync: PhaseTime,
    pub payload_dir_sync: PhaseTime,
    pub journal_file_sync: PhaseTime,
    pub journal_dir_sync: PhaseTime,
    pub root_file_sync: PhaseTime,
    pub root_dir_sync: PhaseTime,
    #[serde(default, skip_serializing_if = "PhaseTime::unused")]
    pub fused_publication: PhaseTime,
    #[serde(default, skip_serializing_if = "PhaseTime::unused")]
    pub fused_file_sync: PhaseTime,
    #[serde(default, skip_serializing_if = "PhaseTime::unused")]
    pub fused_payload_copy: PhaseTime,
}

#[derive(Clone, Copy)]
pub(crate) enum Phase {
    Payload,
    CatalogCommit,
    RedoEncoding,
    Journal,
    Root,
    PayloadFileSync,
    PayloadDirSync,
    JournalFileSync,
    JournalDirSync,
    RootFileSync,
    RootDirSync,
    FusedPublication,
    FusedFileSync,
    FusedPayloadCopy,
}

thread_local! {
    static ACTIVE: Cell<Option<AckPhases>> = const { Cell::new(None) };
}

pub(crate) fn begin() {
    ACTIVE.with(|active| {
        assert!(active.get().is_none(), "overlapping ACK probes");
        active.set(Some(AckPhases::default()));
    });
}

pub(crate) fn finish() -> AckPhases {
    ACTIVE.take().expect("no active ACK probe")
}

pub(crate) struct Span {
    phase: Phase,
    started: Option<Instant>,
}

impl Span {
    pub(crate) fn new(phase: Phase) -> Self {
        let started = ACTIVE.get().is_some().then(Instant::now);
        Self { phase, started }
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        let Some(started) = self.started else { return };
        let ns = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        ACTIVE.with(|active| {
            let mut phases = active.get().expect("ACK probe ended before its span");
            let value = match self.phase {
                Phase::Payload => &mut phases.payload,
                Phase::CatalogCommit => &mut phases.catalog_commit,
                Phase::RedoEncoding => &mut phases.redo_encoding,
                Phase::Journal => &mut phases.journal,
                Phase::Root => &mut phases.root,
                Phase::PayloadFileSync => &mut phases.payload_file_sync,
                Phase::PayloadDirSync => &mut phases.payload_dir_sync,
                Phase::JournalFileSync => &mut phases.journal_file_sync,
                Phase::JournalDirSync => &mut phases.journal_dir_sync,
                Phase::RootFileSync => &mut phases.root_file_sync,
                Phase::RootDirSync => &mut phases.root_dir_sync,
                Phase::FusedPublication => &mut phases.fused_publication,
                Phase::FusedFileSync => &mut phases.fused_file_sync,
                Phase::FusedPayloadCopy => &mut phases.fused_payload_copy,
            };
            value.calls = value.calls.saturating_add(1);
            value.ns = value.ns.saturating_add(ns);
            active.set(Some(phases));
        });
    }
}

#[test]
fn probe_counts_only_scoped_calls() {
    let outside = Span::new(Phase::Root);
    begin();
    {
        let _payload = Span::new(Phase::Payload);
        drop(Span::new(Phase::PayloadFileSync));
        drop(Span::new(Phase::PayloadFileSync));
    }
    drop(outside);
    let measured = finish();
    assert_eq!(measured.payload.calls, 1);
    assert_eq!(measured.payload_file_sync.calls, 2);
    assert!(measured.payload_file_sync.ns <= measured.payload.ns);
    assert_eq!(measured.root.calls, 0);
    begin();
    assert_eq!(finish().payload.calls, 0);
}
