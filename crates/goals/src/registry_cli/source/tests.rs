use std::path::Path;

use super::inventory::{digest, parse_inventory, validate_path};
use super::manifest::{certifies_cli, certifies_engine, parse_workspace_manifest};
use super::{inspect, jj_args, sha256_hex, validate_revision};

fn revision(ch: char) -> String {
    ch.to_string().repeat(40)
}

const ROOT_MANIFEST: &str = r#"[workspace]
members = ["crates/cli", "crates/engine", "crates/goals"]
resolver = "3"

[workspace.package]
version = "0.1.0"
edition = "2024"
"#;

const CLI_MANIFEST: &str = r#"[package]
name = "qoredb-cli"
version.workspace = true

[[bin]]
name = "qoredb"
path = "src/main.rs"

[[bin]]
name = "qoredb-domains"
path = "src/bin/qoredb-domains.rs"
"#;

const ENGINE_MANIFEST: &str = r#"[package]
name = "qoredb"
version.workspace = true
description = "QoreDB durable event-store product"
"#;

#[test]
fn revision_accepts_exact_full_lowercase_hex() {
    let valid = "05d236057dd7b16a537d02e0b50945ea3f3e03ca";
    assert!(validate_revision(valid).is_ok());
    assert!(validate_revision(&revision('a')).is_ok());
    assert!(validate_revision(&revision('f')).is_ok());
}

#[test]
fn revision_rejects_aliases_prefixes_and_malformed_values() {
    let bad = [
        "",
        "@",
        "@-",
        "root()",
        "main",
        "05d2360",
        "05d236057dd7b16a537d02e0b50945ea3f3e03c",
        "05d236057dd7b16a537d02e0b50945ea3f3e03caa",
        "05D236057DD7B16A537D02E0B50945EA3F3E03CA",
        "05d236057dd7b16a537d02e0b50945ea3f3e03cg",
        " 05d236057dd7b16a537d02e0b50945ea3f3e03ca",
        "05d236057dd7b16a537d02e0b50945ea3f3e03ca ",
        "05d236057dd7b16a537d02e0b50945ea3f3e03ca\n",
        "0000000000000000000000000000000000000000",
        "hhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhh",
    ];
    for value in bad {
        assert!(validate_revision(value).is_err(), "accepted {value:?}");
    }
}

fn inspect_error(repo: &Path, revision: &str) -> String {
    match inspect(repo, revision) {
        Ok(_) => panic!("inspection unexpectedly succeeded"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn inspect_rejects_bad_revision_before_repository_access() {
    let missing = Path::new("/nonexistent/qoredb-registry-source-test");
    let uppercase = revision('A');
    let zeros = revision('0');
    for value in [
        "",
        "@-",
        "main",
        "05d2360",
        uppercase.as_str(),
        zeros.as_str(),
    ] {
        let error = inspect_error(missing, value);
        assert!(
            error.contains("revision"),
            "wrong rejection for {value:?}: {error}"
        );
    }
}

#[test]
fn inspect_rejects_non_root_directory() {
    let temp = tempfile::tempdir().expect("temp dir");
    let error = inspect_error(temp.path(), &revision('a'));
    assert!(
        error.contains("working-directory root"),
        "unexpected error: {error}"
    );
    let file = temp.path().join("file");
    std::fs::write(&file, b"not a directory").expect("write file");
    let error = inspect_error(&file, &revision('a'));
    assert!(
        error.contains("repository path"),
        "unexpected error: {error}"
    );
}

#[test]
fn jj_args_bind_local_read_only_repository() {
    let args = jj_args("/repo/root", &["file", "show", "-r", "abc", "Cargo.toml"]);
    assert_eq!(
        args,
        [
            "--ignore-working-copy",
            "--no-pager",
            "--color",
            "never",
            "-R",
            "/repo/root",
            "file",
            "show",
            "-r",
            "abc",
            "Cargo.toml",
        ]
    );
}

#[test]
fn inventory_accepts_only_safe_sorted_full_rows() {
    let a = revision('a');
    let b = revision('b');
    let text = format!("b.txt\tfile\t0\t{b}\0a.txt\tfile\t1\t{a}\0");
    let entries = parse_inventory(&text).expect("inventory");
    assert_eq!(entries[0].path, "a.txt");
    assert!(entries[0].executable);
    assert_eq!(entries[0].object_id, a);
    assert_eq!(entries[1].path, "b.txt");
    assert!(!entries[1].executable);

    let canonical = format!("a.txt\tfile\t1\t{a}\nb.txt\tfile\t0\t{b}\n");
    assert_eq!(digest(&entries), sha256_hex(canonical.as_bytes()));
    let reversed = canonical.replace('\n', "\0");
    assert_eq!(
        digest(&parse_inventory(&reversed).expect("inventory")),
        digest(&entries)
    );
}

#[test]
fn inventory_rejects_unsupported_types_modes_ids_and_rows() {
    let id = revision('a');
    let bad_rows = [
        format!("a.txt\tsymlink\t0\t{id}\0"),
        format!("a.txt\ttree\t0\t{id}\0"),
        format!("a.txt\tgit-submodule\t0\t{id}\0"),
        format!("a.txt\tconflict\t0\t{id}\0"),
        format!("a.txt\tfile\t2\t{id}\0"),
        "a.txt\tfile\t0\tshort\0".to_string(),
        format!("a.txt\tfile\t0\t{}\0", revision('A')),
        format!("a.txt\tfile\t0\t{}\0", revision('0')),
        "a.txt\tfile\t0\0".to_string(),
        format!("a.txt\tfile\t0\t{id}\textra\0"),
        format!("\tfile\t0\t{id}\0"),
        format!("../a.txt\tfile\t0\t{id}\0"),
        format!("a.txt\tfile\t0\t{id}"),
        format!("a.txt\tfile\t0\t{id}\0a.txt\tfile\t0\t{id}\0"),
        format!("forged.txt\tfile\t0\t{id}\nother.txt\tfile\t0\t{id}\0"),
        String::new(),
        "\0".to_string(),
    ];
    for row in bad_rows {
        assert!(parse_inventory(&row).is_err(), "accepted {row:?}");
    }
}

#[test]
fn paths_reject_traversal_and_delimiters() {
    for path in [
        "Cargo.toml",
        "crates/cli/src/main.rs",
        "docs/verification.md",
        "a b/c-d_e.txt",
    ] {
        assert!(validate_path(path).is_ok(), "rejected {path:?}");
    }
    for path in [
        "",
        "/abs",
        "a/",
        "a//b",
        "./a",
        "a/./b",
        "../a",
        "a/../../b",
        "a\\b",
        "a\tb",
        "a\nb",
        "a\0b",
    ] {
        assert!(validate_path(path).is_err(), "accepted {path:?}");
    }
}

#[test]
fn workspace_manifest_pins_version_and_required_members() {
    assert_eq!(parse_workspace_manifest(ROOT_MANIFEST).unwrap(), "0.1.0");
    let multiline = r#"[workspace]
members = [
  "crates/cli", # product CLI
  "crates/engine",
]
[workspace.package]
version = "1.2.3"
"#;
    assert_eq!(parse_workspace_manifest(multiline).unwrap(), "1.2.3");

    let missing_workspace = "[package]\nname = \"x\"\n";
    let missing_member =
        "[workspace]\nmembers = [\"crates/cli\"]\n[workspace.package]\nversion = \"0.1.0\"\n";
    let missing_version = "[workspace]\nmembers = [\"crates/cli\", \"crates/engine\"]\n";
    let duplicate_version = "[workspace]\nmembers = [\"crates/cli\", \"crates/engine\"]\n[workspace.package]\nversion = \"0.1.0\"\nversion = \"0.2.0\"\n";
    let bad_version = "[workspace]\nmembers = [\"crates/cli\", \"crates/engine\"]\n[workspace.package]\nversion = \"v1\"\n";
    for manifest in [
        missing_workspace,
        missing_member,
        missing_version,
        duplicate_version,
        bad_version,
    ] {
        assert!(
            parse_workspace_manifest(manifest).is_err(),
            "accepted {manifest:?}"
        );
    }
}

#[test]
fn versions_are_numeric_three_part_versions() {
    for version in ["0.1.0", "10.20.30"] {
        assert!(
            parse_workspace_manifest(&ROOT_MANIFEST.replace("0.1.0", version)).is_ok(),
            "rejected {version:?}"
        );
    }
    for version in [
        "",
        "1.2",
        "1.2.x",
        "1..2",
        "v1.2.3",
        "1.2.3 ",
        "1.2.3/4",
        "1.2.3-rc.1",
        "2.0.0+build.5",
    ] {
        assert!(
            parse_workspace_manifest(&ROOT_MANIFEST.replace("0.1.0", version)).is_err(),
            "accepted {version:?}"
        );
    }
}

#[test]
fn product_package_identities_are_required() {
    assert!(certifies_cli(CLI_MANIFEST).is_ok());
    assert!(certifies_engine(ENGINE_MANIFEST).is_ok());
    let wrong_cli_package = CLI_MANIFEST.replace("qoredb-cli", "other");
    let wrong_cli_bin = CLI_MANIFEST.replace("name = \"qoredb\"", "name = \"other\"");
    let wrong_engine = ENGINE_MANIFEST.replace("name = \"qoredb\"", "name = \"other\"");
    assert!(certifies_cli(&wrong_cli_package).is_err());
    assert!(certifies_cli(&wrong_cli_bin).is_err());
    assert!(certifies_engine(&wrong_engine).is_err());
    assert!(
        certifies_engine(&ENGINE_MANIFEST.replace("workspace = true", "workspace = false"))
            .is_err()
    );
    assert!(
        certifies_cli(&CLI_MANIFEST.replace("version.workspace = true", "version = '0.2.0'"))
            .is_err()
    );
}
