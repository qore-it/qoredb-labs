use super::*;
use crate::frame::Frame;
use crate::model::{self, Op, SERVER_KEY};
use std::fs;

fn temporary() -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "qoredb-prefix-format-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn wave(layout: Layout, intent: &Intent, root: &mut Root, prev: &str) -> Frame {
    let mut next = root.clone();
    let entries = next.commit(std::slice::from_ref(intent));
    let frame = Frame::seal(layout, 1, prev, vec![intent.clone()], entries, &next);
    *root = next;
    frame
}

#[test]
fn frames_are_content_bound_and_reject_stale_or_unknown_work() {
    let mut root = Root::base();
    let intent = model::seal(
        1,
        11,
        Op::Add {
            key: "hot".into(),
            delta: 10,
        },
        SERVER_KEY,
    );
    let frame = wave(Layout::Solo, &intent, &mut root, "base");
    assert!(frame.verify(Layout::Solo, "base").is_ok());
    assert_eq!(frame.verify(Layout::Solo, "other"), Err("wrong-parent"));
    let mut stale = frame.clone();
    stale.policy = store::STALE_POLICY;
    let stale = stale.reseal();
    assert_eq!(stale.verify(Layout::Solo, "base"), Err("stale-policy"));
    let unknown = model::seal(
        1,
        11,
        Op::Add {
            key: "hot".into(),
            delta: 10,
        },
        model::UNKNOWN_KEY,
    );
    let mut hostile = frame.clone();
    hostile.members[0] = unknown;
    let hostile = hostile.reseal();
    assert_eq!(hostile.verify(Layout::Solo, "base"), Err("unauthorized"));
}

#[test]
fn solo_install_is_repaired_from_a_prefix_and_never_trusts_extra_work() {
    let dir = temporary();
    let mut root = Root::base();
    let base = root.state_sha256();
    let first = model::seal(
        1,
        11,
        Op::Add {
            key: "hot".into(),
            delta: 10,
        },
        SERVER_KEY,
    );
    let second = model::seal(2, 12, Op::Observe { key: "hot".into() }, SERVER_KEY);
    let mut ledger = Ledger::default();
    let mut accepted = Vec::new();
    let mut prev = base.clone();
    for intent in [first, second] {
        let mut next = root.clone();
        let entries = next.commit(std::slice::from_ref(&intent));
        let frame = Frame::seal(
            Layout::Solo,
            accepted.len() as u64 + 1,
            &prev,
            vec![intent],
            entries,
            &next,
        );
        write_frame(&dir, Layout::Solo, &frame, Some(&next), VOTERS, &mut ledger).unwrap();
        install(&dir, Layout::Solo, &frame, Some(&next), &mut ledger).unwrap();
        prev = frame.digest.clone();
        accepted.push(AcceptedFrame {
            frame,
            votes: VOTERS,
            root: next.clone(),
        });
        root = next;
    }
    let check = reconcile_install(&dir, Layout::Solo, &accepted, &base, &mut ledger).unwrap();
    assert_eq!(check.repaired, 0);
    fs::remove_file(dir.join("installed/decisions/02-002.json")).unwrap();
    let check = reconcile_install(&dir, Layout::Solo, &accepted, &base, &mut ledger).unwrap();
    assert_eq!(check.repaired, 1);
    let history = history(&dir, Layout::Solo, None, &base, &mut ledger)
        .unwrap()
        .0;
    assert_eq!(history.len(), 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn log_and_image_layouts_round_trip_and_reject_incomplete_images() {
    for layout in [Layout::Log, Layout::Image] {
        let dir = temporary();
        let mut root = Root::base();
        let base = root.state_sha256();
        let intent = model::seal(
            1,
            11,
            Op::Add {
                key: "hot".into(),
                delta: 10,
            },
            SERVER_KEY,
        );
        let mut next = root.clone();
        let entries = next.commit(std::slice::from_ref(&intent));
        let frame = Frame::seal(layout, 1, &base, vec![intent], entries, &next);
        let mut ledger = Ledger::default();
        write_frame(&dir, layout, &frame, Some(&next), VOTERS, &mut ledger).unwrap();
        let (history, rejects) = history(&dir, layout, None, &base, &mut ledger).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].1, VOTERS);
        assert_eq!(rejects.insufficient, 0);
        if layout == Layout::Image {
            let path = dir.join("voters/v0").join(image_name(&frame));
            let bytes = fs::read(&path).unwrap();
            let mut broken: Stored = serde_json::from_slice(&bytes).unwrap();
            broken.image.as_mut().unwrap().through = 0;
            fs::write(&path, serde_json::to_vec(&broken).unwrap()).unwrap();
            assert!(voter_frames(&dir.join("voters/v0"), layout, &mut ledger).unwrap()[0].is_err());
        }
        root = next;
        let _ = root;
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_single_vote_is_never_authority() {
    let dir = temporary();
    let root = Root::base();
    let base = root.state_sha256();
    let intent = model::seal(
        1,
        11,
        Op::Add {
            key: "hot".into(),
            delta: 10,
        },
        SERVER_KEY,
    );
    let mut next = root.clone();
    let entries = next.commit(std::slice::from_ref(&intent));
    let frame = Frame::seal(Layout::Solo, 1, &base, vec![intent], entries, &next);
    let mut ledger = Ledger::default();
    write_frame(&dir, Layout::Solo, &frame, Some(&next), 1, &mut ledger).unwrap();
    let (history, rejects) = history(&dir, Layout::Solo, None, &base, &mut ledger).unwrap();
    assert!(history.is_empty());
    assert_eq!(rejects.insufficient, 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_repeated_log_record_is_not_a_second_voter() {
    let dir = temporary();
    let mut root = Root::base();
    let base = root.state_sha256();
    let member = model::common().remove(0);
    let entries = root.commit(std::slice::from_ref(&member));
    let frame = Frame::seal(Layout::Log, 1, &base, vec![member], entries, &root);
    let mut ledger = Ledger::default();
    for _ in 0..2 {
        write_frame(&dir, Layout::Log, &frame, None, 1, &mut ledger).unwrap();
    }
    assert!(history(&dir, Layout::Log, None, &base, &mut ledger).is_err());
    fs::remove_dir_all(dir).unwrap();
}
