use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(in_dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qoredb-reference"))
        .current_dir(in_dir)
        .args(args)
        .output()
        .unwrap()
}

fn report(result: Output) -> Value {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn short_parameterized_history_replays_each_certified_receipt() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let sample = report(run(
        dir,
        &["capacity", "--generated", "sample", "1000", "4", "2"],
    ));
    assert_eq!(sample["cells"], 1);
    assert_eq!(sample["kind"], "sample");
    assert_eq!(sample["qualification_evidence"], false);
    let pin = sample["sha256"].as_str().unwrap();
    let verified = report(run(dir, &["capacity-verify", "sample", pin, "checked"]));
    assert_eq!(verified["certified_retries"], 16);
    assert_eq!(verified["restored"], 1);
    let path = dir.join("sample/g4-w2-p1000-r0");
    let read =
        |file: &str| serde_json::from_slice::<Value>(&fs::read(path.join(file)).unwrap()).unwrap();
    let row = read("receipt.json");
    assert_eq!(row["bill"]["payload"], 30208);
    assert_eq!(row["head"]["slot"], 56);
    let trace = read("trace.json");
    assert_eq!(trace["transfers"].as_array().unwrap().len(), 10);
    assert_eq!(trace["offers"][3]["due"], 3000000);
    assert_eq!(trace["offers"][3]["trace"]["through"], 48);
    assert!(
        !run(dir, &["capacity-cross", "sample", pin, "unmatched"])
            .status
            .success()
    );
    fs::write(path.join("history.json"), b"[]").unwrap();
    let failed = run(dir, &["capacity-verify", "sample", pin, "altered"]);
    assert_eq!(failed.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&failed.stderr).contains("changed history"));
}

#[test]
fn invalid_profiles_do_not_create_authorities() {
    let temp = tempfile::tempdir().unwrap();
    for options in [
        ["100", "4", "0"],
        ["125000", "0", "0"],
        ["80000", "121", "0"],
        ["80000", "96", "32"],
    ] {
        let mut args = vec!["capacity", "--generated", "invalid"];
        args.extend(options);
        let result = run(temp.path(), &args);
        assert_eq!(result.status.code(), Some(1));
        assert!(!temp.path().join("invalid").exists());
    }
}
