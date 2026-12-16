use super::protocol::{
    Envelope, Fault, MAX_REQUEST, MAX_RESPONSE, PreparedTransaction, Request, VERSION,
};
use super::transport;
use crate::{
    BranchAudit, BranchCut, BranchInfo, BranchList, BranchOutcome, BranchPage, BranchSearchPage,
    BranchTransaction, BranchVersion, CommitRequest, Condition, Cut, Delivery, Mutation,
    PageLimits, RangePage, RangeQuery, Receipt, SearchOptions, Selector, StoreId, StoreInfo,
    SubscriptionStatus, TransactionOutcome, TransactionRequest, Version,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::fmt;
use std::io;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum ClientError {
    Connect(io::Error),
    Invalid(&'static str),
    Remote(Fault),
    /// The server might have committed. Reconnect to the same store and look up the ID.
    LostReply(String),
}

pub type ClientResult<T> = std::result::Result<T, ClientError>;

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(e) => write!(f, "connection failed: {e}"),
            Self::Invalid(reason) => f.write_str(reason),
            Self::Remote(fault) => write!(f, "{}: {}", fault.code, fault.message),
            Self::LostReply(e) => write!(
                f,
                "reply lost; check the original request ID before retrying: {e}"
            ),
        }
    }
}
impl std::error::Error for ClientError {}

/// One persistent, ordered connection. Open a separate client for each concurrent caller.
#[derive(Debug)]
pub struct Client {
    socket: Option<UnixStream>,
    store_id: StoreId,
    timeout: Duration,
}

impl Client {
    pub fn connect(path: impl AsRef<Path>) -> ClientResult<Self> {
        Self::connect_with_timeout(path, Duration::from_secs(90))
    }

    pub fn connect_with_timeout(path: impl AsRef<Path>, timeout: Duration) -> ClientResult<Self> {
        if timeout.is_zero() || timeout > Duration::from_secs(600) {
            return Err(ClientError::Invalid(
                "timeout must be positive and at most 600 seconds",
            ));
        }
        let socket = transport::connect(path.as_ref()).map_err(ClientError::Connect)?;
        let mut client = Self {
            socket: Some(socket),
            store_id: StoreId([0; 16]),
            timeout,
        };
        client.store_id = client.info()?.store_id;
        Ok(client)
    }

    pub fn reconnect(&self, path: impl AsRef<Path>) -> ClientResult<Self> {
        let new = Self::connect_with_timeout(path, self.timeout)?;
        if new.store_id != self.store_id {
            return Err(ClientError::Invalid("socket now serves a different store"));
        }
        Ok(new)
    }

    pub fn store_id(&self) -> StoreId {
        self.store_id
    }

    /// One request, never automatically retried. A framing or I/O failure discards the connection.
    pub fn request(&mut self, request: Request) -> ClientResult<Value> {
        // An unsent, oversized transaction step must not leave earlier staged writes committable.
        let socket = self
            .socket
            .take()
            .ok_or(ClientError::Invalid("connection closed; reconnect first"))?;
        let data = serde_json::to_vec(&Envelope {
            v: VERSION,
            request,
        })
        .map_err(|_| ClientError::Invalid("cannot encode service request"))?;
        if data.len() > MAX_REQUEST {
            return Err(ClientError::Invalid("service request exceeds 9 MiB"));
        }
        let deadline = Instant::now() + self.timeout;
        let received = transport::send(&socket, &data, deadline)
            .and_then(|()| transport::receive(&socket, MAX_RESPONSE, deadline))
            .map_err(|e| ClientError::LostReply(e.to_string()))?;
        let mut response = serde_json::from_slice::<serde_json::Map<String, Value>>(&received)
            .map_err(|e| ClientError::LostReply(e.to_string()))?;
        if response.len() != 2 || response.remove("v") != Some(Value::from(VERSION)) {
            return Err(ClientError::LostReply("invalid service envelope".into()));
        }
        if let Some(result) = response.remove("result") {
            self.socket = Some(socket);
            return Ok(result);
        }
        let error = response
            .remove("error")
            .and_then(|v| serde_json::from_value::<Fault>(v).ok())
            .ok_or_else(|| ClientError::LostReply("invalid service response".into()))?;
        if error.code != "busy" && error.code != "protocol" {
            self.socket = Some(socket);
        }
        Err(ClientError::Remote(error))
    }

    fn call<T: DeserializeOwned>(&mut self, request: Request) -> ClientResult<T> {
        let value = self.request(request)?;
        serde_json::from_value(value).map_err(|e| {
            self.socket = None;
            ClientError::LostReply(e.to_string())
        })
    }

    pub fn info(&mut self) -> ClientResult<StoreInfo> {
        self.call(Request::Info {})
    }
    /// Main index coverage and maintenance work since server start.
    pub fn maintenance(&mut self) -> ClientResult<super::MaintenanceStatus> {
        self.call(Request::Maintenance {})
    }
    /// Durable range placement and work completed by this server.
    pub fn partitions(&mut self) -> ClientResult<super::PartitionStatus> {
        self.call(Request::Partitions {})
    }
    /// External routing and movement completed since this service started.
    pub fn tier(&mut self) -> ClientResult<super::TierStatus> {
        self.call(Request::Tier {})
    }
    pub fn tier_reads(&mut self) -> ClientResult<super::TierReadStatus> {
        self.call(Request::TierReads {})
    }
    pub fn tier_proofs(&mut self) -> ClientResult<super::TierProofStatus> {
        self.call(Request::TierProofs {})
    }
    pub fn tier_cache(&mut self) -> ClientResult<super::TierCacheStatus> {
        self.call(Request::TierCache {})
    }
    pub fn tier_mirror(&mut self) -> ClientResult<super::TierMirrorStatus> {
        self.call(Request::TierMirror {})
    }
    pub fn tier_pool(&mut self) -> ClientResult<super::TierPoolStatus> {
        self.call(Request::TierPool {})
    }
    pub fn tier_code(&mut self) -> ClientResult<super::TierCodeStatus> {
        self.call(Request::TierCode {})
    }
    pub fn code_placement(&mut self) -> ClientResult<super::CodePlacementStatus> {
        self.call(Request::CodePlacement {})
    }
    pub fn code_window(&mut self) -> ClientResult<super::CodeWindowStatus> {
        self.call(Request::CodeWindow {})
    }
    pub fn code_extents(&mut self) -> ClientResult<super::CodeExtentStatus> {
        self.call(Request::CodeExtents {})
    }
    pub fn code_workers(&mut self) -> ClientResult<super::CodeWorkerStatus> {
        self.call(Request::CodeWorkers {})
    }
    pub fn code_scrub(&mut self) -> ClientResult<super::CodeScrubStatus> {
        self.call(Request::CodeScrub {})
    }

    /// Admit a returned pair to the pending scrub only, not foreground routing.
    pub fn code_scrub_return(&mut self, group: u8) -> ClientResult<bool> {
        self.call(Request::CodeScrubReturn { group })
    }
    /// Check a fixed catalog prefix. Start at zero and follow `next` on this connection.
    pub fn code_replay(
        &mut self,
        after: u64,
        ranges: usize,
    ) -> ClientResult<super::CodeReplayPage> {
        self.call(Request::CodeReplay { after, ranges })
    }
    pub fn compaction(&mut self) -> ClientResult<super::CompactionStatus> {
        self.call(Request::Compaction {})
    }
    pub fn packing(&mut self) -> ClientResult<super::PackingStatus> {
        self.call(Request::Packing {})
    }
    pub fn packing_plan(&mut self) -> ClientResult<super::PackingPlanStatus> {
        self.call(Request::PackingPlan {})
    }
    /// Completed unconditional main submissions since this server started.
    pub fn commit_stats(&mut self) -> ClientResult<super::CommitStats> {
        self.call(Request::CommitStats {})
    }
    pub fn pin(&mut self, branch: &str, at: Option<u64>) -> ClientResult<BranchCut> {
        self.call(Request::Pin {
            branch: branch.into(),
            at,
        })
    }
    pub fn commit(&mut self, request: &CommitRequest) -> ClientResult<Receipt> {
        self.call(Request::Commit {
            request: request.clone(),
        })
    }
    pub fn transact(
        &mut self,
        base: Cut,
        request: &TransactionRequest,
    ) -> ClientResult<TransactionOutcome> {
        self.call(Request::Transact {
            base,
            request: request.clone(),
        })
    }
    pub fn outcome(&mut self, id: &str) -> ClientResult<Option<TransactionOutcome>> {
        self.call(Request::Outcome { id: id.into() })
    }
    pub fn branch_transact(
        &mut self,
        base: &BranchCut,
        request: &TransactionRequest,
    ) -> ClientResult<BranchOutcome> {
        self.call(Request::BranchTransact {
            base: base.clone(),
            request: request.clone(),
        })
    }
    pub fn branch_outcome(
        &mut self,
        branch: &str,
        id: &str,
    ) -> ClientResult<Option<BranchOutcome>> {
        self.call(Request::BranchOutcome {
            branch: branch.into(),
            id: id.into(),
        })
    }
    pub fn fork(&mut self, name: &str, base: &BranchCut) -> ClientResult<BranchInfo> {
        self.call(Request::Fork {
            name: name.into(),
            base: base.clone(),
        })
    }
    pub fn branches(&mut self, after: Option<&str>, rows: usize) -> ClientResult<BranchList> {
        self.call(Request::Branches {
            after: after.map(str::to_owned),
            rows,
        })
    }
    pub fn point(
        &mut self,
        cut: &BranchCut,
        entity: &str,
        selector: Selector,
    ) -> ClientResult<Option<BranchVersion>> {
        self.call(Request::Point {
            cut: cut.clone(),
            entity: entity.into(),
            selector,
        })
    }
    pub fn range(
        &mut self,
        cut: &BranchCut,
        query: &RangeQuery,
        cursor: Option<&str>,
        limits: PageLimits,
    ) -> ClientResult<RangePage> {
        self.call(Request::Range {
            cut: cut.clone(),
            query: query.clone(),
            cursor: cursor.map(str::to_owned),
            limits,
        })
    }
    pub fn history(
        &mut self,
        cut: &BranchCut,
        entity: &str,
        after: u64,
        limits: PageLimits,
    ) -> ClientResult<BranchPage<BranchVersion, u64>> {
        self.call(Request::History {
            cut: cut.clone(),
            entity: entity.into(),
            after,
            limits,
        })
    }
    pub fn feed(
        &mut self,
        cut: &BranchCut,
        after: u64,
        limits: PageLimits,
    ) -> ClientResult<BranchPage<BranchTransaction, u64>> {
        self.call(Request::Feed {
            cut: cut.clone(),
            after,
            limits,
        })
    }
    pub fn audit(
        &mut self,
        cut: &BranchCut,
        after: u64,
        limits: PageLimits,
    ) -> ClientResult<BranchAudit> {
        self.call(Request::Audit {
            cut: cut.clone(),
            after,
            limits,
        })
    }
    pub fn search(
        &mut self,
        cut: &BranchCut,
        text: &str,
        options: &SearchOptions,
    ) -> ClientResult<BranchSearchPage> {
        self.call(Request::Search {
            cut: cut.clone(),
            text: text.into(),
            options: options.clone(),
        })
    }
    pub fn subscribe(&mut self, name: &str, after: u64) -> ClientResult<SubscriptionStatus> {
        self.call(Request::Subscribe {
            name: name.into(),
            after,
        })
    }
    pub fn subscription(&mut self, name: &str) -> ClientResult<SubscriptionStatus> {
        self.call(Request::Subscription { name: name.into() })
    }
    pub fn poll(&mut self, name: &str, limits: PageLimits, wait_ms: u64) -> ClientResult<Delivery> {
        self.call(Request::Poll {
            name: name.into(),
            limits,
            wait_ms,
        })
    }
    pub fn ack(&mut self, name: &str, token: &str) -> ClientResult<SubscriptionStatus> {
        self.call(Request::Ack {
            name: name.into(),
            token: token.into(),
        })
    }
    pub fn shutdown(&mut self) -> ClientResult<()> {
        self.call::<bool>(Request::Shutdown {})?;
        self.socket = None;
        Ok(())
    }
    pub fn begin_transaction(&mut self, id: &str) -> ClientResult<Interactive<'_>> {
        let base = self.call(Request::Begin { id: id.into() })?;
        Ok(Interactive {
            client: self,
            base,
            finished: false,
        })
    }
}

/// A main-branch read set owned by this connection. No lock is held between requests.
pub struct Interactive<'a> {
    client: &'a mut Client,
    base: Cut,
    finished: bool,
}

impl Interactive<'_> {
    pub fn base(&self) -> Cut {
        self.base
    }
    pub fn point(&mut self, entity: &str, selector: Selector) -> ClientResult<Option<Version>> {
        self.client.call(Request::TxPoint {
            entity: entity.into(),
            selector,
        })
    }
    pub fn range(
        &mut self,
        query: &RangeQuery,
        cursor: Option<&str>,
        limits: PageLimits,
    ) -> ClientResult<RangePage> {
        self.client.call(Request::TxRange {
            query: query.clone(),
            cursor: cursor.map(str::to_owned),
            limits,
        })
    }
    pub fn search(
        &mut self,
        text: &str,
        options: &SearchOptions,
    ) -> ClientResult<BranchSearchPage> {
        self.client.call(Request::TxSearch {
            text: text.into(),
            options: options.clone(),
        })
    }
    pub fn require(&mut self, condition: Condition) -> ClientResult<()> {
        self.client.call::<bool>(Request::TxRequire { condition })?;
        Ok(())
    }
    pub fn write(&mut self, mutation: Mutation) -> ClientResult<()> {
        self.client.call::<bool>(Request::TxWrite { mutation })?;
        Ok(())
    }
    /// Detach the exact intent for a retryable submission; no decision has been made.
    pub fn prepare(mut self) -> ClientResult<PreparedTransaction> {
        self.finished = true;
        self.client.call(Request::TxPrepare {})
    }
    pub fn commit(mut self) -> ClientResult<TransactionOutcome> {
        self.finished = true;
        self.client.call(Request::TxCommit {})
    }
    pub fn abort(mut self) -> ClientResult<()> {
        self.finished = true;
        self.client.call::<bool>(Request::TxAbort {})?;
        Ok(())
    }
}

impl Drop for Interactive<'_> {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.client.call::<bool>(Request::TxAbort {});
        }
    }
}

impl PreparedTransaction {
    pub fn commit(&self, client: &mut Client) -> ClientResult<TransactionOutcome> {
        client.transact(self.base, &self.request)
    }
}
