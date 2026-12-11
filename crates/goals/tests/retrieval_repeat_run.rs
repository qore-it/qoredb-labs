use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use qoredb_goals::TaskKey;
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::retrieval_pilot::Arm;
use qoredb_goals::retrieval_repeat::run::{RunOptions, SingleOptions, run_plan, run_single};
use qoredb_goals::retrieval_repeat::{PLAN_SCHEMA, PlanStep, RepeatPlan};

const RUN_ID: &str = "f2-test";
const ANSWER: &str = r#"{"schema":"qoredb-goals/replay-answers/v1","run_id":"f2-test","answers":[{"case_id":"c1","answer":"1"}]}"#;

fn answer_stream() -> (String, String) {
    let text = serde_json::json!({
        "type": "text",
        "sessionID": "ses_test",
        "part": {"type": "text", "text": ANSWER}
    })
    .to_string();
    let finish = serde_json::json!({
        "type": "step_finish",
        "sessionID": "ses_test",
        "part": {
            "type": "step-finish",
            "reason": "stop",
            "cost": 0.001,
            "tokens": {
                "input": 100,
                "output": 10,
                "reasoning": 1,
                "cache": {"read": 5, "write": 0}
            }
        }
    })
    .to_string();
    (text, finish)
}

fn message_page() -> String {
    serde_json::json!({
        "data": [{
            "type": "assistant",
            "finish": "stop",
            "agent": "retrieval-responder",
            "model": {
                "id": "deepseek/deepseek-v4.1-flash-1017",
                "providerID": "openrouter-white-bullet",
                "variant": "low"
            },
            "tokens": {
                "input": 100,
                "output": 10,
                "reasoning": 1,
                "cache": {"read": 5, "write": 0}
            },
            "cost": 0.001,
            "content": [{"type": "text", "text": "x"}]
        }]
    })
    .to_string()
}

fn stub(dir: &Path, calls: &Path) -> PathBuf {
    let path = dir.join("opencode-stub.sh");
    let (text, finish) = answer_stream();
    let page = message_page();
    let log = calls.display();
    let script = format!(
        "#!/bin/sh\n\
         if [ \"$1\" = \"run\" ]; then\n\
           printf 'run\\n' >> '{log}'\n\
           cat > /dev/null\n\
           printf '%s\\n' '{text}'\n\
           printf '%s\\n' '{finish}'\n\
         elif [ \"$1\" = \"api\" ]; then\n\
           printf '%s\\n' '{page}'\n\
         else\n\
           exit 1\n\
         fi\n"
    );
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn call_count(calls: &Path) -> usize {
    fs::read_to_string(calls)
        .map(|text| text.lines().count())
        .unwrap_or(0)
}

fn test_plan(dir: &Path) -> (RepeatPlan, PathBuf) {
    let baseline_path = dir.join("baseline-tasksheet.json");
    let utility_path = dir.join("utility-tasksheet.json");
    let baseline = b"baseline-prompt";
    let utility = b"utility-promptx";
    assert_eq!(baseline.len(), utility.len());
    fs::write(&baseline_path, baseline).unwrap();
    fs::write(&utility_path, utility).unwrap();
    let baseline_sha = sha256_hex(baseline);
    let utility_sha = sha256_hex(utility);
    let order: Vec<String> = ["AB", "BA", "AB", "BA"]
        .into_iter()
        .map(str::to_string)
        .collect();
    let mut steps = Vec::new();
    for repeat in 1..=4 {
        for (offset, token) in order[repeat - 1].chars().enumerate() {
            let arm = match token {
                'A' => Arm::Baseline,
                'B' => Arm::Utility,
                _ => unreachable!(),
            };
            let (path, sha, bytes) = match arm {
                Arm::Baseline => (&baseline_path, baseline_sha.clone(), baseline.len() as u64),
                Arm::Utility => (&utility_path, utility_sha.clone(), utility.len() as u64),
            };
            steps.push(PlanStep {
                position: (repeat - 1) * 2 + offset + 1,
                repeat,
                arm,
                run_id: RUN_ID.into(),
                tasksheet_path: path.display().to_string(),
                tasksheet_sha256: sha,
                tasksheet_bytes: bytes,
            });
        }
    }
    let plan = RepeatPlan {
        schema: PLAN_SCHEMA.into(),
        task: TaskKey::new("research.retrieval-f2", "relevance-vs-outcome"),
        repeats: 4,
        order,
        responder_model: "openrouter-white-bullet/deepseek/deepseek-v4.1-flash-1017".into(),
        responder_variant: "low".into(),
        agent: "retrieval-responder".into(),
        baseline_tasksheet_sha256: baseline_sha,
        utility_tasksheet_sha256: utility_sha,
        baseline_manifest_digest: "test".into(),
        utility_manifest_digest: "test".into(),
        max_wall_secs: 240,
        max_cost_usd: 0.05,
        max_study_usd: 1.0,
        output_token_ceiling: 4096,
        answer_byte_ceiling: 16384,
        steps,
    };
    let plan_path = dir.join("plan.json");
    fs::write(&plan_path, serde_json::to_vec(&plan).unwrap()).unwrap();
    (plan, plan_path)
}

fn options(plan_path: &Path, lab: &Path, dir: &Path, stub: &Path, resume: bool) -> RunOptions {
    RunOptions {
        plan_path: plan_path.to_path_buf(),
        lab: lab.to_path_buf(),
        workspace: dir.to_path_buf(),
        config: dir.join("opencode.json"),
        opencode: stub.display().to_string(),
        resume,
    }
}

#[test]
fn reordered_vector_refuses_before_any_launch() {
    let dir = tempfile::tempdir().expect("tempdir");
    let calls = dir.path().join("calls.log");
    let stub = stub(dir.path(), &calls);
    let (mut plan, plan_path) = test_plan(dir.path());
    plan.steps.swap(0, 1);
    fs::write(&plan_path, serde_json::to_vec(&plan).unwrap()).unwrap();
    let error = run_plan(&options(
        &plan_path,
        &dir.path().join("lab"),
        dir.path(),
        &stub,
        false,
    ))
    .expect_err("reordered plan must refuse");
    assert!(error.to_string().contains("contiguous") || error.to_string().contains("order"));
    assert_eq!(call_count(&calls), 0);
}

#[test]
fn run_plan_reserves_once_and_refuses_ambiguous_partial_launch() {
    let dir = tempfile::tempdir().expect("tempdir");
    let calls = dir.path().join("calls.log");
    let stub = stub(dir.path(), &calls);
    let (_plan, plan_path) = test_plan(dir.path());
    let lab = dir.path().join("lab");
    let first = run_plan(&options(&plan_path, &lab, dir.path(), &stub, false)).expect("first");
    assert_eq!(first.launched, 8);
    assert_eq!(first.refused, 0);
    assert_eq!(call_count(&calls), 8);

    let error = run_plan(&options(&plan_path, &lab, dir.path(), &stub, false))
        .expect_err("existing receipts must refuse without --resume");
    assert!(error.to_string().contains("pass --resume"));
    assert_eq!(call_count(&calls), 8);

    let resumed = run_plan(&options(&plan_path, &lab, dir.path(), &stub, true)).expect("resume");
    assert_eq!(resumed.launched, 0);
    assert_eq!(resumed.skipped, 8);
    assert_eq!(call_count(&calls), 8);

    let partial_lab = dir.path().join("partial-lab");
    fs::create_dir_all(partial_lab.join("receipts/pos01-baseline-r1")).unwrap();
    let error = run_plan(&options(&plan_path, &partial_lab, dir.path(), &stub, true))
        .expect_err("reserved directory without a receipt must refuse");
    assert!(error.to_string().contains("reserved"));
    assert_eq!(call_count(&calls), 8);
}

#[test]
fn run_single_refuses_to_overwrite_an_archived_output() {
    let dir = tempfile::tempdir().expect("tempdir");
    let calls = dir.path().join("calls.log");
    let stub = stub(dir.path(), &calls);
    let tasksheet = dir.path().join("tasksheet.json");
    fs::write(&tasksheet, b"prompt").unwrap();
    let out = dir.path().join("out");
    fs::create_dir(&out).unwrap();
    let options = SingleOptions {
        tasksheet_path: tasksheet,
        out_dir: out,
        run_id: RUN_ID.into(),
        arm: Arm::Baseline,
        workspace: dir.path().to_path_buf(),
        config: dir.path().join("opencode.json"),
        opencode: stub.display().to_string(),
        responder_model: "openrouter-white-bullet/deepseek/deepseek-v4.1-flash-1017".into(),
        responder_variant: "low".into(),
        agent: "retrieval-responder".into(),
        max_wall_secs: 240,
        max_cost_usd: 0.05,
        max_study_usd: 1.0,
        output_token_ceiling: 4096,
        answer_byte_ceiling: 16384,
    };
    let error = run_single(&options).expect_err("existing output must refuse");
    assert!(error.to_string().contains("refusing to overwrite"));
    assert_eq!(call_count(&calls), 0);
}
