//! Negative controls: missing, rehashed, reordered, stale, late and foreign.

use crate::model::{self, Activation, Answer, FeedEntry};
use crate::store::{self, Result};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::path::Path;

struct Check {
    name: &'static str,
    held: bool,
    detail: String,
}

fn reject(
    name: &'static str,
    result: std::result::Result<(), String>,
    want: &str,
    detail: &str,
) -> Check {
    let held = matches!(&result, Err(error) if error == want);
    Check {
        name,
        held,
        detail: format!("{detail}: {}", result.err().unwrap_or_default()),
    }
}

fn feed(prior: &Activation, target: &Activation) -> Vec<FeedEntry> {
    vec![
        FeedEntry {
            seq: 1,
            object: prior.object,
            generation: prior.generation,
            root_sha256: sha256_hex(b"prior-root"),
            activation_sha256: prior.sha256(),
            policy: prior.policy,
            epoch: prior.epoch,
        },
        FeedEntry {
            seq: 2,
            object: target.object,
            generation: target.generation,
            root_sha256: sha256_hex(b"target-root"),
            activation_sha256: target.sha256(),
            policy: target.policy,
            epoch: target.epoch,
        },
    ]
}

fn changed(activation: &Activation, edit: impl FnOnce(&mut Activation)) -> Activation {
    let mut copy = activation.clone();
    edit(&mut copy);
    copy
}

fn checks() -> Result<Vec<Check>> {
    let empty = model::fixture(model::Shape::Empty);
    let seam = model::fixture(model::Shape::Seam);
    let empty_packets: Vec<Vec<u8>> = model::packet_slices(&empty)
        .iter()
        .map(|s| s.to_vec())
        .collect();
    let seam_packets: Vec<Vec<u8>> = model::packet_slices(&seam)
        .iter()
        .map(|s| s.to_vec())
        .collect();
    let empty_scope = model::scope(model::TARGET_GENERATION);
    let empty_root = model::root_packets(model::TARGET_GENERATION, &empty_packets)?.root;
    let seam_root = model::root_packets(model::TARGET_GENERATION, &seam_packets)?.root;
    let target = model::target_activation();
    let prior = model::prior_activation();
    let mut out = Vec::new();

    let mut missing = empty_packets.clone();
    missing[5] = Vec::new();
    let missing_answer = model::packets_answer(&missing);
    let complete_answer = Answer::of(&empty);
    out.push(Check {
        name: "missing_packet_is_unknown_not_miss",
        held: matches!(missing_answer, Answer::Unknown { .. })
            && complete_answer.is_miss()
            && complete_answer.count() == Some(0),
        detail: "missing packet stays Unknown while a complete empty posting is Miss 0".into(),
    });

    let partial = model::join_all(
        (0..4)
            .map(|i| {
                qoredb_goals::ingress::stripe(
                    empty_scope,
                    (i * model::WIDTH) as u32,
                    &empty_packets[i],
                )
            })
            .collect::<std::result::Result<Vec<_>, _>>()?,
    )?;
    let replaced = {
        let mut packets = empty_packets.clone();
        packets[7] = packets[6].clone();
        model::root_packets(model::TARGET_GENERATION, &packets)?.root
    };
    out.push(Check {
        name: "rehashed_incomplete_posting_rejected",
        held: partial.require(&empty_root).is_err()
            && replaced.require(&empty_root).is_err()
            && partial.len != model::BODY_BYTES as u32
            && replaced.len == model::BODY_BYTES as u32,
        detail: "a valid subset and a rehashed whole-length substitute both fail require".into(),
    });

    let mut tampered_packets = empty_packets.clone();
    tampered_packets[2][17] ^= 0x40;
    let tampered = model::root_packets(model::TARGET_GENERATION, &tampered_packets)?.root;
    out.push(Check {
        name: "rehashed_substituted_content_rejected",
        held: tampered.require(&empty_root).is_err() && tampered.digest != empty_root.digest,
        detail: "recomputing a digest over changed bytes is still not the committed content".into(),
    });

    let ordered = feed(&prior, &target);
    let mut reordered = ordered.clone();
    reordered.swap(0, 1);
    out.push(Check {
        name: "reordered_feed_rejected",
        held: model::check_feed(&ordered, &prior, Some(&target)).is_ok()
            && model::check_feed(&reordered, &prior, Some(&target)).is_err(),
        detail: "only the predecessor-first sequence validates".into(),
    });

    let stale = changed(&target, |value| value.policy = model::PRIOR_POLICY);
    out.push(reject(
        "stale_policy",
        model::guard_activation(
            &stale,
            &target,
            model::CURRENT_POLICY,
            model::CURRENT_EPOCH,
            &[model::ISSUER_ACTOR, model::TARGET_ACTOR],
            None,
        ),
        "stale_policy",
        "policy 1 cannot authorize a policy-2 epoch",
    ));

    let changed_intent = changed(&target, |value| value.retry = sha256_hex(b"different"));
    out.push(reject(
        "changed_intent_rejected",
        model::guard_activation(
            &changed_intent,
            &target,
            model::CURRENT_POLICY,
            model::CURRENT_EPOCH,
            &[model::ISSUER_ACTOR, model::TARGET_ACTOR],
            None,
        ),
        "changed_intent",
        "same identity and order with a different retry is refused",
    ));

    let late = changed(&target, |value| value.epoch = model::CURRENT_EPOCH + 1);
    out.push(reject(
        "completed_after_epoch_rejected",
        model::guard_activation(
            &late,
            &target,
            model::CURRENT_POLICY,
            model::CURRENT_EPOCH,
            &[model::ISSUER_ACTOR, model::TARGET_ACTOR],
            None,
        ),
        "completed_after_epoch",
        "a completion after the current epoch is refused",
    ));

    let foreign = changed(&target, |value| value.actor = 9);
    out.push(reject(
        "wrong_authority_rejected",
        model::guard_activation(
            &foreign,
            &target,
            model::CURRENT_POLICY,
            model::CURRENT_EPOCH,
            &[model::ISSUER_ACTOR, model::TARGET_ACTOR],
            None,
        ),
        "wrong_authority",
        "an unlisted actor cannot authorize",
    ));
    let altered = changed(&target, |value| value.order += 1);
    out.push(Check {
        name: "authority_tag_binds_activation",
        held: target.authority_tag().len() == 64
            && target.authority_tag() != altered.authority_tag(),
        detail: "a different order cannot reuse the same authority tag".into(),
    });

    let wrong_generation = changed(&target, |value| value.generation += 1);
    out.push(reject(
        "changed_generation_rejected",
        model::guard_activation(
            &wrong_generation,
            &wrong_generation,
            model::CURRENT_POLICY,
            model::CURRENT_EPOCH,
            &[model::ISSUER_ACTOR, model::TARGET_ACTOR],
            Some(model::TARGET_GENERATION),
        ),
        "changed_generation",
        "a resident pin is denied after its generation changes",
    ));

    let same = qoredb_goals::ingress::stripe(empty_scope, 0, &empty_packets[0])?;
    let foreign_packet = qoredb_goals::ingress::stripe(
        qoredb_goals::ingress::Scope {
            object: model::OBJECT + 1,
            generation: model::TARGET_GENERATION,
        },
        0,
        &empty_packets[0],
    )?;
    out.push(Check {
        name: "duplicate_and_foreign_stripes_rejected",
        held: same.join(same).is_err() && same.join(foreign_packet).is_err(),
        detail: "duplicate position and foreign object are not adjacent evidence".into(),
    });

    let local_counts: Vec<u32> = seam_packets
        .iter()
        .map(|packet| model::offsets(packet).len() as u32)
        .collect();
    out.push(Check {
        name: "seam_only_and_actual_empty_posting",
        held: local_counts.iter().all(|count| *count == 0)
            && seam_root.count == (model::K as u32 - 1)
            && empty_root.count == 0
            && empty_packets
                .iter()
                .all(|packet| packet.len() == model::WIDTH),
        detail: format!(
            "seam local counts {local_counts:?}, joined {}, empty {}",
            seam_root.count, empty_root.count
        ),
    });

    if out.iter().any(|check| !check.held) {
        return Err("a negative control did not hold".into());
    }
    Ok(out)
}

pub fn report() -> Result<Value> {
    let checks = checks()?;
    let list: Vec<Value> = checks
        .iter()
        .map(|check| json!({"name":check.name,"held":check.held,"detail":check.detail}))
        .collect();
    let report = json!({
        "schema":"qoredb-ingress/controls/v1",
        "all_held":true,
        "controls":list,
    });
    Ok(report)
}

pub fn run(out: &Path) -> Result<Value> {
    let report = report()?;
    let bytes = serde_json::to_vec(&report)?;
    store::put(&out.join("controls.json"), &bytes)?;
    Ok(report)
}
