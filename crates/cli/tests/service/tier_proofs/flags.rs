//! Strict `--share-proofs` admission, help text, the readiness echo and the
//! unbound report shape across whole, frame and auto modes.

use super::*;

use std::path::Path;

#[test]
fn share_proofs_flags_are_strict_before_bind_and_help_documents_the_report() {
    let temp = workspace();
    let tier = temp.path().join("tier");
    fs::create_dir(&tier).unwrap();
    let dir = tier.to_str().unwrap();
    let socket = temp.path().join("invalid.sock");
    let socket_text = socket.to_str().unwrap();
    let reason = "--share-proofs requires --tier-read frame or auto";
    let invalid: &[(&[&str], &str)] = &[
        (&["--share-proofs=on"], "--share-proofs takes no value"),
        (&["--share-proofs"], reason),
        (&["--tier-dir", dir, "--share-proofs"], reason),
        (
            &["--tier-dir", dir, "--tier-read=whole", "--share-proofs"],
            reason,
        ),
        (
            &["--share-proofs", "--share-proofs", "--tier-dir", dir],
            "given more than once",
        ),
        (
            &["--tier-dir", dir, "--tier-read=bogus", "--share-proofs"],
            "--tier-read must be whole, frame or auto",
        ),
        (
            &["--tier-read=auto", "--share-proofs"],
            "--tier-read requires --tier-dir",
        ),
        (
            &[
                "--tier-dir",
                dir,
                "--tier-read=frame",
                "--tier-cache-bytes=1024",
                "--share-proofs",
            ],
            "--tier-cache-bytes requires an explicit --tier-read auto",
        ),
    ];
    for (flags, expected) in invalid {
        let mut args = vec!["serve", "missing", "--socket", socket_text];
        args.extend_from_slice(flags);
        let output = run_cli(&args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{flags:?} was not a usage refusal: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(expected),
            "{flags:?} stderr misses {expected:?}: {stderr}"
        );
        assert!(!Path::new(socket_text).exists(), "{flags:?} bound a socket");
    }

    // Every attachment spelling reaches the store open; only ROOT is missing.
    let pool = temp.path().join("pool");
    let code = temp.path().join("code");
    let pool_text = pool.to_str().unwrap();
    let code_text = code.to_str().unwrap();
    for flags in [
        ["--tier-dir", dir],
        ["--tier-pool", pool_text],
        ["--tier-code", code_text],
    ] {
        let mut args = vec!["serve", "missing", "--socket", socket_text];
        args.extend_from_slice(&flags);
        args.extend(["--tier-read=frame", "--share-proofs"]);
        let output = run_cli(&args);
        assert_ne!(
            output.status.code(),
            Some(2),
            "{flags:?} was refused: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !String::from_utf8_lossy(&output.stderr).contains("--share-proofs"),
            "{flags:?} reported a share-proofs error"
        );
    }

    let serve = String::from_utf8(run_cli(&["help", "serve"]).stdout).unwrap();
    for needle in [
        "--share-proofs",
        "--tier-read frame or auto",
        "tier_proofs",
        "one record instead of two",
        "116 + 36",
        "anchor_reads",
        "reuses",
        "cache_lookups",
        "whole, local and hot reads stay zero",
    ] {
        assert!(
            serve.contains(needle),
            "serve help misses {needle}: {serve}"
        );
    }
    let request = String::from_utf8(run_cli(&["help", "request"]).stdout).unwrap();
    for needle in [
        "tier_proofs",
        "cache_lookups",
        "anchor_reads",
        "reuses",
        "reused_bytes",
        "shared",
    ] {
        assert!(
            request.contains(needle),
            "request help misses {needle}: {request}"
        );
    }
    let root_help = String::from_utf8(run_cli(&["help"]).stdout).unwrap();
    assert!(
        root_help.contains("--share-proofs"),
        "main help misses the flag"
    );

    let temp = workspace();
    let (root, _info) = init_store(&temp);
    let plain = temp.path().join("plain.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &plain));
    assert_eq!(
        server.ready["share_proofs"],
        json!(false),
        "{}",
        server.ready
    );
    assert_eq!(server.ready["tier_read"], Value::Null, "{}", server.ready);
    let mut client = Client::connect(&plain).unwrap();
    let idle = tier_proofs(&mut client);
    assert_report(&idle, "whole", false);
    assert_eq!(idle["head"], json!(0), "{idle}");
    assert_eq!(idle["through"], json!(0), "{idle}");
    assert_zero(&idle);
    assert_eq!(
        client.ok(commit("local-1", vec![put("local", "payload")]))["sequence"],
        json!(1)
    );
    let local = tier_proofs(&mut client);
    assert_eq!(local["head"], json!(1), "{local}");
    assert_zero(&local);
    let cut = client.ok(json!({"op": "pin", "branch": "main"}));
    let version = client.ok(json!({
        "op": "point",
        "cut": cut,
        "entity": "local",
        "selector": "latest",
    }));
    assert_eq!(
        version["operation"]["payload"],
        json!("payload"),
        "{version}"
    );
    assert_eq!(
        tier_proofs(&mut client),
        local,
        "local frames are not proven"
    );
    stop(&mut server, &mut client);

    let directory = temp.path().join("tier");
    fs::create_dir(&directory).unwrap();
    let socket = temp.path().join("frame.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .tier(&directory, None, true)
            .tier_read("frame")
            .share_proofs(),
    );
    assert_eq!(
        server.ready["share_proofs"],
        json!(true),
        "{}",
        server.ready
    );
    assert_eq!(
        server.ready["tier_read"],
        json!("frame"),
        "{}",
        server.ready
    );
    assert_eq!(
        server.ready["tier_cache_bytes"],
        Value::Null,
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).unwrap();
    let report = tier_proofs(&mut client);
    assert_report(&report, "frame", true);
    assert_eq!(report["head"], json!(1), "{report}");
    assert_eq!(report["through"], json!(0), "{report}");
    assert_zero(&report);
    let document = temp.path().join("tier_proofs.json");
    fs::write(&document, "{\"op\":\"tier_proofs\"}").unwrap();
    let output = run_cli(&[
        "request",
        document.to_str().unwrap(),
        "--socket",
        socket.to_str().unwrap(),
    ]);
    assert_success(&output, "request tier_proofs");
    let relayed = stdout_json(&output);
    assert_report(&relayed, "frame", true);
    stop(&mut server, &mut client);

    let socket = temp.path().join("auto.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .tier(&directory, None, true)
            .tier_read("auto")
            .share_proofs(),
    );
    assert_eq!(
        server.ready["share_proofs"],
        json!(true),
        "{}",
        server.ready
    );
    assert_eq!(server.ready["tier_read"], json!("auto"), "{}", server.ready);
    assert_eq!(
        server.ready["tier_cache_bytes"],
        json!(DEFAULT_CACHE),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).unwrap();
    let report = tier_proofs(&mut client);
    assert_report(&report, "auto", true);
    assert_zero(&report);
    stop(&mut server, &mut client);

    let socket = temp.path().join("auto-plain.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .tier(&directory, None, true)
            .tier_read("auto"),
    );
    assert_eq!(
        server.ready["share_proofs"],
        json!(false),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).unwrap();
    assert_report(&tier_proofs(&mut client), "auto", false);
    stop(&mut server, &mut client);
}
