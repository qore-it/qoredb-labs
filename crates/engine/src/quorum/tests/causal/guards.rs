use super::oracle::Oracle;
use super::support::*;
use super::*;
use crate::quorum::indexed::native::Policy;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

fn token_text(extra: &str) -> String {
    let mut words = Vec::new();
    for a in b'a'..=b'f' {
        for b in b'a'..=b'z' {
            words.push(format!("{}{}", char::from(a), char::from(b)));
            if words.len() == 140 {
                break;
            }
        }
        if words.len() == 140 {
            break;
        }
    }
    assert_eq!(words.len(), 140);
    let mut text = words.join(" ");
    if !extra.is_empty() {
        text.push(' ');
        text.push_str(extra);
    }
    assert!(text.len() <= 512);
    text
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

#[test]
fn early_discard_and_packed_policy_counters_differ_from_late() {
    let (mut scan, mut fixed, mut adaptive) = (0u64, 0u64, 0u64);
    for policy in [Policy::Scan, Policy::Sixteen, Policy::Adaptive] {
        let d = Domain::new();
        let mut p0 = d.open(0);
        p0.enable_online_index(Serving::Stream(policy)).unwrap();
        let mut p1 = d.open(1);
        p1.enable_online_index(Serving::Native(policy)).unwrap();
        let p2 = d.open(2);
        let net = net_from([p0, p1, p2], 3, 7, 7);
        assert!(matches!(audit(&net, 0), Err(Failure::Stale)));
        assert!(matches!(audit(&net, 1), Err(Failure::Stale)));
        assert!(matches!(terminal(&net, 0), Err(Failure::Stale)));
        let mut l = Leader::elect(d.cfg, 1, net.clone()).unwrap();

        let ids = [500u64, 501, 502, 503, 504, 505, 506, 507];
        let mut txs = l.begin_group(0, 0, &ids).unwrap();
        txs[0].put(11, 2, &token_text("")).unwrap();
        l.range(&mut txs[1], 10, 12, Select::Latest).unwrap();
        txs[1].put(200, 7, &token_text("forbidden")).unwrap();
        txs[2].insert(11, 4, &token_text("forbidden")).unwrap();
        for (i, tx) in txs.iter_mut().enumerate().skip(3) {
            tx.put(10 + i as u8, 10, &token_text("")).unwrap();
        }
        let cut = l.prepare_cut(CutMode::InlineSeal, &txs).unwrap();
        assert!(matches!(audit(&net, 0), Err(Failure::Stale)));
        assert!(matches!(audit(&net, 1), Err(Failure::Stale)));
        let batch = l.publish_cut(cut).unwrap();
        assert_eq!(
            batch.outcomes.iter().map(|d| d.verdict).collect::<Vec<_>>(),
            [
                Verdict::Committed,
                Verdict::Conflict,
                Verdict::Exists,
                Verdict::Committed,
                Verdict::Committed,
                Verdict::Committed,
                Verdict::Committed,
                Verdict::Committed,
            ]
        );
        assert_eq!(
            batch
                .outcomes
                .iter()
                .map(|d| d.receipt.sequence)
                .collect::<Vec<_>>(),
            (1..=8).collect::<Vec<_>>()
        );
        let mut oracle = Oracle::new();
        oracle.apply_outcomes(0, &txs, &batch.outcomes);
        let (mut total_bytes, mut total_tokens) = (0u64, 0u64);
        let (mut discarded_bytes, mut discarded_tokens) = (0u64, 0u64);
        for (tx, d) in txs.iter().zip(&batch.outcomes) {
            let (mut b, mut t) = (0u64, 0u64);
            for w in &tx.input.writes {
                let text = w.edit.text().unwrap();
                b += text.len() as u64;
                t += text.split_ascii_whitespace().count() as u64;
            }
            total_bytes += b;
            total_tokens += t;
            if d.verdict != Verdict::Committed {
                discarded_bytes += b;
                discarded_tokens += t;
            }
        }
        assert!(discarded_bytes > 0 && discarded_tokens > 0);
        let s = audit_ok(&net, 0).remove(0);
        let n = audit_ok(&net, 1).remove(0);
        assert!(s.early && !n.early);
        assert_eq!((s.member, n.member), (0, 1));
        assert_eq!((s.through, n.through), (8, 8));
        assert_eq!((s.policy, n.policy), (policy.code(), policy.code()));
        assert_eq!(s.transcript_bytes, n.transcript_bytes);
        assert!(s.transcript_bytes > 0);
        assert_eq!(s.reparsed_bytes, 0);
        assert_eq!(n.reparsed_bytes, n.transcript_bytes);
        assert_eq!(
            (s.feature_bytes, s.feature_tokens),
            (total_bytes, total_tokens)
        );
        assert_eq!(
            (s.discarded_bytes, s.discarded_tokens),
            (discarded_bytes, discarded_tokens)
        );
        assert_eq!(
            (n.feature_bytes, n.feature_tokens),
            (
                total_bytes - discarded_bytes,
                total_tokens - discarded_tokens
            )
        );
        assert_eq!((n.discarded_bytes, n.discarded_tokens), (0, 0));
        assert!(s.feature_bytes > n.feature_bytes);
        assert!(s.feature_tokens > n.feature_tokens);
        assert_eq!(s.packed_bytes, n.packed_bytes);
        match policy {
            Policy::Scan => {
                assert_eq!(s.packed_bytes, 0);
                scan = s.packed_bytes;
            }
            Policy::Sixteen => {
                assert!(s.packed_bytes > 1500 && s.packed_bytes <= 2048);
                fixed = s.packed_bytes;
            }
            Policy::Adaptive => {
                assert!(s.packed_bytes > 0 && s.packed_bytes <= 1536);
                adaptive = s.packed_bytes;
            }
            _ => panic!("unexpected policy"),
        }
        assert!(s.frame.starts_with(b"Q71R"));
        assert_eq!(s.frame[4], 0);
        assert_eq!(n.frame[4], 1);
        assert_eq!(s.frame[5], policy.code());
        let slen = u32::from_le_bytes(s.frame[6..10].try_into().unwrap()) as usize;
        let nlen = u32::from_le_bytes(n.frame[6..10].try_into().unwrap()) as usize;
        assert_eq!(slen, nlen);
        assert_eq!(
            &s.frame[74..74 + slen],
            &n.frame[74..74 + nlen],
            "same selected record bytes"
        );
        let seal = terminal(&net, 0).unwrap();
        assert_eq!(seal.len(), 136);
        assert!(seal.starts_with(b"Q71S"));
        assert_eq!((seal[4], seal[5]), (0, policy.code()));
        assert_eq!((seal[6], seal[7]), (0, 1));
        let digest = Sha256::digest(&s.frame);
        assert_eq!(&seal[8..72], hex(&digest).as_bytes());
        assert_eq!(&seal[72..136], l.head().digest.as_bytes());
        let q = query("forbidden", 0, 40);
        let view = view_of(&l);
        let page = rank_routed(&l, &net, 0, view, q.clone(), 64);
        oracle.assert_hits(&page, &q);
        flush(&net);

        let next = window(&l, [600, 601, 602, 603, 604, 605, 606, 607], 20, 1);
        let _pending = l.prepare_cut(CutMode::InlineSeal, &next).unwrap();
        let still0 = audit_ok(&net, 0);
        let still1 = audit_ok(&net, 1);
        assert_eq!(still0.len(), 1);
        assert_eq!(still1.len(), 1);
        assert_eq!(still0[0].frame, s.frame);
        assert_eq!(still1[0].frame, n.frame);
        assert_eq!(terminal(&net, 0).unwrap(), seal);
    }
    assert_eq!(scan, 0);
    assert!(fixed > scan);
    assert!(adaptive > scan && adaptive < fixed);
}

fn duplicate(src: &Path, dst: &Path) {
    fs::create_dir(dst).unwrap();
    for item in fs::read_dir(src).unwrap() {
        let item = item.unwrap();
        let target = dst.join(item.file_name());
        if item.file_type().unwrap().is_dir() {
            duplicate(&item.path(), &target);
        } else {
            fs::copy(item.path(), target).unwrap();
        }
    }
}

struct OfferResult {
    transcript: u64,
    frame: Option<Vec<u8>>,
    verdict: Verdict,
    discarded_bytes: u64,
    discarded_tokens: u64,
}

fn run_offer(root: &Path, cfg: Config, race: bool) -> OfferResult {
    let peers = std::array::from_fn(|i| {
        let mut r = Replica::open(&root.join(i.to_string()), cfg, i as u8).unwrap();
        r.use_closure(Closure::Carry).unwrap();
        if i < 2 {
            r.enable_online_index(Serving::Stream(Policy::Adaptive))
                .unwrap();
        }
        Mutex::new(r)
    });
    let net = TestNet {
        peers: Arc::new(peers),
        mask: 3,
        accept: 7,
        learn: 7,
    };
    let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
    let ids = [10u64, 11, 12, 13, 14, 15, 16, 17];
    let mut txs = l.begin_group(0, 0, &ids).unwrap();
    l.point(&mut txs[0], 1, Select::Latest).unwrap();
    txs[0].put(10, 10, "alpha speculative unique").unwrap();
    for (i, tx) in txs.iter_mut().enumerate().skip(1) {
        tx.put(
            10 + i as u8,
            20 + i as i64,
            &format!("committed shared item{i}"),
        )
        .unwrap();
    }
    let transcript: u64 = txs
        .iter()
        .map(|t| {
            serde_json::to_vec(&serde_json::to_value(&t.input).unwrap())
                .unwrap()
                .len() as u64
        })
        .sum();
    let cut = l.prepare_cut(CutMode::InlineSeal, &txs).unwrap();
    assert!(matches!(audit(&net, 0), Err(Failure::Stale)));
    assert!(matches!(audit(&net, 1), Err(Failure::Stale)));
    let mut oracle = Oracle::new();
    if race {
        let write = branches::Write {
            key: 1,
            time: 5,
            edit: Edit::Put("9".into()),
        };
        let receipt = l.commit(&write_command(view_of(&l), 9)).unwrap();
        assert_eq!(receipt.sequence, 1);
        oracle.apply(0, 1, 9, std::slice::from_ref(&write));
        flush(&net);
    }
    let batch = l.publish_cut(cut).unwrap();
    assert_eq!(
        batch.outcomes[0].verdict,
        if race {
            Verdict::Conflict
        } else {
            Verdict::Committed
        }
    );
    assert_eq!(batch.outcomes[0].receipt.sequence, if race { 2 } else { 1 });
    oracle.apply_outcomes(0, &txs, &batch.outcomes);
    let view = view_of(&l);
    for text in ["alpha", "speculative", "committed", "shared"] {
        let q = query(text, 0, 40);
        if race {
            let page = read_page(&l, 0, view.clone(), q.clone(), None, 64).unwrap();
            oracle.assert_hits(&page, &q);
        } else {
            let page = rank_routed(&l, &net, 0, view.clone(), q.clone(), 64);
            oracle.assert_hits(&page, &q);
        }
    }
    let mut text_bytes = 0u64;
    let mut text_tokens = 0u64;
    for w in &txs[0].input.writes {
        let text = w.edit.text().unwrap();
        text_bytes += text.len() as u64;
        text_tokens += text.split_ascii_whitespace().count() as u64;
    }
    if race {
        for member in 0..2 {
            assert_eq!(
                native_queries(&net, member),
                None,
                "predecessor retires {member}"
            );
            assert!(matches!(audit(&net, member), Err(Failure::Unavailable)));
        }
        OfferResult {
            transcript,
            frame: None,
            verdict: batch.outcomes[0].verdict,
            discarded_bytes: 0,
            discarded_tokens: 0,
        }
    } else {
        let audits = audit_ok(&net, 0);
        assert_eq!(audits.len(), 1);
        let c = &audits[0];
        assert!(c.early);
        assert_eq!(c.member, 0);
        assert_eq!(c.through, 8);
        assert_eq!(c.reparsed_bytes, 0);
        assert_eq!(c.transcript_bytes, transcript);
        assert_eq!((c.discarded_bytes, c.discarded_tokens), (0, 0));
        assert!(text_bytes > 0 && text_tokens > 0);
        OfferResult {
            transcript: c.transcript_bytes,
            frame: Some(c.frame.clone()),
            verdict: batch.outcomes[0].verdict,
            discarded_bytes: c.discarded_bytes,
            discarded_tokens: c.discarded_tokens,
        }
    }
}

#[test]
fn same_real_offer_with_changed_verdict_serves_only_actual_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("base");
    let changed = tmp.path().join("changed");
    let cfg = bootstrap(&base, Design::Complete, [0, 1, 2]).unwrap();
    duplicate(&base, &changed);
    let first = run_offer(&base, cfg, false);
    let second = run_offer(&changed, cfg, true);
    assert_eq!(
        first.transcript, second.transcript,
        "same offered transcript"
    );
    assert_eq!(
        (first.verdict, second.verdict),
        (Verdict::Committed, Verdict::Conflict)
    );
    assert!(first.frame.is_some());
    assert!(
        second.frame.is_none(),
        "stale predecessor never exports a frame"
    );
    assert_eq!((first.discarded_bytes, first.discarded_tokens), (0, 0));
}

struct Tamper(TestNet);

impl Network for Tamper {
    fn send(&self, id: u8, packet: &Packet) -> Option<Response> {
        let mut response = self.0.send(id, packet)?;
        if id == 1
            && let Ok(Value::Certified(_, plan)) = &mut response.value
        {
            plan.outcomes[0].verdict = Verdict::Conflict;
        }
        Some(response)
    }
}

#[test]
fn tampered_publish_reply_cannot_commit_or_export_an_unverified_body() {
    let d = Domain::new();
    let base = d.net(3, 7, 7, Some(Serving::Stream(Policy::Adaptive)));
    let mut leader = Leader::elect(d.cfg, 1, Tamper(base.clone())).unwrap();
    let txs = window(&leader, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
    let cut = leader.prepare_cut(CutMode::InlineSeal, &txs).unwrap();
    assert!(matches!(audit(&base, 0), Err(Failure::Stale)));
    assert!(matches!(audit(&base, 1), Err(Failure::Stale)));
    assert_eq!(leader.publish_cut(cut), Err(Failure::Unknown));
    assert_eq!(leader.head().slot, 0);
    assert_eq!(leader.read(0, Read::View(0, None)), Err(Failure::Unknown));
    for member in 0..2 {
        assert_eq!(native_queries(&base, member), Some(0));
        assert!(matches!(audit(&base, member), Err(Failure::Stale)));
        assert!(matches!(terminal(&base, member), Err(Failure::Stale)));
    }
}
