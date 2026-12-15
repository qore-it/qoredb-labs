use crate::harness::*;
use crate::wire::*;

use std::fs;
use std::os::unix::fs::FileTypeExt;
use std::time::Duration;

use serde_json::json;

#[test]
fn serve_requires_a_private_parent_for_its_socket() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let open = temp.path().join("open");
    fs::create_dir(&open).expect("create open directory");

    for mode in [0o750, 0o755, 0o777] {
        set_mode(&open, mode);
        let socket = open.join("service.sock");
        let failed =
            Server::start_expect_exit(&ServeSpec::new(&root, &socket), Duration::from_secs(10));
        assert!(
            !failed.status.success(),
            "parent mode {mode:o} must be refused; stdout: {}",
            failed.stdout
        );
        assert!(!socket.exists(), "a refused bind must not create a socket");
        let diagnostic = failed.stderr.to_lowercase();
        assert!(
            diagnostic.contains("700")
                || diagnostic.contains("private")
                || diagnostic.contains("mode"),
            "refusal must name the private-directory rule: {}",
            failed.stderr
        );
    }
}

#[test]
fn a_preexisting_socket_path_is_never_removed() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    fs::write(&socket, b"occupied").expect("write pre-existing path");

    let failed =
        Server::start_expect_exit(&ServeSpec::new(&root, &socket), Duration::from_secs(10));
    assert!(!failed.status.success());
    let metadata = fs::symlink_metadata(&socket).expect("pre-existing path survives");
    assert!(metadata.file_type().is_file());
    assert_eq!(fs::read(&socket).expect("read occupied path"), b"occupied");
    assert!(!failed.stderr.trim().is_empty(), "refusal explains itself");

    fs::remove_file(&socket).expect("clear path");
    let keep = temp.path().join("keep.txt");
    fs::write(&keep, b"keep").expect("write unrelated file");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));
    let mut client = Client::connect(&socket).expect("connect");
    let info = client.ok(json!({"op": "info"}));
    assert_eq!(info["head"], 0);
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    assert!(!socket.exists());
    assert_eq!(fs::read(&keep).expect("unrelated file survives"), b"keep");
}

#[test]
fn a_live_socket_is_not_replaced_by_another_serve() {
    let temp = workspace();
    let (root, init_info) = init_store(&temp);
    let second_root = temp.path().join("store2");
    let second_info = create_store(&second_root);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));

    let failed = Server::start_expect_exit(
        &ServeSpec::new(&second_root, &socket),
        Duration::from_secs(10),
    );
    assert!(
        !failed.status.success(),
        "a second serve must not take over a live socket"
    );
    let metadata = fs::symlink_metadata(&socket).expect("live socket survives");
    assert!(metadata.file_type().is_socket());

    let mut client = Client::connect(&socket).expect("connect to the original server");
    let info = client.ok(json!({"op": "info"}));
    assert_eq!(info["store_id"], init_info["store_id"]);
    assert_ne!(info["store_id"], second_info["store_id"]);
    assert_eq!(info["head"], 0);

    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    assert!(!socket.exists());
}

#[test]
fn graceful_exit_removes_only_its_own_socket_inode() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));
    let mut client = Client::connect(&socket).expect("connect before the swap");

    fs::remove_file(&socket).expect("unlink the live socket path");
    fs::write(&socket, b"replacement").expect("occupy the socket path");
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());

    let metadata = fs::symlink_metadata(&socket).expect("replacement survives shutdown");
    assert!(metadata.file_type().is_file());
    assert_eq!(fs::read(&socket).expect("read replacement"), b"replacement");
}
