//! Materialize a selected image. The caller never gets the construction map.
use super::*;
use bank::{Builder, Pointer};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Write};

pub(super) const BANKS: usize = 4;

// Random StoreId bytes must not change the packet-size comparison.
struct Fixed;
impl serde_json::ser::Formatter for Fixed {
    fn write_u8<W: Write + ?Sized>(&mut self, writer: &mut W, value: u8) -> io::Result<()> {
        write!(writer, "{value:3}")
    }
}

pub(super) fn encode(value: &impl Serialize) -> Vec<u8> {
    let mut output = Vec::new();
    value
        .serialize(&mut serde_json::Serializer::with_formatter(
            &mut output,
            Fixed,
        ))
        .unwrap();
    output
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub(super) enum Address {
    Version(bool, String, u64),
    Request(bool, String),
    Receipt(bool, String),
    Position(bool, u64),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Entry(pub Vec<Pointer>);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Event {
    pub request: String,
    pub order: qoredb::BranchOrder,
    pub count: usize,
    pub value: BranchVersion,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Decision {
    pub intent: String,
    pub guards: Vec<Condition>,
    pub outcome: TransactionOutcome,
    pub order: Option<qoredb::BranchOrder>,
}

impl Decision {
    fn bind(cut: &BranchCut, base: u64, request: &TransactionRequest) -> String {
        sha256_hex(&encode(&(
            cut.store_id,
            &cut.branch,
            cut.branch_id,
            base,
            request,
        )))
    }

    pub fn retry(
        &self,
        base: &BranchCut,
        request: &TransactionRequest,
    ) -> Result<&TransactionOutcome, String> {
        if self.outcome.base != Some(base.sequence)
            || self.guards != request.conditions
            || Self::bind(base, base.sequence, request) != self.intent
        {
            return Err("request conflict".into());
        }
        Ok(&self.outcome)
    }
}

// A deterministic small partition function, not a claim about workload balance.
pub(super) fn home(key: &str) -> usize {
    usize::from_str_radix(&sha256_hex(key.as_bytes())[..8], 16).unwrap() % BANKS
}

#[derive(Clone, Copy, Serialize)]
pub(super) struct Grid {
    pub rows: usize,
    pub columns: usize,
}

impl Grid {
    pub fn bank(self, request: &str, entity: &str) -> usize {
        home(request) / self.columns * self.columns + home(entity) % self.columns
    }
}

#[derive(Clone, Serialize)]
pub(super) struct Selection {
    pub main: BranchCut,
    pub side: Option<BranchCut>,
    pub fork: u64,
    pub generation: u64,
    pub grid: Grid,
    pub slots: Vec<usize>,
    pub roots: Vec<Pointer>,
}

#[derive(Default, Serialize)]
pub(super) struct Construction {
    pub logical_bytes: usize,
    pub event_bytes: usize,
    pub decision_bytes: usize,
    pub events: usize,
    pub decisions: usize,
    pub directory_entries: usize,
    pub file_bytes: Vec<u64>,
    pub root_slots_bytes: usize,
    pub selection_bytes: usize,
    pub bank_updates: usize,
    pub most_banks: usize,
    pub event_fragments: usize,
}

pub(super) struct Image {
    dir: tempfile::TempDir,
    pub files: Vec<Option<File>>,
    pub selected: Selection,
    pub work: Construction,
}

struct Writer {
    file: Builder,
    rows: BTreeMap<Address, Entry>,
}

impl Writer {
    fn add(&mut self, key: Address, pointer: &Pointer) {
        self.rows
            .entry(key)
            .or_insert_with(|| Entry(vec![]))
            .0
            .push(pointer.clone());
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Snapshot {
    BeforeFork,
    BeforeLastReceipt,
    Complete,
}

impl Image {
    pub fn build(h: &History, rows: usize, snapshot: Snapshot) -> Self {
        assert!(matches!(rows, 1 | 2 | 4));
        let grid = Grid {
            rows,
            columns: BANKS / rows,
        };
        let dir = tempfile::tempdir().unwrap();
        let mut writers: Vec<_> = (0..BANKS)
            .map(|i| Writer {
                file: Builder::create(&dir.path().join(i.to_string())),
                rows: BTreeMap::new(),
            })
            .collect();
        let mut work = Construction::default();
        let mut main = h.main.clone();
        let prefix = snapshot == Snapshot::BeforeFork;
        if prefix {
            main.sequence = history::FORK - 1;
        }
        let side = (!prefix).then(|| h.side.clone());
        let main_count = h.main_items.len() - usize::from(snapshot == Snapshot::BeforeLastReceipt);
        for (private, cut, items, feed) in [
            (
                false,
                Some(&main),
                &h.main_items[..main_count],
                &h.main_feed,
            ),
            (true, side.as_ref(), &h.side_items, &h.side_feed),
        ] {
            let Some(cut) = cut else { continue };
            let mut position = feed.iter();
            for item in items {
                if prefix && item.outcome.checked_through >= cut.sequence {
                    break;
                }
                let id = &item.id;
                assert_eq!(item.outcome.request_id, *id);
                assert_eq!(item.outcome.base, Some(item.base));
                let decision = encode(&Decision {
                    intent: Decision::bind(cut, item.base, &item.request),
                    guards: item.request.conditions.clone(),
                    outcome: item.outcome.clone(),
                    order: item.order,
                });
                let bank = home(id);
                let writer = &mut writers[bank];
                let pointer = writer.file.body(&decision);
                writer.add(Address::Receipt(private, id.clone()), &pointer);
                work.decision_bytes += decision.len();
                work.decisions += 1;
                let mut touched = BTreeSet::new();
                if let Some(seq) = item.outcome.sequence {
                    let tx = position.next().unwrap();
                    assert_eq!(tx.sequence, seq);
                    assert_eq!(tx.request_id, *id);
                    assert_eq!(tx.origin_id, cut.branch_id);
                    assert_eq!(tx.events.len(), usize::from(item.outcome.events));
                    for value in &tx.events {
                        let key = &value.version.entity;
                        let site = grid.bank(id, key);
                        touched.insert(site);
                        let writer = &mut writers[site];
                        let bytes = encode(&Event {
                            request: id.clone(),
                            order: tx.order,
                            count: tx.events.len(),
                            value: value.clone(),
                        });
                        let body = writer.file.body(&bytes);
                        writer.add(Address::Version(private, key.clone(), seq), &body);
                        writer.add(Address::Request(private, id.clone()), &body);
                        writer.add(Address::Position(private, seq), &body);
                        work.events += 1;
                        work.event_bytes += bytes.len();
                        work.logical_bytes += value.version.operation.payload().map_or(0, str::len);
                    }
                }
                work.event_fragments += touched.len();
                touched.insert(bank);
                work.bank_updates += touched.len();
                work.most_banks = work.most_banks.max(touched.len());
            }
            assert!(
                position
                    .next()
                    .is_none_or(|tx| tx.sequence == cut.sequence + 1 && prefix)
            );
        }
        let mut roots = vec![];
        let mut files = vec![];
        for (i, writer) in writers.into_iter().enumerate() {
            work.directory_entries += writer.rows.len();
            roots.push(writer.file.finish(writer.rows));
            let file = File::open(dir.path().join(i.to_string())).unwrap();
            work.file_bytes.push(file.metadata().unwrap().len());
            files.push(Some(file));
        }
        let selected = Selection {
            main,
            side,
            fork: history::FORK,
            generation: if prefix { 1 } else { 2 },
            grid,
            slots: (0..BANKS).collect(),
            roots,
        };
        work.root_slots_bytes = encode(&(&selected.slots, &selected.roots)).len();
        work.selection_bytes = encode(&selected).len();
        Self {
            dir,
            files,
            selected,
            work,
        }
    }

    // Relocate all banks, and invalidate even byte-identical routes.
    pub fn relocate(&mut self) -> u64 {
        let next = tempfile::tempdir().unwrap();
        let mut files: Vec<_> = (0..BANKS).map(|_| None).collect();
        let mut bytes = 0;
        for slot in &mut self.selected.slots {
            let previous = self.dir.path().join(slot.to_string());
            *slot = (*slot + 1) % BANKS;
            let path = next.path().join(slot.to_string());
            bytes += fs::copy(previous, &path).unwrap();
            let file = File::open(path).unwrap();
            file.sync_all().unwrap();
            files[*slot] = Some(file);
        }
        self.files = files;
        self.dir = next;
        self.selected.generation += 1;
        bytes
    }
}
