//! Checked path acquisition, bounded physical handles, releases and logical reads.

use super::codec::Ordinal;
use super::format::{Format, Record};
use super::ops::locate_leaf;
use super::pages::{decode_leased_unit, read_leased_page, read_unit_for_entry};
use super::schema::{DOMAIN, MAX_ACQUIRE_RESTARTS, MAX_LIVE_BORROWS, Pin, Refusal, Token, locate};
use super::state::{LeaseRecord, LeasedPage};
use super::store::{RetireOutcome, Store, UnselectedOutcome, UpdateOutcome};
use super::tree::{Node, NodeAddr, PageKind, PageRef};
use std::collections::BTreeMap;

pub struct Acquired {
    pub handle: u64,
    pub revision: u64,
    pub target_segment: u128,
    pub pages: u64,
    pub attempts: u32,
    pub interleaved_update: Option<(UpdateOutcome, RetireOutcome, UnselectedOutcome)>,
}

pub struct ReleaseOutcome {
    pub existed: bool,
    pub pages_released: u64,
    pub was_abandoned: bool,
}

pub struct InterleaveUpdate {
    pub segment: Ordinal,
    pub format: Format,
    pub path: String,
    pub records: Vec<Record>,
}

impl Store {
    pub fn full_update(
        &mut self,
        segment: Ordinal,
        format: Format,
        path: &str,
        records: &[Record],
    ) -> Result<(UpdateOutcome, RetireOutcome, UnselectedOutcome), Refusal> {
        let staged = self.stage_update(segment, format, path, records)?;
        let update = self.select_update(staged)?;
        let retire = self.retire_due()?;
        let unselected = self.collect_unselected()?;
        Ok((update, retire, unselected))
    }

    pub fn acquire_path(&mut self, segment: Ordinal, label: &str) -> Result<Acquired, Refusal> {
        self.acquire_path_inner(segment, label, None)
    }

    pub fn acquire_path_interleaved(
        &mut self,
        segment: Ordinal,
        label: &str,
        update: InterleaveUpdate,
    ) -> Result<Acquired, Refusal> {
        self.acquire_path_inner(segment, label, Some(update))
    }

    fn acquire_path_inner(
        &mut self,
        segment: Ordinal,
        label: &str,
        mut interleave: Option<InterleaveUpdate>,
    ) -> Result<Acquired, Refusal> {
        if self.state.leases_len() >= MAX_LIVE_BORROWS {
            self.work.budget_refusals += 1;
            self.work.budget_full_observed += 1;
            return Err(Refusal::BorrowBudgetFull);
        }
        let mut interleaved_update = None;
        for attempt in 1..=MAX_ACQUIRE_RESTARTS {
            self.work.acquisition_attempts += 1;
            let selector = self.state.root.clone();
            selector.validate(DOMAIN)?;
            let (entry, pages) =
                locate_leaf(&self.root, DOMAIN, &selector, segment, &mut self.work)?;
            let _ = read_unit_for_entry(&self.root, DOMAIN, &entry, &mut self.work)?;
            if self.state.root != selector {
                self.work.acquisition_restarts += 1;
                continue;
            }
            if let Some(spec) = interleave.take() {
                interleaved_update =
                    Some(self.full_update(spec.segment, spec.format, &spec.path, &spec.records)?);
                if self.state.root != selector {
                    self.work.acquisition_restarts += 1;
                    continue;
                }
            }
            let mut leased = BTreeMap::new();
            for page in pages {
                leased.insert(
                    page.path,
                    LeasedPage {
                        digest: page.digest,
                        bytes: page.bytes,
                        kind: page.kind,
                    },
                );
            }
            let page_count = leased.len() as u64;
            let id = self.state.next_lease;
            self.state.next_lease = id.checked_add(1).ok_or(Refusal::Overflow)?;
            for path in leased.keys() {
                self.lease_refs.entry(path.clone()).or_default().insert(id);
            }
            self.state.leases.insert(
                id,
                LeaseRecord {
                    revision: selector.revision,
                    target_segment: segment.0,
                    pages: leased,
                    abandoned: false,
                    label: label.to_owned(),
                },
            );
            self.save()?;
            self.work.acquisitions += 1;
            self.work.leases_issued += 1;
            self.work.lease_pages += page_count;
            return Ok(Acquired {
                handle: id,
                revision: selector.revision,
                target_segment: segment.0,
                pages: page_count,
                attempts: attempt,
                interleaved_update,
            });
        }
        self.work.stale_selection_refusals += 1;
        Err(Refusal::StaleSelection)
    }

    pub fn release(&mut self, handle: u64) -> Result<ReleaseOutcome, Refusal> {
        if handle == 0 || handle >= self.state.next_lease {
            return Err(Refusal::UnknownLease(handle));
        }
        let Some(lease) = self.state.leases.remove(&handle) else {
            self.work.duplicate_releases += 1;
            return Ok(ReleaseOutcome {
                existed: false,
                pages_released: 0,
                was_abandoned: false,
            });
        };
        let pages_released = lease.pages.len() as u64;
        for path in lease.pages.keys() {
            let empty = {
                let Some(ids) = self.lease_refs.get_mut(path) else {
                    continue;
                };
                ids.remove(&handle);
                ids.is_empty()
            };
            if empty {
                self.lease_refs.remove(path);
            }
        }
        self.work.releases += 1;
        self.save()?;
        Ok(ReleaseOutcome {
            existed: true,
            pages_released,
            was_abandoned: lease.abandoned,
        })
    }

    fn lease_or_unknown(&self, handle: u64) -> Result<LeaseRecord, Refusal> {
        self.state
            .leases
            .get(&handle)
            .cloned()
            .ok_or(Refusal::UnknownLease(handle))
    }

    pub fn read_handle_record(&mut self, handle: u64, seq: Ordinal) -> Result<Record, Refusal> {
        let lease = self.lease_or_unknown(handle)?;
        let (segment, slot) = locate(seq);
        if segment.0 != lease.target_segment {
            self.work.unleased_refusals += 1;
            return Err(Refusal::UnleasedEdge(format!("segment-{}", segment.0)));
        }
        let mut unit_page = None;
        for (path, page) in &lease.pages {
            if page.kind == PageKind::Unit {
                if unit_page.is_some() {
                    return Err(Refusal::WrongNode);
                }
                unit_page = Some(PageRef {
                    path: path.clone(),
                    digest: page.digest,
                    bytes: page.bytes,
                    kind: page.kind,
                });
            }
        }
        let page =
            unit_page.ok_or_else(|| Refusal::MissingLeasePage(format!("unit-{}", segment.0)))?;
        let bytes = read_leased_page(&self.root, &page, &mut self.work)?;
        let records = decode_leased_unit(&bytes, DOMAIN, segment, &mut self.work)?;
        let index = usize::try_from(slot).map_err(|_| Refusal::Overflow)?;
        let record = records.get(index).ok_or(Refusal::Gap)?.clone();
        if record.seq != seq {
            return Err(Refusal::BadOrder);
        }
        let keys: Vec<String> = record.members.iter().map(|m| m.key.clone()).collect();
        if let Err(error) = self.state.policy.check_record(record.seq, &keys) {
            self.work.policy_denials += 1;
            return Err(error);
        }
        Ok(record)
    }

    pub fn read_handle_node(&mut self, handle: u64, addr: &NodeAddr) -> Result<Node, Refusal> {
        let lease = self.lease_or_unknown(handle)?;
        let Some(page) = lease.pages.get(&addr.path) else {
            self.work.unleased_refusals += 1;
            return Err(Refusal::UnleasedEdge(addr.path.clone()));
        };
        if page.kind != PageKind::Node || page.digest != addr.digest || page.bytes != addr.bytes {
            return Err(Refusal::DigestMismatch);
        }
        let page_ref = PageRef {
            path: addr.path.clone(),
            digest: addr.digest,
            bytes: addr.bytes,
            kind: PageKind::Node,
        };
        let bytes = read_leased_page(&self.root, &page_ref, &mut self.work)?;
        let node = Node::decode(&bytes)?;
        node.validate(DOMAIN, addr.level, addr.prefix)?;
        Ok(node)
    }

    fn current_segment_records(&mut self, segment: Ordinal) -> Result<Vec<Record>, Refusal> {
        let selector = self.state.root.clone();
        selector.validate(DOMAIN)?;
        let (entry, _) = locate_leaf(&self.root, DOMAIN, &selector, segment, &mut self.work)?;
        let records = read_unit_for_entry(&self.root, DOMAIN, &entry, &mut self.work)?;
        if self.state.root != selector {
            self.work.stale_selection_refusals += 1;
            return Err(Refusal::StaleSelection);
        }
        Ok(records)
    }

    fn check_policy(&mut self, record: &Record) -> Result<(), Refusal> {
        let keys: Vec<String> = record.members.iter().map(|m| m.key.clone()).collect();
        if let Err(error) = self.state.policy.check_record(record.seq, &keys) {
            self.work.policy_denials += 1;
            return Err(error);
        }
        Ok(())
    }

    pub fn view_through(&mut self, pin: &Pin) -> Result<BTreeMap<String, String>, Refusal> {
        pin.references(DOMAIN, self.state.root.head())?;
        let mut state = BTreeMap::new();
        let mut at = Ordinal::ZERO;
        let mut segments_read = 0u64;
        while at < pin.through {
            let (segment, slot) = locate(at);
            let records = self.current_segment_records(segment)?;
            segments_read += 1;
            let start = usize::try_from(slot).map_err(|_| Refusal::Overflow)?;
            let mut used = false;
            for record in records.iter().skip(start) {
                if at >= pin.through {
                    break;
                }
                self.check_policy(record)?;
                for member in &record.members {
                    state.insert(member.key.clone(), member.value.clone());
                }
                at = at.checked_add(1).ok_or(Refusal::Overflow)?;
                used = true;
            }
            if !used && at < pin.through {
                return Err(Refusal::Gap);
            }
        }
        self.work.logical_views += 1;
        self.work.logical_segments_read += segments_read;
        Ok(state)
    }

    pub fn resume_transaction(&mut self, token: &Token) -> Result<(Vec<Record>, Token), Refusal> {
        if token.domain != DOMAIN {
            self.work.foreign_token_refusals += 1;
            return Err(Refusal::ForeignToken);
        }
        let head = self.state.root.head();
        if token.next_seq > head {
            self.work.stale_token_refusals += 1;
            return Err(Refusal::StaleToken);
        }
        if token.next_seq == head {
            self.work.caught_up_tokens += 1;
            return Ok((Vec::new(), token.clone()));
        }
        let (segment, slot) = locate(token.next_seq);
        let records = self.current_segment_records(segment)?;
        let index = usize::try_from(slot).map_err(|_| Refusal::Overflow)?;
        let record = records.get(index).cloned().ok_or(Refusal::Gap)?;
        if record.seq != token.next_seq {
            return Err(Refusal::BadOrder);
        }
        // One returned Record is one whole multi-member transaction. A failed
        // policy check refuses the whole release, never a partial member set.
        self.check_policy(&record)?;
        let at = token.next_seq.checked_add(1).ok_or(Refusal::Overflow)?;
        if at > head {
            return Err(Refusal::BeyondHead);
        }
        self.work.logical_segments_read += 1;
        self.work.cursor_resumes += 1;
        self.work.cursor_records += 1;
        Ok((
            vec![record],
            Token {
                domain: token.domain.clone(),
                next_seq: at,
            },
        ))
    }
}
