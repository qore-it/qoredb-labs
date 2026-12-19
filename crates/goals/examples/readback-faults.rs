//! Negative controls on a disposable D061 readback trial copy.
mod holder_trial;
use holder_trial::{
    Result, Trial, alias, bump, change, check, copy_field, corrupt, execute, store, truncate,
    writable,
};
use serde_json::{Value, json};
use std::fs;

fn flip(r: &Value, path: &str) -> Result<Value> {
    let old = r
        .pointer(path)
        .and_then(Value::as_bool)
        .ok_or("missing bool")?;
    change(r, path, json!(!old))
}

fn text(r: &Value, path: &str) -> Result<Value> {
    let old = r
        .pointer(path)
        .and_then(Value::as_str)
        .ok_or("missing string")?;
    change(r, path, json!(format!("{old}!")))
}

fn toggle(r: &Value, path: &str, other: Value) -> Result<Value> {
    let old = r.pointer(path).ok_or("missing optional")?;
    change(r, path, if old.is_null() { other } else { Value::Null })
}

fn faults(t: &Trial<'_>, r: &Value, pin: &str) -> Result<Vec<Value>> {
    let mut c = vec![];
    let f = |p: &str, l: &str, v: Value, w: &str| t.reject(&change(r, p, v)?, l, w);
    let b = |p: &str, l: &str, d: i64, w: &str| t.reject(&bump(r, p, d)?, l, w);
    let g = |p: &str, l: &str, w: &str| t.reject(&flip(r, p)?, l, w);
    let s = |p: &str, l: &str, w: &str| t.reject(&text(r, p)?, l, w);
    let h = "/histories/0";
    let sc = "/histories/1";
    let held = format!("{h}/arms/0");
    let pinned = format!("{h}/arms/1");
    let r0 = format!("{held}/rounds/0");
    let r4 = format!("{held}/rounds/4");
    let private = format!("{pinned}/rounds/4");
    let cut0 = format!("{r0}/cuts/0");
    let w0 = format!("{r0}/workers/0");
    let pay0 = format!("{r0}/payments/0");
    let inc0 = format!("{pinned}/incidents/0");
    let inc3 = format!("{pinned}/incidents/3");
    let (trial, src, sch) = (
        "wrong readback trial",
        "readback source",
        "readback schedule",
    );
    let (sched, ide, byt, tim) = (
        "pair schedule",
        "pair identity",
        "pair bytes",
        "readback timing",
    );
    let (cut, grant, bytes, debt) = (
        "readback cut",
        "readback grant",
        "readback bytes",
        "readback debt",
    );
    let (inc, pinerr) = ("readback incident", "evidence digest changed");
    let z = json!("0".repeat(64));
    let answer = json!({"Answers": z.clone()});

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
    c.push(f(&format!("{held}/cloned"), "clone count", json!(23), src)?);

    c.push(t.reject(&truncate(r, &format!("{h}/arms"), 2)?, "arms count", sch)?);
    c.push(t.reject(
        &truncate(r, &format!("{held}/rounds"), 4)?,
        "round count",
        sch,
    )?);
    c.push(f(
        &format!("{held}/kind"),
        "arm kind",
        json!("Pinned"),
        sch,
    )?);
    c.push(f(
        &format!("{sc}/arms/0/kind"),
        "reverse kind",
        json!("Held"),
        sch,
    )?);
    c.push(t.reject(&truncate(r, &format!("{r0}/cuts"), 1)?, "cut count", sch)?);
    c.push(g(&format!("{r4}/forced"), "forced flag", sch)?);
    c.push(f(&format!("{w0}/volume"), "worker volume", json!(1), sch)?);

    c.push(b(&format!("{w0}/donors/2"), "donors", 1, sched)?);
    c.push(f(
        &format!("{w0}/staged/0"),
        "staged identity",
        json!(0),
        ide,
    )?);
    c.push(b(&format!("{w0}/io/0"), "worker io", 1, byt)?);

    c.push(f(&format!("{r0}/total_ns"), "round total", json!(0), tim)?);
    c.push(f(
        &format!("{r0}/free_ns"),
        "reservation ends before marker",
        json!(0),
        tim,
    )?);
    c.push(t.reject(
        &copy_field(
            r,
            &format!("{private}/cuts/0/start_ns"),
            &format!("{private}/release_ns"),
        )?,
        "released pin before serving",
        tim,
    )?);
    c.push(t.reject(
        &copy_field(
            r,
            &format!("{r4}/cuts/0/end_ns"),
            &format!("{r4}/release_ns"),
        )?,
        "held verification crossed publication",
        tim,
    )?);
    c.push(t.reject(
        &copy_field(
            r,
            &format!("{r0}/workers/1/staged"),
            &format!("{cut0}/installed/1"),
        )?,
        "unverified peer installed in first selection",
        cut,
    )?);
    c.push(t.reject(
        &copy_field(
            r,
            &format!("{private}/cuts/0/installed/1"),
            &format!("{private}/cuts/1/installed/1"),
        )?,
        "lost second installation",
        cut,
    )?);
    c.push(t.reject(
        &toggle(r, &format!("{r4}/release_ns"), json!(1))?,
        "forced release",
        tim,
    )?);
    c.push(s(&format!("{cut0}/marks/0/0"), "cut marks", tim)?);
    c.push(f(
        &format!("{cut0}/resume_ns"),
        "no response",
        json!(0),
        tim,
    )?);

    c.push(b(&format!("{cut0}/mask"), "cut mask", 1, cut)?);
    c.push(b(&format!("{cut0}/masks/0"), "cut masks", 1, cut)?);
    c.push(b(&format!("{cut0}/banks/1"), "cut banks", 1, cut)?);
    c.push(f(
        &format!("{cut0}/selected_sha256"),
        "selected hash",
        z.clone(),
        cut,
    )?);
    c.push(b(&format!("{cut0}/installed/0/0"), "installed id", 1, cut)?);

    for key in ["held", "entry", "stale", "fresh", "serving"] {
        c.push(f(
            &format!("{cut0}/{key}/result"),
            key,
            answer.clone(),
            grant,
        )?);
    }
    c.push(f(
        &format!("{held}/expired/result"),
        "arm expired",
        answer.clone(),
        grant,
    )?);

    c.push(b(&format!("{cut0}/io/0"), "selector io", 1, bytes)?);
    c.push(b(
        &format!("{pay0}/cleanup/io/0"),
        "reclamation io",
        1,
        bytes,
    )?);

    c.push(b(&format!("{pay0}/packs/0/0"), "payment packs", 1, debt)?);
    c.push(b(
        &format!("{pay0}/cleanup/removed"),
        "payment count",
        1,
        debt,
    )?);
    c.push(s(
        &format!("{pay0}/cleanup/marks/0/0"),
        "payment marks",
        debt,
    )?);
    c.push(b(&format!("{pay0}/bytes"), "payment bytes", 1, debt)?);
    c.push(f(
        &format!("{pay0}/depth"),
        "payment depth",
        json!(0),
        debt,
    )?);
    c.push(f(
        &format!("{pay0}/replay"),
        "stale replay",
        json!("Accepted"),
        debt,
    )?);
    c.push(b(&format!("{r0}/remaining"), "remaining debt", 1, debt)?);
    c.push(f(
        &format!("{r0}/payments/1/depth"),
        "missing second claim",
        json!(1),
        debt,
    )?);
    c.push(b(
        &format!("{private}/workers/1/io/0"),
        "second readback",
        3637248,
        byt,
    )?);
    c.push(b(
        &format!("{private}/cuts/1/io/0"),
        "reread at installation",
        3637248,
        bytes,
    )?);

    c.push(t.reject(
        &truncate(r, &format!("{held}/sweeps"), 2)?,
        "sweep count",
        "readback sweep count",
    )?);
    c.push(f(
        &format!("{held}/sweeps/0/answers_sha256"),
        "sweep answer",
        z.clone(),
        "readback sweep: answer",
    )?);
    c.push(f(
        &format!("{held}/sweeps/0/elapsed_ns"),
        "sweep timing",
        json!(0),
        "readback timing: sweep",
    )?);

    c.push(f(
        &format!("{inc0}/fault"),
        "fault order",
        json!("Donor"),
        inc,
    )?);
    c.push(s(&format!("{inc0}/trace/0/0"), "trace phase", inc)?);
    c.push(b(&format!("{inc0}/io/0/0"), "incident io", 1, inc)?);
    c.push(s(&format!("{inc0}/peer"), "incident peer", inc)?);
    c.push(f(
        &format!("{pinned}/incidents/2/retry"),
        "revocation ignored",
        json!("Accepted"),
        inc,
    )?);
    c.push(t.reject(
        &copy_field(
            r,
            &format!("{pinned}/incidents/0/current"),
            &format!("{pinned}/incidents/1/current"),
        )?,
        "live donor invalidation ignored",
        inc,
    )?);
    c.push(f(
        &format!("{inc0}/selected"),
        "incident selected",
        z.clone(),
        inc,
    )?);
    c.push(t.reject(
        &toggle(r, &format!("{inc3}/next"), json!("Other"))?,
        "incident next",
        inc,
    )?);
    c.push(f(
        &format!("{inc0}/old/result"),
        "incident old",
        answer.clone(),
        inc,
    )?);
    c.push(t.reject(
        &toggle(r, &format!("{inc0}/stale_ticket"), json!("Other"))?,
        "stale ticket",
        inc,
    )?);
    c.push(g(&format!("{inc0}/wrong_pin"), "wrong pin", inc)?);
    c.push(g(&format!("{inc0}/blocked"), "incident blocked", inc)?);
    c.push(b(
        &format!("{inc0}/recovered"),
        "incident recovered",
        1,
        inc,
    )?);
    c.push(f(
        &format!("{inc0}/restored/result"),
        "incident restored",
        answer.clone(),
        inc,
    )?);
    c.push(t.reject(
        &truncate(r, &format!("{pinned}/incidents"), 5)?,
        "incident count",
        inc,
    )?);

    c.push(f("/binary_sha256", "binary pin", z.clone(), pinerr)?);
    c.push(f("/admit_sha256", "admit pin", z, pinerr)?);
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
        "verify-readback",
        &[
            "--admit",
            "--admit-bin",
            "--retire",
            "--retire-bin",
            "--bin",
            "--pair",
            "--pair-bin",
        ],
        |trial, raw, report, pin| {
            let mut cases = vec![];
            for role in 0..5 {
                let bank = (23u8 >> role) & 1;
                let path = format!("sparse/wave/slots/0-{role}-{bank}/{role}.pack");
                cases.push(writable(
                    trial,
                    raw,
                    &path,
                    &format!("writable role {role}"),
                    "overlap immutable",
                )?);
            }
            cases.push(alias(
                trial,
                raw,
                "sparse/wave/slots/0-0-1/0.root",
                "0.pack",
                "aliased readback file",
                "overlap immutable",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/wave/slots/0-0-1/0.pack",
                "modified readback pack",
                "evidence digest changed",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/wave/slots/0-0-1/0.root",
                "modified readback root",
                "evidence digest changed",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/wave/ACTIVE",
                "modified readback marker",
                "evidence digest changed",
            )?);
            let orphan = trial.dir.join("sparse/wave/slots/0-0-0/0.pack");
            if orphan.try_exists()? {
                return Err("orphan slot not empty".into());
            }
            store(&orphan, &[0u8; 4096])?;
            let result = trial.reject_raw(raw, "orphan in empty slot", "directory inventory");
            let cleanup = fs::remove_file(&orphan);
            let value = result?;
            cleanup?;
            cases.push(value);
            cases.extend(faults(trial, report, pin)?);
            Ok(cases)
        },
    )
}
