//! Fixed splice fixtures, owner/fork/tenant terms, current fence and ordering.

use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::ingress::BODY_BYTES;
use qoredb_goals::splice::Edit;
use serde::{Deserialize, Serialize};

pub const BASE_SEED: u64 = 22;
pub const OBJECT: u64 = 22;
pub const OWNER_A: u64 = 0;
pub const OWNER_B: u64 = 1;
pub const FORK: u64 = 5;
pub const TENANT: u64 = 3;
pub const POLICY_PRIOR: u64 = 1;
pub const POLICY_CURRENT: u64 = 2;
pub const EPOCH_PRIOR: u64 = 40;
pub const EPOCH_CURRENT: u64 = 41;
pub const ORDER_PRIOR: u64 = 10;
pub const ORDER_TARGET: u64 = 11;
pub const GRANT_PRIOR: u64 = 901;
pub const GRANT: u64 = 902;
pub const PRIOR_VERSION: u64 = 220;
pub const TARGET_VERSION: u64 = 221;
pub const REPLAY_CAP: u64 = 8;
pub const PAGES: [u32; 1] = [1024];

pub type Check<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Layout {
    #[serde(rename = "Log")]
    Log,
    #[serde(rename = "Tree")]
    Tree,
    #[serde(rename = "Image")]
    Image,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Log, Layout::Tree, Layout::Image];
    pub fn name(self) -> &'static str {
        match self {
            Layout::Log => "Log",
            Layout::Tree => "Tree",
            Layout::Image => "Image",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    #[serde(rename = "Shift")]
    Shift,
    #[serde(rename = "Scatter")]
    Scatter,
}

impl Shape {
    pub const ALL: [Shape; 2] = [Shape::Shift, Shape::Scatter];
    pub fn name(self) -> &'static str {
        match self {
            Shape::Shift => "Shift",
            Shape::Scatter => "Scatter",
        }
    }
    pub fn parse(text: &str) -> Check<Self> {
        Shape::ALL
            .into_iter()
            .find(|shape| shape.name() == text)
            .ok_or_else(|| format!("unknown shape {text}"))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Cut {
    #[serde(rename = "Prepared")]
    Prepared,
    #[serde(rename = "One")]
    One,
    #[serde(rename = "Both")]
    Both,
    #[serde(rename = "Reply")]
    Reply,
}

impl Cut {
    pub const ALL: [Cut; 4] = [Cut::Prepared, Cut::One, Cut::Both, Cut::Reply];
    pub fn name(self) -> &'static str {
        match self {
            Cut::Prepared => "Prepared",
            Cut::One => "One",
            Cut::Both => "Both",
            Cut::Reply => "Reply",
        }
    }
    pub fn parse(text: &str) -> Check<Self> {
        Cut::ALL
            .into_iter()
            .find(|cut| cut.name() == text)
            .ok_or_else(|| format!("unknown cut {text}"))
    }
    pub fn decides(self) -> bool {
        self != Cut::Prepared
    }
}

/// Owner, fork and tenant statement. A statement alone is not authorization.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Terms {
    pub object: u64,
    pub owner: u64,
    pub fork: u64,
    pub tenant: u64,
}

/// Policy and epoch, request order, and the acknowledged predecessor.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fence {
    pub policy: u64,
    pub epoch: u64,
    pub order: u64,
    pub predecessor: String,
}

/// Grant identity and retirement state.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub id: u64,
    pub owner: u64,
    pub tenant: u64,
    pub policy: u64,
    pub retired: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub schema: String,
    pub terms: Terms,
    pub fence: Fence,
    pub grant: Grant,
    pub retry: String,
    pub edits: u64,
    pub edits_sha256: String,
}

impl Request {
    pub fn sha256(&self) -> String {
        sha256_hex(&serde_json::to_vec(self).expect("request serializes"))
    }
    pub fn record(&self, edits: &[Edit]) -> Check<()> {
        if self.edits != edits.len() as u64
            || self.edits_sha256 != sha256_hex(&serde_json::to_vec(edits).expect("edits serialize"))
        {
            return Err("request does not bind these edits".into());
        }
        Ok(())
    }
}

pub fn prior_retry() -> String {
    sha256_hex(b"qoredb-splice/retry/v1\0prior")
}

pub fn target_retry() -> String {
    sha256_hex(b"qoredb-splice/retry/v1\0target")
}

pub fn genesis() -> String {
    sha256_hex(b"qoredb-splice/predecessor/v1\0genesis")
}

pub fn prior_request() -> Request {
    Request {
        schema: "qoredb-splice/request/v1".into(),
        terms: Terms {
            object: OBJECT,
            owner: OWNER_A,
            fork: FORK,
            tenant: TENANT,
        },
        fence: Fence {
            policy: POLICY_PRIOR,
            epoch: EPOCH_PRIOR,
            order: ORDER_PRIOR,
            predecessor: genesis(),
        },
        grant: Grant {
            id: GRANT_PRIOR,
            owner: OWNER_A,
            tenant: TENANT,
            policy: POLICY_PRIOR,
            retired: false,
        },
        retry: prior_retry(),
        edits: 0,
        edits_sha256: sha256_hex(b"qoredb-splice/request/v1\0none"),
    }
}

pub fn target_request(edits: &[Edit]) -> Request {
    Request {
        schema: "qoredb-splice/request/v1".into(),
        terms: Terms {
            object: OBJECT,
            owner: OWNER_A,
            fork: FORK,
            tenant: TENANT,
        },
        fence: Fence {
            policy: POLICY_CURRENT,
            epoch: EPOCH_CURRENT,
            order: ORDER_TARGET,
            predecessor: prior_request().sha256(),
        },
        grant: Grant {
            id: GRANT,
            owner: OWNER_A,
            tenant: TENANT,
            policy: POLICY_CURRENT,
            retired: false,
        },
        retry: target_retry(),
        edits: edits.len() as u64,
        edits_sha256: sha256_hex(&serde_json::to_vec(edits).expect("edits serialize")),
    }
}

/// The durable current authorization state, not a per-request statement.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Current {
    pub policy: u64,
    pub epoch: u64,
    pub order: u64,
    pub predecessor: String,
    pub owners: [u64; 2],
    pub fork: u64,
    pub tenant: u64,
    pub grant: u64,
    pub retired: bool,
}

pub fn current_state() -> Current {
    Current {
        policy: POLICY_CURRENT,
        epoch: EPOCH_CURRENT,
        order: ORDER_TARGET,
        predecessor: prior_request().sha256(),
        owners: [OWNER_A, OWNER_B],
        fork: FORK,
        tenant: TENANT,
        grant: GRANT,
        retired: false,
    }
}

/// Withdrawal raises the policy and retires the grant; it must fail closed.
pub fn withdrawn() -> Current {
    Current {
        policy: POLICY_CURRENT + 1,
        epoch: EPOCH_CURRENT,
        retired: true,
        ..current_state()
    }
}

/// Distinguish the statement, policy/epoch, order, predecessor, grant and retry.
pub fn authorize(request: &Request, expected: &Request, fence: &Current) -> Check<()> {
    if request.schema != expected.schema {
        return Err("bad_schema".into());
    }
    if fence.retired {
        return Err("retired_grant".into());
    }
    if request.terms.object != OBJECT {
        return Err("wrong_object".into());
    }
    if !fence.owners.contains(&request.terms.owner) || !fence.owners.contains(&request.grant.owner)
    {
        return Err("wrong_owner".into());
    }
    if request.terms.fork != fence.fork {
        return Err("wrong_fork".into());
    }
    if request.terms.tenant != fence.tenant || request.grant.tenant != fence.tenant {
        return Err("wrong_tenant".into());
    }
    if request.grant.owner != request.terms.owner || request.grant.tenant != request.terms.tenant {
        return Err("grant_binding".into());
    }
    if request.grant.id != fence.grant {
        return Err("stale_grant".into());
    }
    if request.grant.retired {
        return Err("retired_grant".into());
    }
    if request.grant.policy != fence.policy {
        return Err("stale_policy".into());
    }
    if request.fence.policy != fence.policy {
        return Err("stale_policy".into());
    }
    if request.fence.epoch > fence.epoch {
        return Err("future_epoch".into());
    }
    if request.fence.epoch != fence.epoch {
        return Err("stale_epoch".into());
    }
    if request.fence.order != fence.order {
        return Err("wrong_order".into());
    }
    if request.fence.predecessor != fence.predecessor {
        return Err("wrong_predecessor".into());
    }
    if request.retry != expected.retry {
        return Err("changed_retry".into());
    }
    if request != expected {
        return Err("changed_intent".into());
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedEntry {
    pub seq: u64,
    pub object: u64,
    pub generation: u64,
    pub seal_sha256: String,
    pub request_sha256: String,
    pub policy: u64,
    pub epoch: u64,
    pub predecessor: String,
}

impl FeedEntry {
    pub fn of(seq: u64, request: &Request, generation: u64, seal_sha256: &str) -> Self {
        Self {
            seq,
            object: request.terms.object,
            generation,
            seal_sha256: seal_sha256.to_string(),
            request_sha256: request.sha256(),
            policy: request.fence.policy,
            epoch: request.fence.epoch,
            predecessor: request.fence.predecessor.clone(),
        }
    }
}

pub fn feed(prior: &FeedEntry, target: Option<&FeedEntry>) -> Vec<FeedEntry> {
    match target {
        Some(entry) => vec![prior.clone(), entry.clone()],
        None => vec![prior.clone()],
    }
}

pub fn feed_sha256(entries: &[FeedEntry]) -> String {
    sha256_hex(&serde_json::to_vec(entries).expect("feed serializes"))
}

pub fn check_feed(
    entries: &[FeedEntry],
    prior: &Request,
    prior_seal_sha256: &str,
    target: Option<&(Request, String)>,
) -> Check<()> {
    if entries.is_empty() || entries.len() > 2 {
        return Err("feed length is not one or two".into());
    }
    for (index, entry) in entries.iter().enumerate() {
        if entry.seq != index as u64 + 1 {
            return Err("feed sequence is out of order".into());
        }
        if index > 0
            && (entry.epoch < entries[index - 1].epoch || entry.policy < entries[index - 1].policy)
        {
            return Err("feed epoch or policy moved backwards".into());
        }
    }
    if entries[0].request_sha256 != prior.sha256()
        || entries[0].seal_sha256 != prior_seal_sha256
        || entries[0].object != prior.terms.object
        || entries[0].policy != prior.fence.policy
        || entries[0].epoch != prior.fence.epoch
    {
        return Err("feed does not start at the acknowledged predecessor".into());
    }
    match target {
        None if entries.len() == 1 => Ok(()),
        None => Err("feed holds an unadmitted target".into()),
        Some((request, seal_sha)) => {
            if entries.len() != 2
                || entries[1].request_sha256 != request.sha256()
                || entries[1].seal_sha256 != *seal_sha
                || entries[1].predecessor != prior.sha256()
                || entries[1].object != request.terms.object
                || entries[1].policy != request.fence.policy
                || entries[1].epoch != request.fence.epoch
            {
                return Err("target entry is missing or disagrees with its predecessor".into());
            }
            Ok(())
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameSpec {
    pub generation: u64,
    pub request: Request,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseFile {
    pub schema: String,
    pub layout: Layout,
    pub page: u32,
    pub plan_sha256: String,
    pub protocol_sha256: String,
    pub base_len: u32,
    pub prior: FrameSpec,
    pub target: FrameSpec,
    pub current: Current,
}

pub fn case_file(
    layout: Layout,
    page: u32,
    plan_sha256: &str,
    protocol_sha256: &str,
    edits: &[Edit],
) -> CaseFile {
    CaseFile {
        schema: "qoredb-splice/case/v1".into(),
        layout,
        page,
        plan_sha256: plan_sha256.into(),
        protocol_sha256: protocol_sha256.into(),
        base_len: BODY_BYTES as u32,
        prior: FrameSpec {
            generation: PRIOR_VERSION,
            request: prior_request(),
        },
        target: FrameSpec {
            generation: TARGET_VERSION,
            request: target_request(edits),
        },
        current: current_state(),
    }
}

/// Structural check that never consults the fixture generator or outcome labels.
pub fn check_case(case: &CaseFile, plan_sha256: &str, protocol_sha256: &str) -> Check<()> {
    if case.schema != "qoredb-splice/case/v1"
        || !PAGES.contains(&case.page)
        || case.plan_sha256 != plan_sha256
        || case.protocol_sha256 != protocol_sha256
        || case.base_len != BODY_BYTES as u32
        || case.prior
            != (FrameSpec {
                generation: PRIOR_VERSION,
                request: prior_request(),
            })
        || case.current != current_state()
    {
        return Err("case layout, page, predecessor or current fence differs".into());
    }
    let request = &case.target.request;
    let want = target_request(&[]);
    if request.schema != want.schema
        || request.terms != want.terms
        || request.fence != want.fence
        || request.grant != want.grant
        || request.retry != want.retry
        || request.edits == 0
        || request.edits > 64
        || request.edits_sha256.len() != 64
    {
        return Err("target request statement or fence differs".into());
    }
    if case.target.generation != TARGET_VERSION {
        return Err("target version differs".into());
    }
    Ok(())
}
