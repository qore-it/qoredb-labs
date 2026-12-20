use super::*;
use order::causal as data;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

const DOMAIN: [u8; 16] = [7; 16];

fn expected() -> &'static Expected {
    static CACHE: OnceLock<Expected> = OnceLock::new();
    CACHE.get_or_init(|| Expected::build(DOMAIN).unwrap())
}

fn data_for(shape: Shape) -> &'static ShapeData {
    &expected().shapes[shape_index(shape).unwrap()]
}

fn slot(arm: data::Arm) -> usize {
    policy_index(arm.policy().unwrap()).unwrap()
}

fn edit(kind: &str, text: &str) -> Value {
    let mut fields = serde_json::Map::new();
    fields.insert(kind.to_owned(), json!(text));
    Value::Object(fields)
}

#[test]
fn feature_text_counts_put_and_restore_only() {
    assert_eq!(edit_text(&edit("Put", "one two")).unwrap(), Some("one two"));
    assert_eq!(
        edit_text(&edit("Restore", " three ")).unwrap(),
        Some(" three ")
    );
    assert_eq!(edit_text(&edit("Delete", "old")).unwrap(), None);
    assert_eq!(edit_text(&json!("Denied")).unwrap(), None);
    assert_eq!(edit_text(&json!("Erased")).unwrap(), None);
    assert!(edit_text(&json!({"Unexpected":"x"})).is_err());
    assert!(edit_text(&json!({"Put":3})).is_err());
}

#[test]
fn cached_counts_match_history_policy_and_packed_layout() {
    let guarded = data_for(Shape::Guarded);
    let reply = data_for(Shape::Reply);
    assert!(
        guarded
            .windows
            .iter()
            .all(|w| w.transcript > 0 && w.committed_docs > 0)
    );
    assert!(
        guarded
            .windows
            .iter()
            .any(|w| w.all_bytes > w.committed_bytes)
    );
    assert!(
        guarded
            .windows
            .iter()
            .any(|w| w.all_tokens > w.committed_tokens)
    );
    assert!(
        reply
            .windows
            .iter()
            .all(|w| w.all_bytes == w.committed_bytes)
    );
    assert!(
        reply
            .windows
            .iter()
            .all(|w| w.all_tokens == w.committed_tokens)
    );
    for shape in [Shape::Guarded, Shape::Reply] {
        let sd = data_for(shape);
        let h = history::waves::expected(DOMAIN, shape).unwrap();
        assert_eq!(
            sd.modes.iter().map(|m| m.policy).collect::<Vec<_>>(),
            vec![0, 16, 255]
        );
        for mode in &sd.modes {
            let result = oracle::expected(&h, mode.policy).unwrap();
            for (g, trailer) in result.trailers.iter().enumerate() {
                let window = sd.windows[g];
                assert_eq!(u64::from(trailer[0]), window.committed_docs);
                assert_eq!(
                    packed(trailer, window.committed_docs).unwrap(),
                    mode.packed[g]
                );
                assert_eq!(
                    mode.packed[g],
                    u64::try_from(trailer.len() - 1 - 3 * usize::from(trailer[0]) - 24).unwrap()
                );
                check_widths(widths(trailer).unwrap(), mode.policy).unwrap();
            }
            for (member, image) in mode.files.iter().enumerate() {
                assert_eq!(image.sha256, sha256_hex(&image.bytes));
                assert_eq!(
                    image.bytes.len() as u64,
                    image.frames.iter().map(|f| f.bytes).sum::<u64>() + SEAL as u64
                );
                let mut offset = 0usize;
                for frame in &image.frames {
                    let end = offset + frame.bytes as usize;
                    assert_eq!(&image.bytes[offset..offset + 4], b"Q71R");
                    assert_eq!(image.bytes[offset + 4], member as u8);
                    assert_eq!(image.bytes[offset + 5], mode.policy);
                    assert_eq!(sha256_hex(&image.bytes[offset..end]), frame.sha256);
                    offset = end;
                }
                assert_eq!(image.bytes.len() - offset, SEAL);
                assert_eq!(&image.bytes[offset..offset + 4], b"Q71S");
                assert_eq!(image.bytes[offset + 4], member as u8);
                assert_eq!(image.bytes[offset + 5], mode.policy);
            }
        }
    }
    let guarded = data_for(Shape::Guarded);
    let early = extra(Shape::Guarded, data::Arm::EarlyScan);
    let late = extra(Shape::Guarded, data::Arm::LateScan);
    for (g, &window) in guarded.windows.iter().enumerate() {
        let eb = &early.builds.as_ref().unwrap()[0][g];
        let lb = &late.builds.as_ref().unwrap()[1][g];
        assert_eq!(eb.reparsed_bytes, 0);
        assert_eq!(lb.reparsed_bytes, window.transcript);
        assert_eq!(eb.feature_bytes, window.all_bytes);
        assert_eq!(
            eb.discarded_bytes,
            window.all_bytes - window.committed_bytes
        );
        assert_eq!(lb.feature_bytes, window.committed_bytes);
        assert_eq!(lb.discarded_bytes, 0);
        assert_eq!(lb.discarded_tokens, 0);
    }
}

fn zero() -> String {
    ZERO.to_owned()
}

fn mark(member: u8) -> Value {
    json!({"member":member,"ledger_sequence":1,"vote_bytes":1,"installed":0,"pending":0,
        "proof_through":0,"carried":8,"folds":0,"seals":0,"open_handles":0,"retired":0,"retire_ns":0})
}

fn totals(member: u8) -> Value {
    json!({"member":member,"ledger_end":0,"ledger_bytes":0,"ledger_growth":0,"projection_growth":0,
        "catalog_commits":0,"owner_commits":0,"installed":0,"proof_through":0,"folds":0,"seals":0,
        "active_files":[],"retired":0,"retire_ns":0})
}

fn reading() -> Value {
    json!({"ledger":0,"projection":0,"blocks":0,"block_bytes":0,"postings":0,"installed":0,
        "proof_through":0,"catalog_commits":0,"owner_commits":0})
}

fn observation() -> Value {
    json!({"capture":null,"sync_end_ns":null,"checked_ns":1,"audit":[mark(0),mark(1)]})
}

fn stamp(member: u8, g: usize, record: &str) -> Value {
    json!({"member":member,"offered_at":g as u64 * 8,"accepted_through":(g as u64 + 1) * 8,
        "applied_through":(g as u64 + 1) * 8,"body_bytes":0,"body_sha256":ZERO,
        "page_sha256":ZERO,"record_sha256":record,"stage_ns":100,"bind_ns":100,
        "activate_ns":1,"points":0,"follows":0,"point_bytes":0,"follow_bytes":0})
}

fn ranking() -> Value {
    json!([[[], []], [[], []], [[[1]], []]])
}

fn sample(shape: Shape) -> order::lifecycle::Sample {
    let record = data_for(shape).records_sha.clone();
    let shape_name = match shape {
        Shape::Guarded => "Guarded",
        Shape::Reply => "Reply",
        _ => panic!("unsupported shape"),
    };
    let voters = [
        [
            stamp(0, 0, &record[0]),
            stamp(0, 1, &record[1]),
            stamp(0, 2, &record[2]),
        ],
        [
            stamp(1, 0, &record[0]),
            stamp(1, 1, &record[1]),
            stamp(1, 2, &record[2]),
        ],
    ];
    let value = json!({
        "arm":{"frontier":false,"passive":false},
        "base":{
            "case":{"arm":"base","path":"View","repeat":0,"shape":shape_name,"pending":false},
            "history":{
                "case":{"repeat":0,"path":"InlineSeal","shape":shape_name},
                "wire_sha256":zero(),"start_ns":0,"steps":[],"abandoned_ns":1,
                "drained_ns":1,"reopen_ns":1,"totals":[totals(0),totals(1)],"copies":[],
                "cuts":[],"recovered":[],"views_sha256":zero(),"reopened_views_sha256":zero(),
                "live_retries_sha256":zero(),"retry":[],"reopened_head":zero()
            },
            "records":record,"rounds":[],"frames":[],"voters":voters,
            "readback":[
                {"member":0,"values":0,"payload_bytes":0,"input_bytes":0,"input_sha256":zero()},
                {"member":1,"values":0,"payload_bytes":0,"input_bytes":0,"input_sha256":zero()}
            ],
            "startup_ns":1,"cpu_ns":1,"audit_ns":1
        },
        "receipts":[observation(),observation(),observation()],
        "drained":[[reading(),reading()],[reading(),reading()],[reading(),reading()]],
        "mailbox_bytes":0,"ranking":ranking(),"groups":[[0,0],[0,0],[0,0]],
        "search_ns":[[1,1],[1,1],[1,1]]
    });
    serde_json::from_value(value).unwrap()
}

fn extra(shape: Shape, arm: data::Arm) -> data::Extra {
    let sd = data_for(shape);
    let policy = arm.policy();
    let early = arm.early();
    let builds = policy.map(|policy| {
        let mode = &sd.modes[policy_index(policy).unwrap()];
        std::array::from_fn(|member| {
            std::array::from_fn(|g| {
                let window = sd.windows[g];
                let (feature_bytes, feature_tokens, discarded_bytes, discarded_tokens) = if early {
                    (
                        window.all_bytes,
                        window.all_tokens,
                        window.all_bytes - window.committed_bytes,
                        window.all_tokens - window.committed_tokens,
                    )
                } else {
                    (window.committed_bytes, window.committed_tokens, 0, 0)
                };
                let frame = &mode.files[member].frames[g];
                data::Build {
                    member: member as u8,
                    through: ((g + 1) * 8) as u64,
                    early,
                    policy,
                    transcript_bytes: window.transcript,
                    reparsed_bytes: if early { 0 } else { window.transcript },
                    feature_bytes,
                    feature_tokens,
                    discarded_bytes,
                    discarded_tokens,
                    packed_bytes: mode.packed[g],
                    frame_bytes: frame.bytes,
                    frame_sha256: frame.sha256.clone(),
                    feature_ns: 1,
                    encode_ns: 1,
                }
            })
        })
    });
    data::Extra {
        arm,
        builds,
        current_hits: ranking().get(2).unwrap().clone(),
        queries: if policy.is_some() { [2, 0] } else { [0, 0] },
        current_ns: [1, 1],
        starts_ns: [1, 1],
        rank_trace: Vec::new(),
    }
}

fn files(root: &Path, i: usize, shape: Shape, arm: data::Arm) {
    let sd = data_for(shape);
    let mode = &sd.modes[slot(arm)];
    for (member, image) in mode.files.iter().enumerate() {
        fs::write(
            root.join(format!("selected-{i:03}-{member}.q71")),
            &image.bytes,
        )
        .unwrap();
    }
}

fn check(root: &Path, s: &order::lifecycle::Sample, x: &data::Extra) -> Result<()> {
    let mut ids = std::collections::BTreeSet::new();
    expected().check(root, 0, s, x, &mut ids)
}

#[test]
fn valid_native_and_control_evidence_pass_and_controls_have_no_overlay() {
    let dir = tempfile::tempdir().unwrap();
    for (shape, arm) in [
        (Shape::Guarded, data::Arm::EarlyScan),
        (Shape::Reply, data::Arm::LateFixed),
        (Shape::Guarded, data::Arm::LateAdaptive),
    ] {
        files(dir.path(), 0, shape, arm);
        check(dir.path(), &sample(shape), &extra(shape, arm)).unwrap();
    }
    let control = tempfile::tempdir().unwrap();
    for arm in [data::Arm::View, data::Arm::Index] {
        check(
            control.path(),
            &sample(Shape::Reply),
            &extra(Shape::Reply, arm),
        )
        .unwrap();
        let mut bad = extra(Shape::Reply, arm);
        bad.builds = Some(extra(Shape::Guarded, data::Arm::EarlyScan).builds.unwrap());
        assert!(check(control.path(), &sample(Shape::Reply), &bad).is_err());
    }
    let forged = extra(Shape::Reply, data::Arm::View);
    fs::write(control.path().join("selected-000-0.q71"), b"x").unwrap();
    assert!(check(control.path(), &sample(Shape::Reply), &forged).is_err());
}

#[test]
fn forged_counts_policy_and_missing_or_changed_file_fail() {
    let shape = Shape::Guarded;
    let arm = data::Arm::EarlyScan;
    let dir = tempfile::tempdir().unwrap();
    files(dir.path(), 0, shape, arm);
    check(dir.path(), &sample(shape), &extra(shape, arm)).unwrap();
    let mutations: [fn(&mut data::Extra); 9] = [
        |x| x.builds.as_mut().unwrap()[0][0].transcript_bytes += 1,
        |x| x.builds.as_mut().unwrap()[1][1].reparsed_bytes = 1,
        |x| x.builds.as_mut().unwrap()[0][2].feature_bytes += 1,
        |x| x.builds.as_mut().unwrap()[1][0].feature_tokens += 1,
        |x| x.builds.as_mut().unwrap()[0][1].discarded_bytes += 1,
        |x| x.builds.as_mut().unwrap()[1][2].discarded_tokens += 1,
        |x| x.builds.as_mut().unwrap()[0][2].packed_bytes += 1,
        |x| x.builds.as_mut().unwrap()[1][0].frame_sha256 = zero(),
        |x| x.builds.as_mut().unwrap()[0][1].policy = 16,
    ];
    for mutate in mutations {
        let mut bad = extra(shape, arm);
        mutate(&mut bad);
        assert!(check(dir.path(), &sample(shape), &bad).is_err());
    }
    let mut bad = extra(shape, arm);
    bad.builds.as_mut().unwrap()[0][0].through = 9;
    assert!(check(dir.path(), &sample(shape), &bad).is_err());
    let mut bad = extra(shape, arm);
    bad.builds.as_mut().unwrap()[1][2].early = false;
    assert!(check(dir.path(), &sample(shape), &bad).is_err());
    let mut bad = extra(shape, arm);
    bad.builds.as_mut().unwrap()[1][2].frame_bytes += 1;
    assert!(check(dir.path(), &sample(shape), &bad).is_err());
    fs::remove_file(dir.path().join("selected-000-1.q71")).unwrap();
    assert!(check(dir.path(), &sample(shape), &extra(shape, arm)).is_err());
    fs::write(
        dir.path().join("selected-000-1.q71"),
        &data_for(shape).modes[slot(arm)].files[1].bytes,
    )
    .unwrap();
    let mut bytes = data_for(shape).modes[slot(arm)].files[0].bytes.clone();
    bytes[0] ^= 1;
    fs::write(dir.path().join("selected-000-0.q71"), bytes).unwrap();
    assert!(check(dir.path(), &sample(shape), &extra(shape, arm)).is_err());
}

#[test]
fn mismatched_stamps_bounds_overflow_and_rank_fail() {
    let shape = Shape::Reply;
    let arm = data::Arm::LateAdaptive;
    let dir = tempfile::tempdir().unwrap();
    files(dir.path(), 0, shape, arm);
    let base = sample(shape);
    check(dir.path(), &base, &extra(shape, arm)).unwrap();

    let mut s = sample(shape);
    s.base.voters[1][2].accepted_through = 17;
    assert!(check(dir.path(), &s, &extra(shape, arm)).is_err());
    let mut s = sample(shape);
    s.base.voters[0][1].member = 1;
    assert!(check(dir.path(), &s, &extra(shape, arm)).is_err());
    let mut s = sample(shape);
    s.base.voters[0][0].record_sha256 = zero();
    assert!(check(dir.path(), &s, &extra(shape, arm)).is_err());

    let mut s = sample(shape);
    s.base.voters[1][1].bind_ns = 1;
    let mut x = extra(shape, arm);
    x.builds.as_mut().unwrap()[1][1].feature_ns = 1;
    x.builds.as_mut().unwrap()[1][1].encode_ns = 1;
    assert!(check(dir.path(), &s, &x).is_err());

    let mut x = extra(shape, arm);
    x.builds.as_mut().unwrap()[0][0].feature_ns = 0;
    assert!(check(dir.path(), &base, &x).is_err());
    let mut x = extra(shape, arm);
    x.builds.as_mut().unwrap()[0][0].encode_ns = 0;
    assert!(check(dir.path(), &base, &x).is_err());
    let mut x = extra(shape, arm);
    x.builds.as_mut().unwrap()[0][0].feature_ns = 101;
    assert!(check(dir.path(), &base, &x).is_err());
    let mut x = extra(shape, arm);
    x.builds.as_mut().unwrap()[0][0].encode_ns = 101;
    assert!(check(dir.path(), &base, &x).is_err());

    let early_arm = data::Arm::EarlyAdaptive;
    files(dir.path(), 1, shape, early_arm);
    let mut early = sample(shape);
    early.base.voters[0][0].stage_ns = 1;
    let mut ex = extra(shape, early_arm);
    ex.builds.as_mut().unwrap()[0][0].feature_ns = 1;
    ex.builds.as_mut().unwrap()[0][0].encode_ns = 100;
    let mut ids = std::collections::BTreeSet::new();
    expected()
        .check(dir.path(), 1, &early, &ex, &mut ids)
        .unwrap();
    ex.builds.as_mut().unwrap()[0][0].feature_ns = 2;
    let mut ids = std::collections::BTreeSet::new();
    assert!(
        expected()
            .check(dir.path(), 1, &early, &ex, &mut ids)
            .is_err()
    );

    let mut huge = sample(shape);
    huge.base.voters[0][0].bind_ns = u64::MAX;
    let mut hx = extra(shape, arm);
    hx.builds.as_mut().unwrap()[0][0].feature_ns = u64::MAX;
    hx.builds.as_mut().unwrap()[0][0].encode_ns = 1;
    assert!(check(dir.path(), &huge, &hx).is_err());

    let mut x = extra(shape, arm);
    x.current_ns = [0, 1];
    assert!(check(dir.path(), &base, &x).is_err());
    let mut x = extra(shape, arm);
    x.current_ns = [LIMIT + 1, 1];
    assert!(check(dir.path(), &base, &x).is_err());
    let mut x = extra(shape, arm);
    x.queries = [2, 1];
    assert!(check(dir.path(), &base, &x).is_err());
    let mut x = extra(shape, arm);
    x.current_hits = json!([[[2]], []]);
    assert!(check(dir.path(), &base, &x).is_err());
}
