use super::*;

#[test]
fn v2_packet_is_evidence_only_and_requires_external_inputs() {
    let f = example_v2();
    let packet = verify(&f.dir, &f.pin, f.external()).unwrap();
    assert_eq!(packet.source_sha256.as_deref(), Some(f.source_pin.as_str()));
    assert_eq!(packet.source_name.as_deref(), Some("qoredb-labs"));
    assert_eq!(packet.source.unwrap()["revision"], "a".repeat(40));
    assert_eq!(packet.binary_bytes, 4096);
    assert!(!packet.binary_included);
    let manifest: Value = serde_json::from_slice(&fs::read(f.dir.join(MANIFEST)).unwrap()).unwrap();
    assert_eq!(manifest["schema"], SCHEMA_V2);
    assert_eq!(manifest["binary_sha256"], sha256_hex(&vec![42u8; 4096]));
    assert_eq!(manifest["binary_bytes"], 4096);
    assert_eq!(manifest["binary_included"], false);
    assert_eq!(manifest["source_sha256"], f.source_pin);
    assert_eq!(manifest["source"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(manifest["source"]["files"], 42);
    assert!(manifest["files"].get("qoredb").is_none());
    assert!(manifest["files"].get("CANDIDATE.md").is_none());
    assert!(manifest["files"].get("REVIEW.md").is_some());

    let moved = f.root.path().join("moved");
    fs::rename(&f.dir, &moved).unwrap();
    assert_eq!(
        verify(&moved, &f.pin, f.external())
            .unwrap()
            .candidate
            .manifest_sha256,
        f.pin
    );
    assert!(verify(&moved, &f.pin, External::default()).is_err());
    assert!(
        verify(
            &moved,
            &f.pin,
            External {
                bin: Some(f.binary.to_str().unwrap()),
                registry: None,
            },
        )
        .is_err()
    );
    assert!(
        verify(
            &moved,
            &f.pin,
            External {
                bin: None,
                registry: Some(&f.registry),
            },
        )
        .is_err()
    );
}

#[test]
fn v2_rejects_injected_binary_unsupported_files_and_wrong_exe() {
    let f = example_v2();
    let injected = f.dir.join("qoredb");
    fs::write(&injected, vec![42u8; 4096]).unwrap();
    fs::set_permissions(&injected, fs::Permissions::from_mode(0o500)).unwrap();
    assert!(verify(&f.dir, &f.pin, f.external()).is_err());
    fs::remove_file(&injected).unwrap();
    let legacy = f.dir.join("CANDIDATE.md");
    fs::write(&legacy, NOTICE_V1).unwrap();
    fs::set_permissions(&legacy, fs::Permissions::from_mode(0o400)).unwrap();
    assert!(verify(&f.dir, &f.pin, f.external()).is_err());
    fs::remove_file(&legacy).unwrap();
    let extra = f.dir.join("extra-report.json");
    fs::write(&extra, b"{}").unwrap();
    fs::set_permissions(&extra, fs::Permissions::from_mode(0o400)).unwrap();
    assert!(verify(&f.dir, &f.pin, f.external()).is_err());
    fs::remove_file(&extra).unwrap();

    let other = f.root.path().join("other-qoredb");
    fs::write(&other, vec![41u8; 4096]).unwrap();
    fs::set_permissions(&other, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        verify(
            &f.dir,
            &f.pin,
            External {
                bin: Some(other.to_str().unwrap()),
                registry: Some(&f.registry),
            },
        )
        .is_err()
    );
    let short = f.root.path().join("short-qoredb");
    fs::write(&short, vec![42u8; 4095]).unwrap();
    fs::set_permissions(&short, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        verify(
            &f.dir,
            &f.pin,
            External {
                bin: Some(short.to_str().unwrap()),
                registry: Some(&f.registry),
            },
        )
        .is_err()
    );
    assert!(verify(&f.dir, &f.pin, f.external()).is_ok());
}

#[test]
fn v2_rejects_wrong_pins_revisions_source_and_members() {
    let f = example_v2();
    let original = fs::read(f.dir.join(MANIFEST)).unwrap();
    assert!(verify(&f.dir, &"0".repeat(64), f.external()).is_err());

    let wrong_revision_pin = rewrite_manifest(&f.dir, |manifest| {
        manifest["revision"] = json!("b".repeat(40));
    });
    assert!(verify(&f.dir, &f.pin, f.external()).is_err());
    assert!(
        verify(&f.dir, &wrong_revision_pin, f.external())
            .unwrap_err()
            .to_string()
            .contains("revision")
    );
    restore_manifest(&f.dir, &original);
    assert!(verify(&f.dir, &f.pin, f.external()).is_ok());

    let wrong_source_pin = rewrite_manifest(&f.dir, |manifest| {
        manifest["source"]["manifest_sha256"] = json!(hash('f'));
    });
    assert!(
        verify(&f.dir, &wrong_source_pin, f.external())
            .unwrap_err()
            .to_string()
            .contains("manifest")
    );
    restore_manifest(&f.dir, &original);

    let mut second = proposal(&"c".repeat(40), env!("CARGO_PKG_VERSION"), 'b');
    second.name = "qoredb-labs-b".into();
    let second_pin = register(&f.registry, &f.source_pin, second).unwrap();
    let other_source_pin = rewrite_manifest(&f.dir, |manifest| {
        manifest["source_sha256"] = json!(second_pin);
    });
    assert!(
        verify(&f.dir, &other_source_pin, f.external())
            .unwrap_err()
            .to_string()
            .contains("registered source revision")
    );
    restore_manifest(&f.dir, &original);
    assert!(verify(&f.dir, &f.pin, f.external()).is_ok());

    let member = f.dir.join("bench-01-r01-candidate.json");
    fs::remove_file(&member).unwrap();
    files::store(&f.dir, "bench-01-r01-candidate.json", b"changed").unwrap();
    assert!(
        verify(&f.dir, &f.pin, f.external())
            .unwrap_err()
            .to_string()
            .contains("release member changed")
    );
}

#[test]
fn v2_verification_hashes_external_binary_without_executing_it() {
    let root = tempfile::tempdir().unwrap();
    let marker = root.path().join("executed");
    let mut script = format!("#!/bin/sh\ntouch '{}'\n", marker.display()).into_bytes();
    script.resize(4096, b'#');
    let f = build_v2(root, script);
    let packet = verify(&f.dir, &f.pin, f.external()).unwrap();
    assert_eq!(packet.binary_bytes, 4096);
    assert!(!marker.exists());
}

#[test]
fn staging_v2_writes_no_binary_and_verifies_with_external_inputs() {
    let root = tempfile::tempdir().unwrap();
    let revision = "a".repeat(40);
    let registry = root.path().join("registry");
    let source_pin = register(
        &registry,
        "empty",
        proposal(&revision, env!("CARGO_PKG_VERSION"), 'a'),
    )
    .unwrap();
    let binary_bytes = version_script(env!("CARGO_PKG_VERSION"));
    let binary = root.path().join("trusted-qoredb");
    fs::write(&binary, &binary_bytes).unwrap();
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
    let (sha, store, performance) = write_report_inputs(root.path(), &binary_bytes);
    let out = root.path().join("bundle");
    let mut flags = BTreeMap::new();
    flags.insert("bin".into(), binary.to_str().unwrap().into());
    flags.insert("revision".into(), revision.clone());
    flags.insert("registry".into(), registry.to_str().unwrap().into());
    flags.insert("source-sha256".into(), source_pin.clone());
    flags.insert("store".into(), store.to_str().unwrap().into());
    flags.insert("performance".into(), performance.to_str().unwrap().into());
    flags.insert("out".into(), out.to_str().unwrap().into());
    let cli = stage_cli(flags);
    let nested = registry.join("packet");
    assert!(
        stage(&cli, release::DEFAULT.to_vec(), &nested)
            .unwrap_err()
            .to_string()
            .contains("disjoint")
    );
    assert!(!nested.exists());
    let package = stage(&cli, release::DEFAULT.to_vec(), &out).unwrap();
    assert!(!out.join("qoredb").exists());
    assert_eq!(package.binary_bytes, 4096);
    assert!(!package.binary_included);
    assert_eq!(package.source_sha256.as_deref(), Some(source_pin.as_str()));
    let manifest: Value = serde_json::from_slice(&fs::read(out.join(MANIFEST)).unwrap()).unwrap();
    assert_eq!(manifest["schema"], SCHEMA_V2);
    assert_eq!(manifest["binary_sha256"], sha);
    assert_eq!(manifest["binary_bytes"], 4096);
    assert_eq!(manifest["binary_included"], false);
    assert_eq!(manifest["source_sha256"], source_pin);
    assert_eq!(manifest["source"]["revision"], revision);
    assert_eq!(manifest["source"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(manifest["source_name"], "qoredb-labs");
    assert_eq!(manifest["revision"], revision);
    assert!(manifest["files"].get("qoredb").is_none());
    assert!(manifest["files"].get("CANDIDATE.md").is_none());
    assert_eq!(
        manifest["files"]["REVIEW.md"]["sha256"],
        sha256_hex(NOTICE_V2)
    );
    assert_eq!(manifest["files"]["REVIEW.md"]["bytes"], NOTICE_V2.len());
    let external = External {
        bin: Some(binary.to_str().unwrap()),
        registry: Some(&registry),
    };
    let packet = verify(&out, &package.candidate.manifest_sha256, external).unwrap();
    assert_eq!(packet.source_sha256.as_deref(), Some(source_pin.as_str()));
    assert_eq!(packet.binary_bytes, 4096);
    assert!(!packet.binary_included);
    assert_eq!(packet.performance["pairs"], 18);
    assert_eq!(packet.store["checks"], 231);
}

#[test]
fn staging_requires_registered_source_and_matching_identity() {
    let root = tempfile::tempdir().unwrap();
    let revision = "a".repeat(40);
    let registry = root.path().join("registry");
    let source_pin = register(
        &registry,
        "empty",
        proposal(&revision, env!("CARGO_PKG_VERSION"), 'a'),
    )
    .unwrap();

    let mut flags = BTreeMap::new();
    flags.insert("revision".into(), revision.clone());
    flags.insert("source-sha256".into(), source_pin.clone());
    flags.insert("bin".into(), "unused/bin".into());
    flags.insert("store".into(), "unused/store".into());
    flags.insert("performance".into(), "unused/performance".into());
    let out = root.path().join("out");
    let missing_registry = stage_cli(flags.clone());
    assert!(stage(&missing_registry, release::DEFAULT.to_vec(), &out).is_err());

    let mut missing_pin = flags.clone();
    missing_pin.insert("registry".into(), registry.to_str().unwrap().into());
    missing_pin.remove("source-sha256");
    assert!(stage(&stage_cli(missing_pin), release::DEFAULT.to_vec(), &out).is_err());

    let mut wrong_revision = flags.clone();
    wrong_revision.insert("registry".into(), registry.to_str().unwrap().into());
    wrong_revision.insert("revision".into(), "b".repeat(40));
    let error = stage(&stage_cli(wrong_revision), release::DEFAULT.to_vec(), &out).unwrap_err();
    assert!(error.to_string().contains("revision"), "{error}");

    let mut bad_pin = flags.clone();
    bad_pin.insert("registry".into(), registry.to_str().unwrap().into());
    bad_pin.insert("source-sha256".into(), "not-a-sha256".into());
    assert!(stage(&stage_cli(bad_pin), release::DEFAULT.to_vec(), &out).is_err());

    let mut unknown_pin = flags;
    unknown_pin.insert("registry".into(), registry.to_str().unwrap().into());
    unknown_pin.insert("source-sha256".into(), hash('f'));
    assert!(stage(&stage_cli(unknown_pin), release::DEFAULT.to_vec(), &out).is_err());

    let wrong_version = proposal(&revision, "9.9.9", 'a');
    let error = checked_source(&revision, &source_pin, &wrong_version).unwrap_err();
    assert!(error.to_string().contains("version"), "{error}");

    let mut bad_hash = proposal(&revision, env!("CARGO_PKG_VERSION"), 'a');
    bad_hash.source.tree_sha256 = "not-a-sha256".into();
    assert!(checked_source(&revision, &source_pin, &bad_hash).is_err());

    let wrong_source = proposal(&"b".repeat(40), env!("CARGO_PKG_VERSION"), 'a');
    assert!(checked_source(&revision, &source_pin, &wrong_source).is_err());
}
