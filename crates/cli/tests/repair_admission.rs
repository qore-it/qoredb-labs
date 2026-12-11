use std::path::Path;
use std::process::{Command, Output, exit};

use qoredb::{CommitRequest, Mutation, Operation, Store, StoreOptions};
use serde_json::Value;

fn operator(command: &str, path: &Path, trailing: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qoredb"))
        .arg(command)
        .arg(path)
        .args(trailing)
        .output()
        .unwrap()
}

fn leave_dirty(root: &Path) -> ! {
    let mut store = Store::create(root, StoreOptions::default()).unwrap();
    store
        .commit(&CommitRequest {
            request_id: "kept".into(),
            mutations: vec![Mutation {
                entity: "entity".into(),
                event_time: None,
                operation: Operation::Put {
                    payload: "acknowledged".into(),
                },
            }],
        })
        .unwrap();
    exit(88)
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--dirty-child")) {
        leave_dirty(Path::new(&args.next().unwrap()));
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("observed-store");
    let child = Command::new(std::env::current_exe().unwrap())
        .arg("--dirty-child")
        .arg(&root)
        .status()
        .unwrap();
    assert_eq!(child.code(), Some(88));
    for command in ["status", "audit"] {
        let result = operator(command, &root, &[]);
        assert_eq!(result.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&result.stderr).contains("run qoredb recover ROOT"));
        assert!(result.stdout.is_empty());
    }
    let recovery = operator("recover", &root, &[]);
    assert!(recovery.status.success(), "{:?}", recovery);
    let report: Value = serde_json::from_slice(&recovery.stdout).unwrap();
    assert_eq!(report["info"]["head"], 1);
    assert_eq!(report["full_audit"], false);
    assert!(report["open"]["full_repair_callbacks"].as_u64().unwrap() > 0);
    let read = operator("point", &root, &["entity"]);
    assert!(read.status.success());
    let result: Value = serde_json::from_slice(&read.stdout).unwrap();
    assert_eq!(result["operation"]["payload"], "acknowledged");

    let oversize = temp.path().join("oversize");
    std::fs::File::create(&oversize)
        .unwrap()
        .set_len(1025)
        .unwrap();
    let refused = operator(
        "point",
        &root,
        &["entity", "--cut", oversize.to_str().unwrap()],
    );
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("cut document exceeds 1024 bytes"));
    println!("explicit-repair admission, durable readback and cut-document cap passed");
}
