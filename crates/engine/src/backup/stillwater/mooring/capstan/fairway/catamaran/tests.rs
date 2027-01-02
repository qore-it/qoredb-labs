use super::*;
use crate::backup::stillwater::mooring::provision;
use crate::{CommitRequest, Mutation, Operation};

#[test]
fn both_paths_rebuild_one_history_with_a_pending_token() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let source = root.join("source");
    let mut db = Store::create(&source, CACHE)?;
    for i in 0..4 {
        db.commit(&CommitRequest {
            request_id: format!("s{i}"),
            mutations: vec![Mutation {
                entity: format!("site/{:04}/0", 1024 * i + 1),
                event_time: None,
                operation: Operation::Put {
                    payload: "s".into(),
                },
            }],
        })?;
    }
    let info = db.info()?;
    drop(db);
    let base = provision(root, info)?;
    fs::remove_dir_all(&source)?;
    let mut cases = vec![];
    for (index, (variant, busy)) in ORDER[..4].iter().copied().enumerate() {
        let dir = root.join(format!("arm-{index}"));
        let row = super::super::measured(
            Mode::Paced,
            root,
            &dir,
            &base,
            32,
            variant,
            Some(crosswind::Profile::catamaran(index)),
        )?;
        assert_eq!(row["head"], 19);
        assert_eq!(row["events"], 34);
        assert_eq!(row["pending"], 19);
        assert_eq!(row["acked"], 18);
        assert_eq!(row["replayed"], 2);
        let twin = variant == Variant::Twin;
        assert_eq!(row["clock"]["file_syncs"], if twin { 32 } else { 16 });
        assert_eq!(row["clock"]["dir_syncs"], if twin { 0 } else { 16 });
        assert_eq!(row["dirty_peak"].as_u64().unwrap() > 0, twin);
        assert_eq!(row["local_recovery_us"].as_u64().unwrap() > 0, twin);
        assert!(!dir.join("source").exists());
        let raw = fs::read(dir.join("publication.json"))?;
        assert_eq!(digest(&raw), row["publication_sha256"]);
        let detail: Value = serde_json::from_slice(&raw).unwrap();
        let folds = detail["folds"].as_array().unwrap();
        assert_eq!(folds.len(), 30);
        assert_eq!(folds[0], folds[3]);
        assert!(folds.windows(2).all(|w| w[0].as_u64() <= w[1].as_u64()));
        let rounds = detail["rounds"].as_array().unwrap();
        let count = if twin {
            16 + usize::from(row["extra_switch"] == true)
        } else {
            0
        };
        assert_eq!(rounds.len(), count);
        let window = Window::recover(&dir, twin)?;
        assert_eq!(window.selected.tip.n, 32);
        assert_eq!(window.selected.seal.ok_or(BAD)?.anchor.n, 16);
        cases.push(
            json!({"variant":row["variant"],"busy":busy,"head":row["head"],
            "events":row["events"],"replayed":row["replayed"],"folds":folds.len(),
            "file_calls":row["clock"]["file_syncs"],"dir_calls":row["clock"]["dir_syncs"]}),
        );
    }
    println!(
        "\nQOREDB_CATAMARAN {}",
        json!({
            "schema":"qoredb-labs/catamaran/v1","protocol_sha256":digest(PLAN),
            "synthetic":true,"hardware_timing":false,"deployment_authorized":false,
            "promotion":false,"qualification_evidence":false,"cases":cases,
        })
    );
    Ok(())
}
