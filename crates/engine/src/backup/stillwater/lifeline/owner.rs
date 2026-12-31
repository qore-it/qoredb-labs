use super::fixture::current_feed_digest;
use super::wire::{
    Ack, BaseBinding, Body, Decision, Entry, MAX_RECORDS, RECORDS_FILE, Refusal, SUFFIX_SCHEMA,
    TIP_FILE, TerminalBinding, TipFile, encode_entries, encode_entry, intent_digest, load_suffix,
    sha256_hex, tip_bytes,
};
use crate::{Cut, Error, Result, Store, TransactionOutcome, TransactionRequest, TransactionStatus};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub struct SuffixSink {
    pub dir: PathBuf,
    pub syncs: u64,
    pub record_writes: u64,
    pub tip_writes: u64,
}

impl SuffixSink {
    pub fn new(dir: &Path) -> Result<Self> {
        fs::create_dir(dir)?;
        sync_dir(
            dir.parent()
                .ok_or(Error::Invalid("missing suffix parent"))?,
        )?;
        Ok(Self {
            dir: dir.to_path_buf(),
            syncs: 1,
            record_writes: 0,
            tip_writes: 0,
        })
    }

    pub fn append(&mut self, entry: &Entry) -> Result<()> {
        let path = self.dir.join(RECORDS_FILE);
        let existed = path.exists();
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        if !existed {
            sync_dir(&self.dir)?;
            self.syncs += 1;
        }
        file.write_all(&encode_entry(entry))?;
        file.sync_all()?;
        self.syncs += 1;
        self.record_writes += 1;
        Ok(())
    }

    pub fn write_tip(&mut self, tip: &TipFile) -> Result<()> {
        let partial = self.dir.join("suffix.tip.partial");
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&partial)?;
        file.write_all(&tip_bytes(tip)?)?;
        file.sync_all()?;
        self.syncs += 1;
        drop(file);
        fs::rename(&partial, self.dir.join(TIP_FILE))?;
        sync_dir(&self.dir)?;
        self.syncs += 1;
        self.tip_writes += 1;
        Ok(())
    }
}

fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReplyResult {
    Decision(TransactionOutcome),
    Ack { consumer: String, acknowledged: u64 },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProtectedReply {
    pub index: u64,
    pub result: ReplyResult,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fault {
    None,
    BeforeCommit,
    AfterLocalCommitBeforeTail,
    AfterRecordBeforeTip,
    AfterProtectedPublicationBeforeReply,
    AfterReply,
    CaptureFailure,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stop {
    BeforeCommit,
    PostLocalPreTail,
    TailRecordedBeforeTip,
    UnprotectedBase,
    AfterProtectedPublicationBeforeReply,
    AfterReply,
    CaptureFailed,
    Capacity,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Attempt {
    pub index: u64,
    pub local_committed: bool,
    pub record_written: bool,
    pub tip_written: bool,
    pub reply: Option<ProtectedReply>,
    pub stop: Option<Stop>,
}

pub struct Gate {
    // Never append past a local decision of uncertain capture status.
    blocked: bool,
    pub sink: SuffixSink,
    pub entries: Vec<Entry>,
    pub base: Option<BaseBinding>,
    pub deferred: Vec<ProtectedReply>,
    pub blocked_replies: u64,
    pub released_replies: u64,
    pub capture_failures: u64,
    pub tip_checks: u64,
    pub tip_checked: bool,
    pub consumer: String,
}

impl Gate {
    pub fn new(dir: &Path, consumer: &str) -> Result<Self> {
        Ok(Self {
            sink: SuffixSink::new(dir)?,
            blocked: false,
            entries: Vec::new(),
            base: None,
            deferred: Vec::new(),
            blocked_replies: 0,
            released_replies: 0,
            capture_failures: 0,
            tip_checks: 0,
            tip_checked: false,
            consumer: consumer.into(),
        })
    }

    pub fn finalize_base(&mut self, store: &Store, base: BaseBinding) -> Result<()> {
        if self.blocked || self.base.is_some() {
            return Err(Error::NeedsRecovery);
        }
        self.blocked = true;
        self.base = Some(base);
        self.write_current_tip(store)?;
        self.blocked = false;
        Ok(())
    }

    fn refusal(error: Refusal) -> Error {
        Error::Storage(format!("lifeline suffix check failed: {error:?}"))
    }

    fn write_current_tip(&mut self, store: &Store) -> Result<()> {
        let base = self
            .base
            .clone()
            .ok_or(Error::Invalid("base image is not protected"))?;
        let info = store.info()?;
        let feed_sha256 = current_feed_digest(store);
        let acknowledged = store.subscriber(&self.consumer)?.status()?.acknowledged;
        let encoded = encode_entries(&self.entries);
        let tip = TipFile {
            schema: SUFFIX_SCHEMA.into(),
            base: base.clone(),
            terminal: TerminalBinding {
                record_count: self.entries.len(),
                encoded_bytes: encoded.len(),
                inventory_sha256: sha256_hex(&encoded),
                terminal_info: info,
                feed_sha256,
                consumer: self.consumer.clone(),
                consumer_acknowledged: acknowledged,
            },
        };
        self.sink.write_tip(&tip)?;
        let (_, loaded, loaded_tip) = load_suffix(&self.sink.dir, &base).map_err(Self::refusal)?;
        if loaded != self.entries || loaded_tip != tip {
            return Err(Error::Corrupt("checked suffix tip disagrees with staging"));
        }
        self.tip_checked = true;
        self.tip_checks += 1;
        Ok(())
    }

    fn finish(
        &mut self,
        store: &Store,
        index: u64,
        local_committed: bool,
        record_written: bool,
        result: ReplyResult,
        fault: Fault,
    ) -> Result<Attempt> {
        if record_written && fault == Fault::AfterRecordBeforeTip {
            return Ok(Attempt {
                index,
                local_committed,
                record_written: true,
                tip_written: false,
                reply: None,
                stop: Some(Stop::TailRecordedBeforeTip),
            });
        }
        let tip_written = if self.base.is_some() {
            self.write_current_tip(store)?;
            true
        } else {
            false
        };
        if fault == Fault::AfterProtectedPublicationBeforeReply {
            return Ok(Attempt {
                index,
                local_committed,
                record_written,
                tip_written,
                reply: None,
                stop: Some(Stop::AfterProtectedPublicationBeforeReply),
            });
        }
        self.blocked = false;
        let reply = ProtectedReply { index, result };
        if self.base.is_some() && self.tip_checked {
            self.released_replies += 1;
            Ok(Attempt {
                index,
                local_committed,
                record_written,
                tip_written,
                reply: Some(reply),
                stop: (fault == Fault::AfterReply).then_some(Stop::AfterReply),
            })
        } else {
            self.blocked_replies += 1;
            self.deferred.push(reply);
            Ok(Attempt {
                index,
                local_committed,
                record_written,
                tip_written,
                reply: None,
                stop: Some(Stop::UnprotectedBase),
            })
        }
    }

    pub fn decision(
        &mut self,
        store: &mut Store,
        base: Cut,
        request: TransactionRequest,
        fault: Fault,
    ) -> Result<Attempt> {
        if self.blocked {
            return Err(Error::NeedsRecovery);
        }
        let index = self.entries.len() as u64 + 1;
        if self.entries.len() >= MAX_RECORDS {
            return Ok(Attempt {
                index,
                local_committed: false,
                record_written: false,
                tip_written: false,
                reply: None,
                stop: Some(Stop::Capacity),
            });
        }
        if fault == Fault::BeforeCommit {
            return Ok(Attempt {
                index,
                local_committed: false,
                record_written: false,
                tip_written: false,
                reply: None,
                stop: Some(Stop::BeforeCommit),
            });
        }
        self.blocked = true;
        let outcome = store.transact(base, &request)?;
        let local_committed = outcome.status == TransactionStatus::Committed;
        if fault == Fault::AfterLocalCommitBeforeTail {
            return Ok(Attempt {
                index,
                local_committed,
                record_written: false,
                tip_written: false,
                reply: None,
                stop: Some(Stop::PostLocalPreTail),
            });
        }
        let entry = Entry {
            index,
            store_id: outcome.store_id,
            body: Body::Decision(Decision {
                base,
                intent: intent_digest(base, &request),
                request,
                outcome: outcome.clone(),
            }),
        };
        if fault == Fault::CaptureFailure {
            return match self.sink.append(&entry) {
                Ok(()) => Err(Error::Storage(
                    "capture failure injection unexpectedly succeeded".into(),
                )),
                Err(_) => {
                    self.capture_failures += 1;
                    Ok(Attempt {
                        index,
                        local_committed,
                        record_written: false,
                        tip_written: false,
                        reply: None,
                        stop: Some(Stop::CaptureFailed),
                    })
                }
            };
        }
        self.sink.append(&entry)?;
        self.entries.push(entry);
        self.finish(
            store,
            index,
            local_committed,
            true,
            ReplyResult::Decision(outcome),
            fault,
        )
    }

    pub fn ack(
        &mut self,
        store: &mut Store,
        token: &str,
        consumer: &str,
        through: u64,
        fault: Fault,
    ) -> Result<Attempt> {
        if self.blocked {
            return Err(Error::NeedsRecovery);
        }
        let index = self.entries.len() as u64 + 1;
        if self.entries.len() >= MAX_RECORDS {
            return Ok(Attempt {
                index,
                local_committed: false,
                record_written: false,
                tip_written: false,
                reply: None,
                stop: Some(Stop::Capacity),
            });
        }
        if fault == Fault::BeforeCommit {
            return Ok(Attempt {
                index,
                local_committed: false,
                record_written: false,
                tip_written: false,
                reply: None,
                stop: Some(Stop::BeforeCommit),
            });
        }
        self.blocked = true;
        let status = store.subscriber(consumer)?.ack(token)?;
        if fault == Fault::AfterLocalCommitBeforeTail {
            return Ok(Attempt {
                index,
                local_committed: true,
                record_written: false,
                tip_written: false,
                reply: None,
                stop: Some(Stop::PostLocalPreTail),
            });
        }
        let entry = Entry {
            index,
            store_id: status.store_id,
            body: Body::Ack(Ack {
                consumer: consumer.into(),
                through,
                token: token.into(),
                acknowledged: status.acknowledged,
            }),
        };
        if fault == Fault::CaptureFailure {
            return match self.sink.append(&entry) {
                Ok(()) => Err(Error::Storage(
                    "capture failure injection unexpectedly succeeded".into(),
                )),
                Err(_) => {
                    self.capture_failures += 1;
                    Ok(Attempt {
                        index,
                        local_committed: true,
                        record_written: false,
                        tip_written: false,
                        reply: None,
                        stop: Some(Stop::CaptureFailed),
                    })
                }
            };
        }
        self.sink.append(&entry)?;
        self.entries.push(entry);
        self.finish(
            store,
            index,
            true,
            true,
            ReplyResult::Ack {
                consumer: consumer.into(),
                acknowledged: status.acknowledged,
            },
            fault,
        )
    }

    pub fn release_deferred(&mut self) -> std::result::Result<Vec<ProtectedReply>, Stop> {
        if self.blocked || self.base.is_none() || !self.tip_checked {
            return Err(Stop::UnprotectedBase);
        }
        let replies = std::mem::take(&mut self.deferred);
        self.released_replies += replies.len() as u64;
        Ok(replies)
    }
}
