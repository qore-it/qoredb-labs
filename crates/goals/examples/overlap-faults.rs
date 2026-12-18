//! Negative controls on a disposable D057 overlap trial copy.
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
    let turn = "/histories/0/arms/0/turns/0";
    let early = "/histories/0/arms/1/turns/0";
    let early_inc = "/histories/0/arms/1/incidents";
    let (trial, src, sch, ide, byt) = (
        "wrong overlap trial",
        "overlap source",
        "overlap schedule",
        "overlap identity",
        "overlap bytes",
    );
    let (tim, ctr, rep, gr) = (
        "overlap timing",
        "sector counter",
        "overlap replay",
        "overlap grant",
    );
    let (sw, inc) = ("overlap sweep", "overlap incident");
    let pinerr = "evidence digest changed";
    let z = json!("0".repeat(64));

    c.push(f("/schema", "schema", json!("other"), trial)?);
    c.push(t.reject(&truncate(r, "/histories", 1)?, "history count", trial)?);
    c.push(f(
        "/qualification",
        "qualification",
        json!("promoted"),
        trial,
    )?);
    c.push(f("/profile", "profile", json!("other"), trial)?);
    c.push(f("/histories/0/dense", "dense", json!(true), src)?);
    c.push(f("/histories/0/root_sha256", "root", z.clone(), src)?);
    c.push(t.reject(&truncate(r, &format!("{h}/arms"), 1)?, "arms count", src)?);
    c.push(f(&format!("{arm}/cloned"), "clone count", json!(13), src)?);

    c.push(f(&format!("{arm}/early"), "arm order", json!(true), sch)?);
    c.push(t.reject(&truncate(r, &format!("{arm}/turns"), 6)?, "turn count", sch)?);
    for (key, value) in [
        ("volume", json!(1)),
        ("role", json!(0)),
        ("banks", json!([2, 1])),
        ("masks", json!([0, 12])),
        ("donors", json!([0, 1, 2])),
    ] {
        c.push(f(&format!("{turn}/{key}"), key, value, sch)?);
    }

    c.push(b(&format!("{turn}/staged/1"), "installed staged", 1, ide)?);
    c.push(f(
        &format!("{turn}/old"),
        "old identity",
        json!([1, 2]),
        ide,
    )?);
    c.push(f(
        &format!("{turn}/selected_sha256"),
        "selected hash",
        z.clone(),
        ide,
    )?);

    for key in [
        "table",
        "pack",
        "root",
        "io_before_drain/0",
        "io_after_drain/0",
        "io_before_drain/1",
        "io_after_drain/1",
    ] {
        c.push(b(&format!("{turn}/{key}"), key, 1, byt)?);
    }
    c.push(f(&format!("{turn}/retired"), "retired", json!(1), byt)?);

    c.push(f(
        &format!("{turn}/marks/0/0"),
        "marks",
        json!("Wrong"),
        tim,
    )?);
    c.push(t.reject(
        &copy_field(
            r,
            &format!("{turn}/total_ns"),
            &format!("{turn}/held_end_ns"),
        )?,
        "held_end",
        tim,
    )?);
    c.push(f(&format!("{turn}/total_ns"), "total", json!(0), tim)?);
    c.push(f(
        &format!("{turn}/resume_ns"),
        "unreleased grant",
        json!(0),
        tim,
    )?);
    c.push(t.reject(
        &copy_field(r, &format!("{turn}/stale"), &format!("{turn}/serving"))?,
        "unusable grant before retirement",
        gr,
    )?);
    c.push(f(&format!("{arm}/restart_ns"), "restart", json!(0), tim)?);

    c.push(t.reject(
        &copy_field(
            r,
            &format!("{turn}/before/task_bytes"),
            &format!("{turn}/after/task_bytes"),
        )?,
        "short task",
        ctr,
    )?);
    c.push(f(
        "/histories/0/arms/0/turns/1/before/task_bytes",
        "rollback",
        json!(0),
        ctr,
    )?);
    c.push(b(
        &format!("{turn}/after/task_bytes"),
        "replay surplus",
        163840,
        rep,
    )?);

    c.push(f(
        &format!("{turn}/stale/result"),
        "stale witness",
        json!({"Answers": z.clone()}),
        gr,
    )?);
    c.push(f(
        &format!("{turn}/fresh/result"),
        "fresh witness",
        json!({"Refusal": ["Stale", "Stale"]}),
        gr,
    )?);
    let entry = change(
        r,
        &format!("{turn}/entry/result"),
        json!({"Answers": z.clone()}),
    )?;
    c.push(t.reject(&entry, "entry witness", gr)?);
    let held = change(
        r,
        &format!("{turn}/held/result"),
        json!({"Refusal": ["Stale", "Stale"]}),
    )?;
    c.push(t.reject(&held, "held witness", gr)?);
    c.push(f(
        &format!("{early}/during/result"),
        "early during refused",
        json!({"Refusal": ["Stale", "Stale"]}),
        gr,
    )?);
    c.push(t.reject(
        &copy_field(
            r,
            &format!("{turn}/held/result"),
            &format!("{turn}/during/result"),
        )?,
        "late during answered",
        gr,
    )?);
    let expired = change(
        r,
        &format!("{arm}/expired/result"),
        json!({"Answers": z.clone()}),
    )?;
    c.push(t.reject(&expired, "expired grant", gr)?);
    let restored = change(
        r,
        &format!("{arm}/restored/result"),
        json!({"Refusal": ["Stale", "Stale"]}),
    )?;
    c.push(t.reject(&restored, "restored grant", gr)?);

    c.push(f(
        &format!("{turn}/sweeps/0/answers_sha256"),
        "sweep answer",
        z.clone(),
        sw,
    )?);
    c.push(t.reject(
        &truncate(r, &format!("{turn}/sweeps"), 2)?,
        "sweep count",
        sw,
    )?);
    c.push(b(
        &format!("{turn}/sweeps/0/charge/data/0"),
        "role charge",
        1,
        sw,
    )?);

    c.push(t.reject(&truncate(r, early_inc, 11)?, "incident count", inc)?);
    c.push(f(
        &format!("{early_inc}/0/fault"),
        "incident order",
        json!("BadPack"),
        inc,
    )?);
    let marker = change(r, &format!("{early_inc}/8/result"), json!("Stale"))?;
    c.push(t.reject(&marker, "incident result", inc)?);
    let old = change(
        r,
        &format!("{early_inc}/8/old/result"),
        json!({"Refusal": ["Stale", "Stale"]}),
    )?;
    c.push(t.reject(&old, "incident old view", inc)?);
    let blocked = change(r, &format!("{early_inc}/0/rejected_pin"), json!(false))?;
    c.push(t.reject(&blocked, "stale recovery pin", inc)?);
    c.push(f(
        &format!("{early_inc}/0/blocked"),
        "debt backpressure",
        json!(false),
        inc,
    )?);
    c.push(f(
        &format!("{early_inc}/0/cleaned"),
        "incident debt",
        json!(0),
        inc,
    )?);

    c.push(f("/binary_sha256", "binary pin", z.clone(), pinerr)?);
    c.push(f("/custody_sha256", "prior pin", z, pinerr)?);
    let stale = change(r, "/qualification", json!("promoted"))?;
    let out = t.run(&serde_json::to_vec(&stale)?, pin)?;
    c.push(check(out, "stale pin", pinerr)?);
    Ok(c)
}

fn main() -> Result<()> {
    execute(
        "verify-overlap",
        &["--bin", "--custody", "--custody-bin"],
        |trial, raw, report, pin| {
            let mut cases = faults(trial, report, pin)?;
            cases.push(writable(
                trial,
                raw,
                "sparse/early/slots/1-0-0/0.pack",
                "writable overlap file",
                "overlap immutable",
            )?);
            cases.push(alias(
                trial,
                raw,
                "sparse/early/slots/0-2-0/2.root",
                "2.pack",
                "aliased overlap file",
                "overlap immutable",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/late/ACTIVE",
                "modified active marker",
                "evidence digest changed",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/early/slots/1-0-0/0.pack",
                "modified pack",
                "evidence digest changed",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/early/slots/1-0-0/0.keys",
                "modified keys",
                "evidence digest changed",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/early/slots/1-0-0/0.root",
                "modified root",
                "evidence digest changed",
            )?);
            let orphan = trial.dir.join("sparse/early/slots/0-4-0/4.pack");
            if orphan.try_exists()? {
                return Err("orphan slot not empty".into());
            }
            store(&orphan, &[0u8; 4096])?;
            let result = trial.reject_raw(raw, "orphan in retired slot", "directory inventory");
            let cleanup = fs::remove_file(&orphan);
            let value = result?;
            cleanup?;
            cases.push(value);
            Ok(cases)
        },
    )
}
