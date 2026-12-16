use super::*;
use crate::bench_server::protocol::Tier;
use std::ffi::OsString;
use std::os::unix::fs::MetadataExt;

fn shell() -> Option<PathBuf> {
    Path::new("/bin/sh")
        .exists()
        .then(|| PathBuf::from("/bin/sh"))
}

#[test]
fn binary_is_hashed_and_change_is_detected() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("qoredb");
    std::fs::write(&path, b"#!/bin/sh\nexit 0\n").expect("write");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("mode");
    let binary = Binary::trust(path.to_str().expect("utf8")).expect("trusted");
    assert_eq!(binary.artifact().bytes, 17);
    assert!(binary.verify().is_ok());
    std::fs::write(&path, b"#!/bin/sh\nexit 1\n").expect("rewrite");
    assert!(binary.verify().is_err());
}

#[test]
fn relative_binary_paths_are_rejected() {
    assert!(Binary::trust("qoredb").is_err());
}

#[test]
fn compact_frames_requires_partition_rows() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = dir.path().join("store");
    std::fs::create_dir(&store).expect("store");
    let options = ServiceOptions {
        max_clients: 1,
        serial: false,
        group_size: 1,
        maintenance: None,
        partition: None,
        tier: None,
        tier_read: None,
        tier_cache_bytes: None,
    };
    assert!(
        Service::start_compacting(
            Path::new("/bin/true"),
            &store,
            &dir.path().join("socket"),
            options,
            false,
            &dir.path().join("log"),
            Instant::now() + Duration::from_secs(5),
        )
        .is_err()
    );
}

#[test]
fn coded_start_requires_a_tier_directory_and_partition_rows_for_compact() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = dir.path().join("store");
    std::fs::create_dir(&store).expect("store");
    let socket = dir.path().join("socket");
    let log = dir.path().join("log");
    let options = |tier| ServiceOptions {
        max_clients: 1,
        serial: false,
        group_size: 1,
        maintenance: None,
        partition: None,
        tier,
        tier_read: None,
        tier_cache_bytes: None,
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    assert!(
        Service::start_code(
            Path::new("/bin/true"),
            &store,
            &socket,
            options(None),
            false,
            &log,
            deadline,
        )
        .is_err()
    );
    assert!(
        Service::start_code(
            Path::new("/bin/true"),
            &store,
            &socket,
            options(Some((dir.path().to_path_buf(), Tier::default()))),
            true,
            &log,
            deadline,
        )
        .is_err()
    );
}

#[test]
fn extent_start_refuses_an_unbounded_width_or_an_unrequested_batch() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = dir.path().join("store");
    std::fs::create_dir(&store).expect("store");
    let socket = dir.path().join("socket");
    let log = dir.path().join("log");
    let tier = || {
        Some((
            dir.path().to_path_buf(),
            Tier {
                interval_ms: 25,
                paused: true,
            },
        ))
    };
    let options = |tier| ServiceOptions {
        max_clients: 1,
        serial: false,
        group_size: 1,
        maintenance: None,
        partition: None,
        tier,
        tier_read: None,
        tier_cache_bytes: None,
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    let binding = |width, scrub, batch, lanes| ExtentBinding {
        width,
        mode: None,
        packing: None,
        shared: false,
        scrub_ms: scrub,
        batch,
        lanes,
        reflink: false,
    };
    let mut opted_in = binding(Some(5), None, 1, 1);
    opted_in.reflink = true;
    let refused = Service::start_extents(
        Path::new("not-executed"),
        &store,
        &socket,
        options(tier()),
        opted_in,
        &log,
        deadline,
    )
    .err()
    .expect("reflink without scrub");
    assert!(refused.to_string().contains("needs the automatic scrub"));
    let start = |bindings: ExtentBinding<'_>, options: ServiceOptions| {
        Service::start_extents(
            Path::new("/bin/true"),
            &store,
            &socket,
            options,
            bindings,
            &log,
            deadline,
        )
        .is_err()
    };
    assert!(start(binding(Some(5), None, 1, 1), options(None)));
    assert!(start(binding(Some(1), None, 1, 1), options(tier())));
    assert!(start(binding(Some(257), None, 1, 1), options(tier())));
    assert!(start(binding(Some(5), None, 2, 1), options(tier())));
    assert!(start(binding(Some(5), Some(1), 2, 3), options(tier())));
    assert!(start(binding(Some(5), Some(1), 0, 1), options(tier())));
    assert!(start(binding(Some(5), Some(0), 1, 1), options(tier())));
    assert!(start(binding(None, Some(1), 1, 1), options(None)));
    assert!(start(binding(Some(5), Some(1), 2, 2), options(tier())));
    assert!(start(binding(Some(5), Some(1), 2, 2), options(None)));
    assert!(!socket.exists());
}

#[test]
fn bounded_command_returns_one_json_value() {
    let Some(shell) = shell() else { return };
    let args = vec![
        OsString::from("-c"),
        OsString::from("printf '{\"head\":2}'"),
    ];
    let (value, _) = run_json(&shell, &args, Duration::from_secs(5)).expect("json");
    assert_eq!(value["head"], serde_json::json!(2));

    let args = vec![OsString::from("-c"), OsString::from("printf not-json")];
    assert!(run_json(&shell, &args, Duration::from_secs(5)).is_err());
    let args = vec![OsString::from("-c"), OsString::from("exit 3")];
    assert!(run_json(&shell, &args, Duration::from_secs(5)).is_err());
}

#[test]
fn command_timeout_kills_the_child() {
    let Some(shell) = shell() else { return };
    let args = vec![OsString::from("-c"), OsString::from("exec sleep 5")];
    let started = Instant::now();
    assert!(run_json(&shell, &args, Duration::from_millis(100)).is_err());
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn socket_directory_is_private_and_short() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sockets = SocketDir::create(dir.path()).expect("socket dir");
    let metadata = std::fs::metadata(dir.path().join("sockets")).expect("metadata");
    assert_eq!(metadata.mode() & 0o777, 0o700);
    let socket = sockets.socket("serial-0").expect("socket path");
    assert!(std::os::unix::ffi::OsStrExt::as_bytes(socket.as_os_str()).len() <= 107);
}

#[test]
fn too_long_socket_paths_are_rejected() {
    let sockets = SocketDir::at(PathBuf::from(format!("/{}", "a".repeat(200))));
    assert!(sockets.socket("x").is_err());
}

#[test]
fn store_tree_bytes_sums_regular_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("store");
    std::fs::create_dir(&root).expect("store");
    std::fs::write(root.join("a"), vec![1u8; 10]).expect("a");
    std::fs::create_dir(root.join("sub")).expect("sub");
    std::fs::write(root.join("sub").join("b"), vec![2u8; 5]).expect("b");
    assert_eq!(tree_bytes(&root).expect("bytes"), 15);
}
