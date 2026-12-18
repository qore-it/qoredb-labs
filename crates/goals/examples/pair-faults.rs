//! Negative controls on a disposable D058 pair trial copy.
mod holder_trial;
use holder_trial::{
    Result, Trial, alias, bump, change, check, copy_field, corrupt, execute, store, truncate,
    writable,
};
use serde_json::{Value, json};
use std::fs;

fn faults(t: &Trial<'_>, r: &Value, pin: &str) -> Result<Vec<Value>> {
    let mut c = vec![];
    let f = |p: &str, l: &str, v: Value, w: &str| t.reject(&change(r, p, v)?, l, w);
    let b = |p: &str, l: &str, d: i64, w: &str| t.reject(&bump(r, p, d)?, l, w);
    let h = "/histories/0";
    let arm = "/histories/0/arms/0";
    let sep = "/histories/0/arms/1";
    let q0 = "/histories/0/arms/0/rounds/0";
    let cut = "/histories/0/arms/0/rounds/0/cuts/0";
    let w0 = "/histories/0/arms/0/rounds/0/workers/0";
    let w1 = "/histories/0/arms/0/rounds/0/workers/1";
    let (trial, src, sch, ide, byt) = (
        "wrong pair trial",
        "pair source",
        "pair schedule",
        "pair identity",
        "pair bytes",
    );
    let (tim, ctr, rep, gr) = ("pair timing", "sector counter", "pair replay", "pair grant");
    let (sw, inc) = ("pair sweep", "pair incident");
    let pinerr = "evidence digest changed";
    let z = json!("0".repeat(64));

    c.push(f("/schema", "schema", json!("other"), trial)?);
    c.push(f(
        "/qualification",
        "qualification",
        json!("promoted"),
        trial,
    )?);
    c.push(f("/profile", "profile", json!("other"), trial)?);
    c.push(t.reject(&truncate(r, "/histories", 1)?, "history count", trial)?);

    c.push(f(&format!("{h}/dense"), "dense", json!(true), src)?);
    c.push(f(&format!("{h}/root_sha256"), "root", z.clone(), src)?);
    c.push(t.reject(&truncate(r, &format!("{h}/arms"), 1)?, "arms count", src)?);
    c.push(f(&format!("{arm}/cloned"), "clone count", json!(13), src)?);

    c.push(f(
        &format!("{arm}/shared"),
        "arm shared",
        json!(false),
        sch,
    )?);
    c.push(t.reject(
        &truncate(r, &format!("{arm}/rounds"), 3)?,
        "round count",
        sch,
    )?);
    for (key, value) in [
        ("volume", json!(1)),
        ("role", json!(0)),
        ("donors", json!([0, 1, 2])),
    ] {
        c.push(f(&format!("{w0}/{key}"), key, value, sch)?);
    }
    c.push(t.reject(
        &truncate(r, &format!("{sep}/rounds/0/cuts"), 1)?,
        "cut count",
        sch,
    )?);
    c.push(f(
        &format!("{sep}/rounds/0/cuts/0/mask"),
        "cut order",
        json!(2),
        sch,
    )?);
    c.push(f(&format!("{cut}/masks"), "masks", json!([0, 0]), sch)?);
    c.push(f(&format!("{cut}/banks"), "banks", json!([0, 0]), sch)?);
    c.push(b(
        &format!("{w0}/staged/1"),
        "changed prepared file",
        1,
        ide,
    )?);

    c.push(f(
        &format!("{arm}/rounds/2/workers/0/old"),
        "old identity",
        json!([1, 2]),
        ide,
    )?);
    c.push(b(
        &format!("{sep}/rounds/0/cuts/1/installed/0/1"),
        "second cut dependency",
        1,
        ide,
    )?);
    c.push(f(
        &format!("{cut}/selected_sha256"),
        "selected hash",
        z.clone(),
        ide,
    )?);

    c.push(t.reject(
        &copy_field(r, &format!("{w0}/marks/0/1"), &format!("{w0}/marks/1/1"))?,
        "worker marks",
        tim,
    )?);
    c.push(t.reject(
        &copy_field(r, &format!("{w0}/ready_ns"), &format!("{w1}/start_ns"))?,
        "lack of overlap",
        tim,
    )?);
    c.push(f(&format!("{q0}/total_ns"), "round total", json!(0), tim)?);
    c.push(t.reject(
        &copy_field(r, &format!("{q0}/total_ns"), &format!("{cut}/held_end_ns"))?,
        "held_end",
        tim,
    )?);
    c.push(f(&format!("{arm}/restart_ns"), "restart", json!(0), tim)?);
    c.push(f(
        &format!("{cut}/resume_ns"),
        "no response",
        json!(0),
        tim,
    )?);
    c.push(f(
        &format!("{cut}/marks/1/0"),
        "missing drain",
        json!("Locked"),
        tim,
    )?);

    for key in ["pack", "table", "root", "io/0"] {
        c.push(b(&format!("{w0}/{key}"), key, 1, byt)?);
    }
    c.push(b(&format!("{cut}/io/0"), "selector io", 1, byt)?);
    c.push(b(&format!("{cut}/io/1"), "selector write", 4096, byt)?);
    c.push(b(&format!("{cut}/retired"), "retired", 1, byt)?);

    let stale = json!({"Refusal": ["Stale", "Stale"]});
    c.push(f(
        &format!("{cut}/held/result"),
        "held witness",
        stale.clone(),
        gr,
    )?);
    c.push(f(
        &format!("{cut}/stale/result"),
        "stale witness",
        json!({"Answers": z.clone()}),
        gr,
    )?);
    c.push(f(
        &format!("{cut}/serving/result"),
        "serving witness",
        stale.clone(),
        gr,
    )?);
    c.push(f(
        &format!("{cut}/fresh/result"),
        "fresh witness",
        stale,
        gr,
    )?);
    c.push(f(
        &format!("{cut}/entry/result"),
        "entry witness",
        json!({"Answers": z.clone()}),
        gr,
    )?);
    c.push(f(
        &format!("{arm}/expired/result"),
        "expired grant",
        json!({"Answers": z.clone()}),
        gr,
    )?);
    c.push(f(
        &format!("{sep}/rounds/0/cuts/1/serving/result"),
        "second cut grant",
        json!({"Refusal": ["Stale", "Stale"]}),
        gr,
    )?);

    c.push(t.reject(
        &copy_field(
            r,
            &format!("{w0}/before/task_bytes"),
            &format!("{w0}/after/task_bytes"),
        )?,
        "short worker",
        ctr,
    )?);
    c.push(f(
        &format!("{q0}/sweeps/1/before/task_bytes"),
        "rollback",
        json!(0),
        ctr,
    )?);
    c.push(b(
        &format!("{w0}/after/task_bytes"),
        "replay surplus",
        163840,
        rep,
    )?);

    c.push(f(
        &format!("{q0}/sweeps/0/answers_sha256"),
        "sweep answer",
        z.clone(),
        sw,
    )?);
    c.push(f(
        &format!("{q0}/sweeps/0/work"),
        "sweep work",
        json!("Effective"),
        sw,
    )?);
    c.push(b(
        &format!("{q0}/sweeps/0/charge/data/0"),
        "sweep charge",
        1,
        sw,
    )?);
    c.push(b(
        &format!("{q0}/sweeps/0/cross_links"),
        "sweep link",
        1,
        sw,
    )?);
    c.push(t.reject(&truncate(r, &format!("{q0}/sweeps"), 2)?, "sweep count", sw)?);

    let inc0 = format!("{arm}/incidents/0");
    c.push(f(
        &format!("{arm}/incidents/11/marker"),
        "partial marker",
        z.clone(),
        inc,
    )?);
    c.push(f(
        &format!("{arm}/incidents/10/rejected_pin"),
        "wrong selection accepted",
        json!(false),
        inc,
    )?);
    c.push(f(
        &format!("{inc0}/attempts/2/1"),
        "changed donor accepted",
        json!("selected"),
        inc,
    )?);
    c.push(f(
        &format!("{inc0}/attempts/0/1"),
        "incident attempts",
        json!("Wrong"),
        inc,
    )?);
    c.push(b(
        &format!("{inc0}/charged/0/0"),
        "incident charged",
        1,
        inc,
    )?);
    c.push(b(&format!("{inc0}/cleaned"), "incident cleaned", 1, inc)?);
    c.push(f(
        &format!("{arm}/incidents/3/blocked"),
        "incident blocked",
        json!(true),
        inc,
    )?);
    c.push(f(
        &format!("{inc0}/latest/result"),
        "incident latest",
        json!({"Refusal": ["Stale", "Stale"]}),
        inc,
    )?);
    c.push(f(
        &format!("{inc0}/old/result"),
        "incident stale",
        json!({"Answers": z.clone()}),
        inc,
    )?);

    c.push(f("/binary_sha256", "binary pin", z.clone(), pinerr)?);
    c.push(f("/overlap_sha256", "overlap pin", z, pinerr)?);
    let tampered = change(r, "/qualification", json!("promoted"))?;
    c.push(check(
        t.run(&serde_json::to_vec(&tampered)?, pin)?,
        "stale report pin",
        pinerr,
    )?);
    Ok(c)
}

fn main() -> Result<()> {
    execute(
        "verify-pair",
        &["--bin", "--overlap", "--overlap-bin"],
        |trial, raw, report, pin| {
            let mut cases = faults(trial, report, pin)?;
            cases.push(writable(
                trial,
                raw,
                "sparse/shared/slots/0-0-1/0.pack",
                "writable pair file",
                "overlap immutable",
            )?);
            cases.push(alias(
                trial,
                raw,
                "sparse/shared/slots/0-0-1/0.root",
                "0.pack",
                "aliased pair file",
                "overlap immutable",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/shared/ACTIVE",
                "modified active marker",
                "evidence digest changed",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/shared/slots/0-0-1/0.pack",
                "modified pack",
                "evidence digest changed",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/shared/slots/0-0-1/0.keys",
                "modified keys",
                "evidence digest changed",
            )?);
            let orphan = trial.dir.join("sparse/shared/slots/0-0-0/0.pack");
            if orphan.try_exists()? {
                return Err("orphan slot not empty".into());
            }
            store(&orphan, &[0u8; 4096])?;
            let result = trial.reject_raw(raw, "orphan in empty slot", "directory inventory");
            let cleanup = fs::remove_file(&orphan);
            let value = result?;
            cleanup?;
            cases.push(value);
            Ok(cases)
        },
    )
}
