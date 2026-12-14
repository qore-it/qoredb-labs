//! Durable intent, receipts, protected evidence, replies and fence artifacts.

use crate::model::{Check, FeedEntry, Request};
use crate::serve::{Answer, sha256_of};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::splice::{Edit, Seal};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intent {
    pub schema: String,
    pub request: Request,
    pub edits: Vec<Edit>,
    pub edits_sha256: String,
}

impl Intent {
    pub fn of(request: &Request, edits: &[Edit]) -> Check<Self> {
        request.record(edits)?;
        Ok(Self {
            schema: "qoredb-splice/intent/v1".into(),
            request: request.clone(),
            edits: edits.to_vec(),
            edits_sha256: sha256_hex(&serde_json::to_vec(edits).expect("edits serialize")),
        })
    }
    pub fn check(&self, case_request: &Request) -> Check<()> {
        if self.schema != "qoredb-splice/intent/v1"
            || self.request != *case_request
            || self.request.record(&self.edits).is_err()
            || self.edits_sha256
                != sha256_hex(&serde_json::to_vec(&self.edits).expect("edits serialize"))
        {
            return Err("durable intent differs from the admitted request".into());
        }
        Ok(())
    }
}

/// One site's durable receipt for a frame at a policy and epoch.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub schema: String,
    pub site: u64,
    pub frame: String,
    pub request: Request,
    pub request_sha256: String,
    pub intent_sha256: String,
    pub seal: Seal,
    pub seal_sha256: String,
    pub body_sha256: String,
    pub policy: u64,
    pub epoch: u64,
    pub order: u64,
    pub replacement: bool,
}

pub struct ReceiptSpec<'a> {
    pub site: u64,
    pub frame: &'a str,
    pub request: &'a Request,
    pub intent_sha256: &'a str,
    pub seal: Seal,
    pub seal_sha256: &'a str,
    pub body_sha256: &'a str,
    pub policy: u64,
    pub epoch: u64,
    pub order: u64,
    pub replacement: bool,
}

impl Receipt {
    pub fn check(&self, spec: &ReceiptSpec<'_>) -> Check<()> {
        if self.schema != "qoredb-splice/receipt/v1"
            || self.site != spec.site
            || self.frame != spec.frame
            || self.request != *spec.request
            || self.request_sha256 != spec.request.sha256()
            || self.intent_sha256 != spec.intent_sha256
            || self.seal != spec.seal
            || self.seal_sha256 != spec.seal_sha256
            || self.body_sha256 != spec.body_sha256
            || self.policy != spec.policy
            || self.epoch != spec.epoch
            || self.order != spec.order
            || self.replacement != spec.replacement
        {
            return Err(format!(
                "receipt for site {} frame {} does not bind this request and projection",
                spec.site, spec.frame
            ));
        }
        Ok(())
    }
}

pub fn receipt(spec: ReceiptSpec<'_>) -> Receipt {
    Receipt {
        schema: "qoredb-splice/receipt/v1".into(),
        site: spec.site,
        frame: spec.frame.into(),
        request: spec.request.clone(),
        request_sha256: spec.request.sha256(),
        intent_sha256: spec.intent_sha256.into(),
        seal: spec.seal,
        seal_sha256: sha256_of(&spec.seal),
        body_sha256: spec.body_sha256.into(),
        policy: spec.policy,
        epoch: spec.epoch,
        order: spec.order,
        replacement: spec.replacement,
    }
}

/// Publication record of what the selected authority physically stored and served.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Representation {
    pub schema: String,
    pub layout: String,
    pub page: u32,
    pub base_len: u32,
    pub base_sha256: String,
    pub content_len: u32,
    pub content_sha256: String,
    pub answer: Answer,
    pub answer_sha256: String,
    pub opened_bytes: u64,
    pub replay: u64,
    pub descriptor_sha256: Option<String>,
    pub image_sha256: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub schema: String,
    pub request_sha256: String,
    pub seal: Seal,
    pub seal_sha256: String,
    pub answer: Answer,
    pub answer_sha256: String,
    pub feed_sha256: String,
}

pub fn reply(request: &Request, seal: Seal, answer: &Answer, feed_sha256: &str) -> Reply {
    Reply {
        schema: "qoredb-splice/reply/v1".into(),
        request_sha256: request.sha256(),
        seal,
        seal_sha256: sha256_of(&seal),
        answer: answer.clone(),
        answer_sha256: sha256_of(answer),
        feed_sha256: feed_sha256.into(),
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriorState {
    pub request: Request,
    pub request_sha256: String,
    pub seal: Seal,
    pub seal_sha256: String,
    pub body_sha256: String,
    pub receipt_sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetState {
    pub request: Request,
    pub request_sha256: String,
    pub intent_sha256: String,
    pub seal: Seal,
    pub seal_sha256: String,
    pub body_sha256: String,
    pub content_len: u32,
    pub answer: Answer,
    pub answer_sha256: String,
    pub votes: u64,
    pub complete: bool,
    pub reply_uncertain: bool,
    pub reply_sha256: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Protected {
    pub schema: String,
    pub layout: String,
    pub page: u32,
    pub verdict: String,
    pub reason: String,
    pub possibly_chosen: bool,
    pub authorized: bool,
    pub fork_sha256: String,
    pub prior: PriorState,
    pub target: TargetState,
    pub feed: Vec<FeedEntry>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Withdrawal {
    pub schema: String,
    pub grant: u64,
    pub owner: u64,
    pub tenant: u64,
    pub policy: u64,
    pub epoch: u64,
    pub order: u64,
    pub retired: bool,
    pub denied: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refence {
    pub schema: String,
    pub stale_request_sha256: String,
    pub stale_denied: String,
    pub current_request_sha256: String,
    pub current_accepted: bool,
}
