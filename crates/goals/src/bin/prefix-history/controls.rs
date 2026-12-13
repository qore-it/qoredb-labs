//! Real negative tests for the prefix protocol.

use crate::format::{self, AcceptedFrame, Frame};
use crate::guard;
use crate::model::{self, Op, Root};
use crate::publish::Successor;
use crate::store::{self, Cat, Layout, Ledger, REQUIRED, VOTERS};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn probe(root: &Path, name: &str) -> Result<PathBuf> {
    let base = root.join("controls");
    store::ensure_dir(&base)?;
    let dir = base.join(name);
    store::fresh(&dir)?;
    Ok(dir)
}

struct Seed {
    base_sha256: String,
    root: Root,
    frame: Frame,
}

fn seed(dir: &Path, layout: Layout) -> Result<Seed> {
    let base = Root::base();
    let base_sha256 = base.state_sha256();
    let intent = model::common().remove(0);
    let mut root = base.clone();
    let entries = root.commit(std::slice::from_ref(&intent));
    let frame = Frame::seal(layout, 1, &base_sha256, vec![intent], entries, &root);
    let mut ledger = Ledger::default();
    format::write_frame(dir, layout, &frame, Some(&root), VOTERS, &mut ledger)?;
    format::install(dir, layout, &frame, Some(&root), &mut ledger)?;
    Ok(Seed {
        base_sha256,
        root,
        frame,
    })
}

fn second(layout: Layout, seed: &Seed, op: Op) -> Result<(Frame, Root)> {
    let mut root = seed.root.clone();
    let intent = model::seal(2, 12, op, model::SERVER_KEY);
    let entries = root.commit(std::slice::from_ref(&intent));
    let frame = Frame::seal(layout, 2, &seed.frame.digest, vec![intent], entries, &root);
    Ok((frame, root))
}

fn directory_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_file() {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

pub fn run(root: &Path) -> Result<(Value, Value)> {
    let mut ledger = Ledger::default();

    let dir = probe(root, "clobber")?;
    let clobber_refused = store::fresh(&dir).is_err();

    let dir = probe(root, "writer-lock")?;
    store::lock(&dir.join("lock"), "first")?;
    let writer_lock_refused = store::lock(&dir.join("lock"), "second").is_err();
    let single_writer = store::read(&dir.join("lock"))? == b"first";

    let dir = probe(root, "wrong-parent")?;
    let seed_one = seed(&dir, Layout::Solo)?;
    let (frame_two, root_two) = second(Layout::Solo, &seed_one, model::common().remove(1).op)?;
    let mut wrong = frame_two.clone();
    wrong.prev = seed_one.base_sha256.clone();
    let wrong = wrong.reseal();
    format::write_frame(
        &dir,
        Layout::Solo,
        &wrong,
        Some(&root_two),
        REQUIRED,
        &mut ledger,
    )?;
    let wrong_parent =
        format::history(&dir, Layout::Solo, None, &seed_one.base_sha256, &mut ledger)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
    let wrong_parent_refused = wrong_parent.contains("wrong-parent");

    let dir = probe(root, "stale-policy")?;
    let seed_one = seed(&dir, Layout::Solo)?;
    let (frame_two, root_two) = second(Layout::Solo, &seed_one, model::common().remove(1).op)?;
    let mut stale = frame_two;
    stale.policy = store::STALE_POLICY;
    let stale = stale.reseal();
    format::write_frame(
        &dir,
        Layout::Solo,
        &stale,
        Some(&root_two),
        REQUIRED,
        &mut ledger,
    )?;
    let stale_policy_error =
        format::history(&dir, Layout::Solo, None, &seed_one.base_sha256, &mut ledger)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
    let stale_policy_refused = stale_policy_error.contains("stale-policy");

    let dir = probe(root, "unauthorized")?;
    let seed_one = seed(&dir, Layout::Solo)?;
    let op = model::common().remove(1).op;
    let mut root_two = seed_one.root.clone();
    let intent = model::seal(2, 12, op, model::UNKNOWN_KEY);
    let entries = root_two.commit(std::slice::from_ref(&intent));
    let hostile = Frame::seal(
        Layout::Solo,
        2,
        &seed_one.frame.digest,
        vec![intent],
        entries,
        &root_two,
    );
    format::write_frame(
        &dir,
        Layout::Solo,
        &hostile,
        Some(&root_two),
        REQUIRED,
        &mut ledger,
    )?;
    let unauthorized_error =
        format::history(&dir, Layout::Solo, None, &seed_one.base_sha256, &mut ledger)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
    let unauthorized_refused = unauthorized_error.contains("unauthorized");

    let dir = probe(root, "minority")?;
    let seed_one = seed(&dir, Layout::Solo)?;
    let (frame_two, root_two) = second(Layout::Solo, &seed_one, model::common().remove(1).op)?;
    format::write_frame(
        &dir,
        Layout::Solo,
        &frame_two,
        Some(&root_two),
        1,
        &mut ledger,
    )?;
    let (accepted, rejects) =
        format::history(&dir, Layout::Solo, None, &seed_one.base_sha256, &mut ledger)?;
    let minority_not_authority = accepted.len() == 1 && rejects.insufficient > 0;

    let dir = probe(root, "incomplete-image")?;
    let seed_one = seed(&dir, Layout::Image)?;
    for voter in 0..VOTERS {
        let path = format::stored_path(&store::voter(&dir, voter), Layout::Image, &seed_one.frame);
        let mut stored: format::Stored = serde_json::from_slice(&std::fs::read(&path)?)?;
        stored.image.as_mut().ok_or("image")?.through = 0;
        std::fs::write(&path, serde_json::to_vec(&stored)?)?;
    }
    let (accepted, rejects) = format::history(
        &dir,
        Layout::Image,
        None,
        &seed_one.base_sha256,
        &mut ledger,
    )?;
    let incomplete_coverage_refused = accepted.is_empty() && rejects.corrupt >= VOTERS as u64;

    let dir = probe(root, "split")?;
    let seed_one = seed(&dir, Layout::Log)?;
    let mut root_a = seed_one.root.clone();
    let intent_a = model::seal(2, 12, model::common().remove(1).op, model::SERVER_KEY);
    let entries_a = root_a.commit(std::slice::from_ref(&intent_a));
    let frame_a = Frame::seal(
        Layout::Log,
        2,
        &seed_one.frame.digest,
        vec![intent_a],
        entries_a,
        &root_a,
    );
    let mut root_b = seed_one.root.clone();
    let intent_b = model::seal(
        2,
        12,
        Op::Observe {
            key: "hot".to_string(),
        },
        model::SERVER_KEY,
    );
    let entries_b = root_b.commit(std::slice::from_ref(&intent_b));
    let frame_b = Frame::seal(
        Layout::Log,
        2,
        &seed_one.frame.digest,
        vec![intent_b],
        entries_b,
        &root_b,
    );
    format::write_one(
        &store::voter(&dir, 0),
        Layout::Log,
        &frame_a,
        None,
        &mut ledger,
        Cat::Frame,
    )?;
    format::write_one(
        &store::voter(&dir, 1),
        Layout::Log,
        &frame_a,
        None,
        &mut ledger,
        Cat::Frame,
    )?;
    format::write_one(
        &store::voter(&dir, 1),
        Layout::Log,
        &frame_b,
        None,
        &mut ledger,
        Cat::Frame,
    )?;
    format::write_one(
        &store::voter(&dir, 2),
        Layout::Log,
        &frame_b,
        None,
        &mut ledger,
        Cat::Frame,
    )?;
    let split_error = format::history(&dir, Layout::Log, None, &seed_one.base_sha256, &mut ledger)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();
    let split_refused = split_error.contains("incompatible majorities");

    let dir = probe(root, "premature")?;
    store::put(&dir.join("expected.json"), b"{}")?;
    let premature_output_refused = guard::refuse_premature(&dir).is_err();

    let dir = probe(root, "exposure")?;
    store::ensure_dir(&dir.join("client"))?;
    store::put(&dir.join("client/reply.json"), b"{}")?;
    let exposure_refused =
        guard::refuse_premature(&dir).is_err() && guard::exposure_guard(false, true, true).is_err();

    let dir = probe(root, "partial-install")?;
    let seed_one = seed(&dir, Layout::Solo)?;
    let (frame_two, root_two) = second(Layout::Solo, &seed_one, model::common().remove(1).op)?;
    format::write_frame(
        &dir,
        Layout::Solo,
        &frame_two,
        Some(&root_two),
        VOTERS,
        &mut ledger,
    )?;
    let accepted = vec![
        AcceptedFrame {
            frame: seed_one.frame.clone(),
            votes: VOTERS,
            root: seed_one.root.clone(),
        },
        AcceptedFrame {
            frame: frame_two,
            votes: VOTERS,
            root: root_two,
        },
    ];
    let check = format::reconcile_install(
        &dir,
        Layout::Solo,
        &accepted,
        &seed_one.base_sha256,
        &mut ledger,
    )?;
    let repaired = check.repaired == 1;
    let installed_dir = dir.join("installed/decisions");
    let mut records = directory_files(&installed_dir)?;
    let first_record = records.remove(0);
    let original = std::fs::read(&first_record)?;
    let mut corrupt = original.clone();
    let middle = corrupt.len() / 2;
    corrupt[middle] ^= 0x01;
    store::put(&first_record, &corrupt)?;
    let corrupt_refused = format::installed_frames(&dir, Layout::Solo, &mut ledger).is_err();
    store::put(&first_record, &original)?;
    let restored = format::reconcile_install(
        &dir,
        Layout::Solo,
        &accepted,
        &seed_one.base_sha256,
        &mut ledger,
    )?;
    std::fs::remove_dir_all(&installed_dir)?;
    let rebuilt = format::reconcile_install(
        &dir,
        Layout::Solo,
        &accepted,
        &seed_one.base_sha256,
        &mut ledger,
    )?;
    let partial_installation_repaired =
        repaired && corrupt_refused && restored.repaired == 0 && rebuilt.repaired == 2;

    let dir = probe(root, "beyond")?;
    let seed_one = seed(&dir, Layout::Solo)?;
    let (frame_two, root_two) = second(Layout::Solo, &seed_one, model::common().remove(1).op)?;
    format::install(&dir, Layout::Solo, &frame_two, Some(&root_two), &mut ledger)?;
    let beyond_refused = format::reconcile_install(
        &dir,
        Layout::Solo,
        &[AcceptedFrame {
            frame: seed_one.frame.clone(),
            votes: VOTERS,
            root: seed_one.root.clone(),
        }],
        &seed_one.base_sha256,
        &mut ledger,
    )
    .is_err();

    let left = model::common().remove(0);
    let unknown = model::seal(
        1,
        11,
        Op::Add {
            key: "hot".to_string(),
            delta: 10,
        },
        model::UNKNOWN_KEY,
    );
    let mut outcome = Root::base();
    outcome.commit(&[left]);
    let authorized_applied = outcome.through == 1;
    let unknown_refused = guard::admit(&unknown, &[model::SERVER_KEY, model::CLIENT_KEY]).is_err()
        && outcome.through == 1;

    let mut retry_root = Root::base();
    let retry_intent = model::seal(
        1,
        11,
        Op::Add {
            key: "hot".to_string(),
            delta: 10,
        },
        model::SERVER_KEY,
    );
    retry_root.commit(std::slice::from_ref(&retry_intent));
    let changed = model::seal(
        1,
        11,
        Op::Add {
            key: "hot".into(),
            delta: 11,
        },
        model::SERVER_KEY,
    );
    let exact_retry_identity = retry_root
        .retry(&retry_intent)
        .is_ok_and(|answer| answer.detail == "add:hot=10")
        && retry_root.retry(&changed) == Err("retry mismatch")
        && retry_root.feed.len() == 1
        && retry_root.answer(12).is_none();

    let base = Root::base();
    let base_sha256 = base.state_sha256();
    let build = |op: Op, id: u64| -> (Frame, Root) {
        let mut root = base.clone();
        let intent = model::seal(1, id, op, model::SERVER_KEY);
        let entries = root.commit(std::slice::from_ref(&intent));
        let frame = Frame::seal(Layout::Solo, 1, &base_sha256, vec![intent], entries, &root);
        (frame, root)
    };
    let (predecessor_a, root_a) = build(
        Op::Add {
            key: "hot".to_string(),
            delta: 7,
        },
        21,
    );
    let (predecessor_b, _) = build(
        Op::Add {
            key: "hot".to_string(),
            delta: 1,
        },
        22,
    );
    let members = vec![model::seal(
        2,
        24,
        Op::Add {
            key: "hot".into(),
            delta: 7,
        },
        model::SERVER_KEY,
    )];
    let mut next = root_a.clone();
    let entries = next.commit(&members);
    let published = Frame::seal(
        Layout::Solo,
        2,
        &predecessor_a.digest,
        members.clone(),
        entries.clone(),
        &next,
    );
    let successor = Successor {
        schema: "qoredb-prefix/successor/v1".to_string(),
        parent_state: root_a.state_sha256(),
        parent_feed: root_a.feed_sha256(),
        positions: vec![2],
        members,
        entries,
        state: next.state_sha256(),
    };
    let changed_predecessor_invalidated = guard::revalidate(&successor, &predecessor_a, &published)
        && !guard::revalidate(&successor, &predecessor_b, &published);

    let controls = json!({
        "schema": "qoredb-prefix/controls/v1",
        "clobber_refused": clobber_refused,
        "writer_lock_refused": writer_lock_refused,
        "single_writer": single_writer,
        "wrong_parent_refused": wrong_parent_refused,
        "stale_policy_refused": stale_policy_refused,
        "unauthorized_refused": unauthorized_refused,
        "minority_not_authority": minority_not_authority,
        "incomplete_coverage_refused": incomplete_coverage_refused,
        "split_refused": split_refused,
        "premature_output_refused": premature_output_refused,
        "partial_exposure_refused": exposure_refused,
        "partial_installation_repaired": partial_installation_repaired,
        "installation_beyond_authority_refused": beyond_refused,
        "authorized_and_unknown_distinct": authorized_applied && unknown_refused,
        "changed_predecessor_invalidated": changed_predecessor_invalidated,
        "exact_retry_identity": exact_retry_identity,
        "evidence": {
            "wrong_parent": wrong_parent,
            "stale_policy": stale_policy_error,
            "unauthorized": unauthorized_error,
            "split": split_error,
            "corrupt_records": rejects.corrupt,
        },
        "controls_sha256": String::new(),
    });
    let mut controls = controls;
    let digest = qoredb_goals::canonical::sha256_hex(&serde_json::to_vec(&json!({
        "clobber_refused": controls["clobber_refused"],
        "writer_lock_refused": controls["writer_lock_refused"],
        "wrong_parent_refused": controls["wrong_parent_refused"],
        "stale_policy_refused": controls["stale_policy_refused"],
        "unauthorized_refused": controls["unauthorized_refused"],
        "minority_not_authority": controls["minority_not_authority"],
        "incomplete_coverage_refused": controls["incomplete_coverage_refused"],
        "split_refused": controls["split_refused"],
        "premature_output_refused": controls["premature_output_refused"],
        "partial_exposure_refused": controls["partial_exposure_refused"],
        "partial_installation_repaired": controls["partial_installation_repaired"],
        "installation_beyond_authority_refused": controls["installation_beyond_authority_refused"],
        "authorized_and_unknown_distinct": controls["authorized_and_unknown_distinct"],
        "changed_predecessor_invalidated": controls["changed_predecessor_invalidated"],
        "exact_retry_identity": controls["exact_retry_identity"],
        "ledger": ledger,
    }))?);
    controls["controls_sha256"] = json!(digest);
    store::put(&root.join("controls.json"), &serde_json::to_vec(&controls)?)?;
    let summary = json!({
        "checks": controls.clone(),
        "all_refusals_held": controls["clobber_refused"] == json!(true)
            && controls["writer_lock_refused"] == json!(true)
            && controls["wrong_parent_refused"] == json!(true)
            && controls["stale_policy_refused"] == json!(true)
            && controls["unauthorized_refused"] == json!(true)
            && controls["minority_not_authority"] == json!(true)
            && controls["incomplete_coverage_refused"] == json!(true)
            && controls["split_refused"] == json!(true)
            && controls["premature_output_refused"] == json!(true)
            && controls["partial_exposure_refused"] == json!(true)
            && controls["partial_installation_repaired"] == json!(true)
            && controls["installation_beyond_authority_refused"] == json!(true)
            && controls["authorized_and_unknown_distinct"] == json!(true)
            && controls["changed_predecessor_invalidated"] == json!(true)
            && controls["exact_retry_identity"] == json!(true),
    });
    Ok((controls, summary))
}
