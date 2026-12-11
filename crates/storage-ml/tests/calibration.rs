use std::path::PathBuf;

use qoredb::{
    CommitRequest, CompressionPolicy, Mutation, Operation, Selector, Store, StoreOptions,
};
use qoredb_storage_ml::{
    CalibrationConfig, Model, Provenance, TrainConfig, calibrate, load_jsonl_frames,
};
use serde_json::Value;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name)
}

fn synthetic_config() -> CalibrationConfig {
    CalibrationConfig {
        train: TrainConfig {
            epochs: 500,
            learning_rate: 0.15,
            seed: 0x51A7_2026,
        },
        attempt_threshold: 0.05,
        provenance: Provenance::SyntheticScreeningOnly,
    }
}

fn train_synthetic() -> (Model, qoredb_storage_ml::CalibrationReport) {
    let train = load_jsonl_frames(fixture("train_synthetic.jsonl")).expect("train fixture");
    let heldout = load_jsonl_frames(fixture("heldout_synthetic.jsonl")).expect("heldout fixture");
    assert!(train.frames.iter().all(|frame| frame.len() >= 1024));
    assert!(heldout.frames.iter().all(|frame| frame.len() >= 1024));
    calibrate(&train.frames, &heldout.frames, &synthetic_config()).expect("calibration")
}

#[test]
fn real_training_and_heldout_rule_comparison() {
    let (model, report) = train_synthetic();

    assert!(report.loss_reduced, "training must reduce full-batch loss");
    assert!(report.final_loss.is_finite() && report.final_loss >= 0.0);
    assert_eq!(report.train_samples, 140);
    assert_eq!(report.train_frames_skipped_below_min, 0);
    assert_eq!(report.heldout_samples, 105);
    assert!(report.screening_only);
    assert_eq!(report.qualification, "not-qualified");
    assert_eq!(report.min_frame_bytes, 1024);
    assert!(report.max_trained_frame_bytes >= 1024);
    assert_eq!(
        model.max_trained_frame_bytes(),
        report.max_trained_frame_bytes
    );
    assert!(model.is_screening_only());
    assert_eq!(model.training_samples(), 140);

    assert!(
        report.comparison.model.realized_savings_bytes > 0,
        "model should preserve real compression savings"
    );
    assert!(
        report.comparison.model.attempts < report.comparison.default_size_rule.attempts,
        "model should avoid some futile full-frame attempts: model {} vs default {}",
        report.comparison.model.attempts,
        report.comparison.default_size_rule.attempts
    );
    assert!(
        report.model_beats_default,
        "screening model should not underperform the default rule on held-out data: {:?}",
        report.comparison
    );
}

#[test]
fn model_artifact_round_trips_and_preserves_policy_decisions() {
    let (model, _) = train_synthetic();
    let json = model.to_json().expect("artifact JSON");
    let loaded = Model::from_json(&json).expect("artifact should validate");
    assert_eq!(loaded.weights(), model.weights());
    assert_eq!(loaded.attempt_threshold(), model.attempt_threshold());
    assert_eq!(loaded.provenance(), Provenance::SyntheticScreeningOnly);

    let heldout = load_jsonl_frames(fixture("heldout_synthetic.jsonl")).expect("heldout fixture");
    for frame in &heldout.frames {
        assert_eq!(
            CompressionPolicy::try_compress(&model, frame),
            CompressionPolicy::try_compress(&loaded, frame)
        );
    }

    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("model.json");
    model.save(&path).expect("save artifact");
    let from_file = Model::load(&path).expect("load artifact");
    for frame in &heldout.frames {
        assert_eq!(
            CompressionPolicy::try_compress(&model, frame),
            CompressionPolicy::try_compress(&from_file, frame)
        );
    }
}

#[test]
fn strict_artifact_validation_refuses_tampering() {
    let (model, _) = train_synthetic();
    let original: Value = serde_json::from_str(&model.to_json().unwrap()).unwrap();

    let mut wrong_version = original.clone();
    wrong_version["version"] = Value::from(3);
    assert!(Model::from_json(&wrong_version.to_string()).is_err());

    let mut unknown_field = original.clone();
    unknown_field["extra"] = Value::from(1);
    assert!(Model::from_json(&unknown_field.to_string()).is_err());

    let mut wrong_names = original.clone();
    wrong_names["feature_names"][0] = Value::from("not_the_right_feature");
    assert!(Model::from_json(&wrong_names.to_string()).is_err());

    let mut wrong_contract = original.clone();
    wrong_contract["training"]["min_frame_bytes"] = Value::from(1);
    assert!(Model::from_json(&wrong_contract.to_string()).is_err());

    let mut bad_threshold = original.clone();
    bad_threshold["attempt_threshold"] = Value::from(2.0);
    assert!(Model::from_json(&bad_threshold.to_string()).is_err());

    let mut nonfinite = original.clone();
    nonfinite["weights"][0] = Value::from(1e39);
    assert!(
        Model::from_json(&nonfinite.to_string()).is_err(),
        "an overflowing or non-finite weight must refuse the artifact"
    );
}

#[test]
fn policy_is_used_by_the_real_store_without_weakening_reads() {
    let (model, _) = train_synthetic();
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path().join("store");
    let mut store = Store::create(&root, StoreOptions::default()).expect("create store");

    let compressible = "replicated-sensor-payload;".repeat(300);
    let request = CommitRequest {
        request_id: "req/policy/compressible".into(),
        mutations: vec![Mutation {
            entity: "entity/compressible".into(),
            event_time: Some(1_765_432_100),
            operation: Operation::Put {
                payload: compressible.clone(),
            },
        }],
    };
    let receipt = store
        .commit_with_policy(&request, &model)
        .expect("commit with learned policy");
    assert_eq!(receipt.events, 1);

    let incompressible = (0..4096)
        .map(|index| char::from(b'a' + ((index * 37 + index / 13) % 26) as u8))
        .collect::<String>();
    let request = CommitRequest {
        request_id: "req/policy/incompressible".into(),
        mutations: vec![Mutation {
            entity: "entity/incompressible".into(),
            event_time: Some(1_765_432_101),
            operation: Operation::Put {
                payload: incompressible.clone(),
            },
        }],
    };
    store
        .commit_with_policy(&request, &model)
        .expect("commit incompressible with learned policy");

    let cut = store.pin(None).expect("pin");
    let latest = store
        .point(cut, "entity/compressible", Selector::Latest)
        .expect("point read")
        .expect("version exists");
    assert_eq!(latest.operation.payload(), Some(compressible.as_str()));

    let latest = store
        .point(cut, "entity/incompressible", Selector::Latest)
        .expect("point read")
        .expect("version exists");
    assert_eq!(latest.operation.payload(), Some(incompressible.as_str()));
}

#[test]
fn duplicate_frame_content_across_separate_fixture_files_is_rejected() {
    use qoredb_storage_ml::CalibrationError;

    let frame = b"replicated-frame-content;".repeat(100);
    let mut hex = String::with_capacity(frame.len() * 2);
    for byte in &frame {
        hex.push_str(&format!("{byte:02x}"));
    }

    let directory = tempfile::tempdir().expect("tempdir");
    let train_path = directory.path().join("train.jsonl");
    let heldout_path = directory.path().join("heldout.jsonl");
    std::fs::write(
        &train_path,
        format!("{{\"id\":\"train/1\",\"frame_hex\":\"{hex}\"}}\n"),
    )
    .unwrap();
    std::fs::write(
        &heldout_path,
        format!("{{\"id\":\"heldout/1\",\"frame_hex\":\"{hex}\"}}\n"),
    )
    .unwrap();

    let train = load_jsonl_frames(&train_path).expect("train fixture");
    let heldout = load_jsonl_frames(&heldout_path).expect("heldout fixture");
    let error = calibrate(&train.frames, &heldout.frames, &synthetic_config())
        .expect_err("exact frame overlap must be rejected");
    assert!(matches!(
        error,
        CalibrationError::DuplicateAcrossSplit { .. }
    ));
}

#[test]
fn default_rule_is_the_deterministic_1024_byte_boundary() {
    use qoredb_storage_ml::DefaultSizeRule;

    let policy = DefaultSizeRule;
    assert!(!policy.try_compress(&vec![0u8; 1023]));
    assert!(policy.try_compress(&vec![0u8; 1024]));
}
