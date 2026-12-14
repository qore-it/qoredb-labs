//! Negative controls: missing, rehashed, reordered, stale, withdrawn and foreign.

use crate::model::{self, Check};
use crate::record::{self, Reply};
use crate::serve::{self, Answer};
use crate::store::{self, Meter, Result};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::ingress::body;
use qoredb_goals::splice::{Edit, Index, fixture, verify};
use serde_json::{Value, json};
use std::path::Path;

struct Case {
    name: &'static str,
    held: bool,
    detail: String,
}

fn reject(name: &'static str, result: Check<()>, want: &str, detail: &str) -> Case {
    let held = matches!(&result, Err(error) if error == want);
    Case {
        name,
        held,
        detail: format!("{detail}: {}", result.err().unwrap_or_default()),
    }
}

fn labels(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.keys().any(|key| key == "cut" || key == "shape") || map.values().any(labels)
        }
        Value::Array(items) => items.iter().any(labels),
        _ => false,
    }
}

fn changed(request: &model::Request, edit: impl FnOnce(&mut model::Request)) -> model::Request {
    let mut copy = request.clone();
    edit(&mut copy);
    copy
}

fn checks(dir: &Path) -> Result<Vec<Case>> {
    let base = body(model::BASE_SEED);
    let mut meter = Meter::new(None)?;
    let shift = fixture("Shift", model::BASE_SEED)?;
    let scatter = fixture("Scatter", model::BASE_SEED)?;
    let request = model::target_request(&scatter);
    let current = model::current_state();
    let prior = model::prior_request();
    let index = Index::build(&base, 1024)?;
    let prior_seal = index.seal();
    let proof = index.prove(&scatter)?;
    let seal = verify(base.len() as u32, Some(prior_seal), 1024, &scatter, &proof)?;
    let mut cases = Vec::new();

    let reference = serve::splice(&base, &scatter)?;
    let descriptor = serve::descriptor(&base, 1024, &scatter)?;
    let (tree, opened) = serve::serve_descriptor(&descriptor, &dir.join("base.bin"), &mut meter)?;
    let base_opened: u64 = descriptor
        .segments
        .iter()
        .filter(|segment| segment.base_start.is_some())
        .map(|segment| u64::from(segment.base_len))
        .sum();
    let shift_bytes = serve::splice(&base, &shift)?;
    cases.push(Case {
        name: "three_authorities_agree",
        held: reference == tree
            && sha256_hex(&reference) == descriptor.content_sha256
            && shift_bytes.len() == base.len()
            && reference.len() == base.len()
            && Answer::of(&reference)?.count == seal.count
            && base_opened < base.len() as u64
            && opened >= base_opened,
        detail: format!(
            "log {} bytes, tree opened {opened} bytes ({base_opened} from the base) of {}",
            reference.len(),
            base.len()
        ),
    });

    let mut missing = descriptor.clone();
    missing.segments.pop();
    cases.push(Case {
        name: "missing_content_rejected",
        held: serve::serve_descriptor(&missing, &dir.join("base.bin"), &mut meter).is_err(),
        detail: "a descriptor that omits the tail cannot reproduce its content".into(),
    });

    let mut reordered = descriptor.clone();
    reordered.segments.swap(1, 2);
    cases.push(Case {
        name: "reordered_segments_rejected",
        held: serve::serve_descriptor(&reordered, &dir.join("base.bin"), &mut meter).is_err(),
        detail: "ordered direct ranges may not be permuted".into(),
    });

    let mut substituted = body(model::BASE_SEED ^ 0x5f);
    substituted[64] ^= 0x11;
    let rehashed = serve::descriptor(&substituted, 1024, &scatter)?;
    cases.push(Case {
        name: "rehashed_substitution_rejected",
        held: rehashed.content_sha256 != descriptor.content_sha256
            && serve::serve_descriptor(&rehashed, &dir.join("base.bin"), &mut meter).is_err(),
        detail: "a descriptor over a different base cannot serve the protected base".into(),
    });

    let absent = dir.join("no-base.bin");
    cases.push(Case {
        name: "missing_base_rejected",
        held: serve::serve_descriptor(&descriptor, &absent, &mut meter).is_err()
            && Index::build(&[], 256).is_err()
            && serve::splice(&[], &scatter).is_err(),
        detail: "a dependent representation is unusable without its protected base".into(),
    });

    let mut overlapping = scatter.clone();
    overlapping.sort_by_key(|edit| edit.at);
    let overlap = {
        let first = &overlapping[0];
        Edit {
            at: first.at,
            remove: 2,
            insert: vec![b'x'],
        }
    };
    let mut broken = vec![overlapping[0].clone(), overlap];
    broken.sort_by_key(|edit| edit.at);
    cases.push(Case {
        name: "overlapping_or_unsorted_edits_rejected",
        held: serve::splice(&base, &broken).is_err(),
        detail: "duplicate or overlapping removals are not a request".into(),
    });

    let mut truncated = proof.clone();
    truncated.pop();
    cases.push(Case {
        name: "incomplete_proof_rejected",
        held: verify(
            base.len() as u32,
            Some(prior_seal),
            1024,
            &scatter,
            &truncated,
        )
        .is_err(),
        detail: "an omitted proof item is not coverage".into(),
    });
    let fork = Index::build(&substituted, 1024)?;
    let wrong_anchor = fork.seal();
    let rejected = match verify(
        base.len() as u32,
        Some(wrong_anchor),
        1024,
        &scatter,
        &proof,
    ) {
        Err(_) => true,
        Ok(derived) => derived != seal,
    };
    cases.push(Case {
        name: "wrong_anchor_rejected",
        held: rejected,
        detail: "a rehashed different base is not the pinned predecessor".into(),
    });

    cases.push(Case {
        name: "blank_replacement_rejected",
        held: Answer::of(&[]).is_err() && sha256_hex(&[]) != descriptor.content_sha256,
        detail: "an empty replacement is not a zero-length posting".into(),
    });

    cases.push(reject(
        "withdrawal_fail_closed",
        model::authorize(&request, &request, &model::withdrawn()),
        "retired_grant",
        "a withdrawn grant cannot authorize a late edit",
    ));
    cases.push(reject(
        "stale_backup_requires_current_fence",
        model::authorize(&prior, &request, &current),
        "stale_grant",
        "a restored prior receipt is not the current grant",
    ));
    cases.push(reject(
        "stale_policy_rejected",
        model::authorize(
            &changed(&request, |value| {
                value.fence.policy = model::POLICY_PRIOR;
                value.grant.policy = model::POLICY_PRIOR;
            }),
            &request,
            &current,
        ),
        "stale_policy",
        "a prior policy cannot authorize the current epoch",
    ));
    cases.push(reject(
        "stale_epoch_rejected",
        model::authorize(
            &changed(&request, |value| value.fence.epoch -= 1),
            &request,
            &current,
        ),
        "stale_epoch",
        "an earlier epoch is not the current authorization",
    ));
    cases.push(reject(
        "future_epoch_rejected",
        model::authorize(
            &changed(&request, |value| value.fence.epoch += 1),
            &request,
            &current,
        ),
        "future_epoch",
        "a completion after the current epoch is refused",
    ));
    cases.push(reject(
        "wrong_order_rejected",
        model::authorize(
            &changed(&request, |value| value.fence.order += 1),
            &request,
            &current,
        ),
        "wrong_order",
        "a different request order cannot reuse the grant",
    ));
    cases.push(reject(
        "wrong_predecessor_rejected",
        model::authorize(
            &changed(&request, |value| {
                value.fence.predecessor = sha256_hex(b"other predecessor")
            }),
            &request,
            &current,
        ),
        "wrong_predecessor",
        "the acknowledged predecessor is mandatory",
    ));
    cases.push(reject(
        "wrong_owner_rejected",
        model::authorize(
            &changed(&request, |value| value.terms.owner = 9),
            &request,
            &current,
        ),
        "wrong_owner",
        "an owner outside the active statement cannot authorize",
    ));
    cases.push(reject(
        "wrong_fork_rejected",
        model::authorize(
            &changed(&request, |value| value.terms.fork += 1),
            &request,
            &current,
        ),
        "wrong_fork",
        "cross-fork reuse is refused",
    ));
    cases.push(reject(
        "wrong_tenant_rejected",
        model::authorize(
            &changed(&request, |value| value.terms.tenant += 1),
            &request,
            &current,
        ),
        "wrong_tenant",
        "a foreign tenant shares no base",
    ));
    cases.push(reject(
        "grant_binding_rejected",
        model::authorize(
            &changed(&request, |value| value.grant.owner = model::OWNER_B),
            &request,
            &current,
        ),
        "grant_binding",
        "a grant for another owner is not this statement",
    ));
    cases.push(reject(
        "retired_grant_rejected",
        model::authorize(
            &changed(&request, |value| value.grant.retired = true),
            &request,
            &current,
        ),
        "retired_grant",
        "an explicitly retired grant cannot authorize",
    ));
    cases.push(reject(
        "changed_retry_rejected",
        model::authorize(
            &changed(&request, |value| value.retry = sha256_hex(b"other retry")),
            &request,
            &current,
        ),
        "changed_retry",
        "the same identity with a different retry is refused",
    ));
    cases.push(reject(
        "changed_ranges_rejected",
        model::authorize(
            &changed(&request, |value| {
                value.edits_sha256 = sha256_hex(b"different ranges")
            }),
            &request,
            &current,
        ),
        "changed_intent",
        "changed ranges are not the admitted request",
    ));

    let prior_seal_sha = serve::sha256_of(&prior_seal);
    let target_seal_sha = serve::sha256_of(&seal);
    let first = model::FeedEntry::of(1, &prior, model::PRIOR_VERSION, &prior_seal_sha);
    let second = model::FeedEntry::of(2, &request, model::TARGET_VERSION, &target_seal_sha);
    let ordered = model::feed(&first, Some(&second));
    let mut reordered_feed = ordered.clone();
    reordered_feed.swap(0, 1);
    cases.push(Case {
        name: "reordered_feed_rejected",
        held: model::check_feed(
            &ordered,
            &prior,
            &prior_seal_sha,
            Some(&(request.clone(), target_seal_sha.clone())),
        )
        .is_ok()
            && model::check_feed(
                &reordered_feed,
                &prior,
                &prior_seal_sha,
                Some(&(request.clone(), target_seal_sha)),
            )
            .is_err(),
        detail: "only the predecessor-first feed validates".into(),
    });

    let case = model::case_file(
        model::Layout::Log,
        1024,
        &sha256_hex(crate::PLAN),
        &sha256_hex(crate::PROTOCOL),
        &scatter,
    );
    cases.push(Case {
        name: "labels_hidden_from_documents",
        held: !labels(&serde_json::to_value(&case)?)
            && case.target.request.terms.owner == model::OWNER_A,
        detail: "cut and shape labels are absent from the durable case".into(),
    });

    let reply = record::reply(&request, seal, &Answer::of(&reference)?, "feed");
    cases.push(Case {
        name: "reply_is_the_exact_readback",
        held: serde_json::from_slice::<Reply>(&serde_json::to_vec(&reply)?)? == reply
            && reply.answer_sha256 == serve::sha256_of(&Answer::of(&reference)?)
            && reply.seal == seal,
        detail: "a readback reproduces the same committed reply".into(),
    });

    Ok(cases)
}

pub fn report_for(dir: &Path) -> Result<Value> {
    let cases = checks(dir)?;
    let failed: Vec<&str> = cases
        .iter()
        .filter(|case| !case.held)
        .map(|case| case.name)
        .collect();
    if !failed.is_empty() {
        let detail: Vec<&str> = cases
            .iter()
            .filter(|case| !case.held)
            .map(|case| case.detail.as_str())
            .collect();
        return Err(format!("negative controls did not hold: {failed:?} {detail:?}").into());
    }
    let list: Vec<Value> = cases
        .iter()
        .map(|case| json!({"name":case.name,"held":case.held,"detail":case.detail}))
        .collect();
    Ok(json!({
        "schema":"qoredb-splice/controls/v1",
        "all_held":true,
        "controls":list,
    }))
}

pub fn run(out: &Path) -> Result<Value> {
    let dir = out.join("controls");
    store::ensure_dir(&dir)?;
    store::put(&dir.join("base.bin"), &body(model::BASE_SEED))?;
    let report = report_for(&dir)?;
    store::put(&out.join("controls.json"), &serde_json::to_vec(&report)?)?;
    Ok(report)
}
