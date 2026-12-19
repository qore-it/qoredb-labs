//! Negative controls on a disposable D060 admission trial copy.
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

fn faults(t: &Trial<'_>, r: &Value, pin: &str) -> Result<Vec<Value>> {
    let mut c = vec![];
    let f = |p: &str, l: &str, v: Value, w: &str| t.reject(&change(r, p, v)?, l, w);
    let b = |p: &str, l: &str, d: i64, w: &str| t.reject(&bump(r, p, d)?, l, w);
    let h = "/histories/0";
    let a0 = format!("{h}/arms/0");
    let a1 = format!("{h}/arms/1");
    let e0 = format!("{a1}/episodes/0");
    let e1 = format!("{a1}/episodes/1");
    let e2 = format!("{a1}/episodes/2");
    let failed = format!("{a1}/episodes/4");
    let pool = format!("{h}/arms/2/episodes/0");
    let t0 = format!("{e0}/attempts/0");
    let t2 = format!("{e0}/attempts/2");
    let cl0 = format!("{e0}/cleanups/0");
    let (trial, src, sch, gate) = (
        "wrong admission trial",
        "admit source",
        "admit schedule",
        "admit gate",
    );
    let (att, clm, mrk, grt) = (
        "admit attempt",
        "admit claim",
        "admit marker",
        "admit grant",
    );
    let (peak, clean, chg, debt) = ("admit peak", "admit cleanup", "admit change", "admit debt");
    let (rst, byt, donor, ide) = (
        "admit restart",
        "pair bytes",
        "pair schedule",
        "pair identity",
    );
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
    c.push(f(&format!("{a0}/cloned"), "clone count", json!(23), src)?);

    c.push(f(&format!("{a0}/policy"), "policy", json!("Other"), sch)?);
    c.push(t.reject(
        &truncate(r, &format!("{a1}/episodes"), 7)?,
        "episode count",
        sch,
    )?);
    c.push(t.reject(
        &copy_field(r, &format!("{e1}/case"), &format!("{e0}/case"))?,
        "episode case",
        sch,
    )?);
    c.push(t.reject(
        &truncate(r, &format!("{e0}/workers"), 5)?,
        "worker count",
        sch,
    )?);
    c.push(t.reject(
        &truncate(r, &format!("{e0}/attempts"), 3)?,
        "attempt count",
        sch,
    )?);
    c.push(b(&format!("{e0}/workers/0/role"), "worker role", 1, sch)?);

    c.push(b(&format!("{e0}/workers/0/io/0"), "worker io", 1, byt)?);
    c.push(b(&format!("{e0}/workers/0/donors/2"), "donors", 1, donor)?);
    c.push(f(
        &format!("{e0}/workers/0/staged/0"),
        "staged identity",
        json!(0),
        ide,
    )?);

    c.push(f(
        &format!("{e1}/conflict"),
        "claimed slot reuse",
        json!("Admitted"),
        gate,
    )?);
    c.push(f(
        &format!("{e1}/third"),
        "lost private slot",
        json!("Unavailable"),
        gate,
    )?);
    c.push(f(
        &format!("{pool}/fourth"),
        "fourth pooled pair",
        json!("Admitted"),
        gate,
    )?);
    c.push(f(
        &format!("{a0}/episodes/0/third"),
        "third combined pair",
        json!("Admitted"),
        gate,
    )?);

    c.push(t.reject(
        &copy_field(r, &format!("{pool}/attempts/2"), &t2)?,
        "publication without credit",
        att,
    )?);
    c.push(f(
        &format!("{t2}/io/1"),
        "wrote NEXT while blocked",
        json!(4096),
        att,
    )?);
    c.push(f(
        &format!("{pool}/attempts/2/depth"),
        "unbilled pooled claim",
        json!(2),
        att,
    )?);
    c.push(f(
        &format!("{failed}/attempts/3/result"),
        "publish after failed cleanup",
        json!("Published"),
        att,
    )?);
    c.push(t.reject(&text(r, &format!("{t0}/marks/0"))?, "phase", att)?);
    c.push(b(&format!("{t0}/io/0"), "attempt io", 1, att)?);
    c.push(b(&format!("{t0}/depth"), "attempt depth", 1, att)?);

    c.push(b(&format!("{t0}/claim/1"), "claim count", 1, clm)?);
    c.push(b(&format!("{t0}/claim/2"), "claim bytes", 1, clm)?);
    c.push(b(&format!("{t0}/claim/0/0/0"), "claim packs", 1, clm)?);

    c.push(f(
        &format!("{t0}/marker"),
        "attempt marker",
        z.clone(),
        mrk,
    )?);
    c.push(f(&format!("{t0}/next"), "attempt next", z.clone(), mrk)?);
    c.push(f(
        &format!("{a1}/episodes/5/attempts/3/next"),
        "missing staged marker",
        Value::Null,
        mrk,
    )?);
    c.push(t.reject(
        &copy_field(
            r,
            &format!("{a1}/episodes/6/attempts/1/marker"),
            &format!("{a1}/episodes/6/attempts/3/marker"),
        )?,
        "lost published marker",
        mrk,
    )?);

    c.push(b(&format!("{t0}/prior/keys"), "prior witness", 1, grt)?);
    c.push(b(&format!("{t0}/fresh/keys"), "fresh witness", 1, grt)?);

    c.push(b(&format!("{e0}/peak/0/bytes"), "peak slot", 1, peak)?);
    c.push(b(
        &format!("{e0}/peak/2/pack/1"),
        "ready work lost its pin",
        1,
        peak,
    )?);
    c.push(t.reject(
        &truncate(r, &format!("{pool}/peak"), 5)?,
        "hidden role",
        peak,
    )?);

    c.push(b(&format!("{cl0}/job"), "cleanup job", 1, clean)?);
    c.push(b(
        &format!("{failed}/cleanups/0/depth"),
        "failed worker freed a credit",
        -1,
        clean,
    )?);
    c.push(b(&format!("{cl0}/io/0"), "cleanup read", 4096, clean)?);
    c.push(t.reject(&text(r, &format!("{cl0}/marks/0"))?, "cleanup marks", clean)?);
    c.push(t.reject(
        &text(r, &format!("{failed}/cleanups/0/result"))?,
        "cleanup result",
        clean,
    )?);

    c.push(f(
        &format!("{e0}/changed"),
        "absent change",
        json!([1, 2]),
        chg,
    )?);
    c.push(b(&format!("{e2}/changed/0"), "changed identity", 1, chg)?);
    c.push(t.reject(
        &copy_field(
            r,
            &format!("{e2}/workers/4/staged"),
            &format!("{e2}/changed"),
        )?,
        "replacement reused inode",
        chg,
    )?);
    c.push(b(
        &format!("{a1}/episodes/3/changed/1"),
        "different donor",
        1,
        chg,
    )?);

    c.push(b(&format!("{e0}/debt/0/bytes"), "debt slot", 1, debt)?);
    c.push(b(
        &format!("{failed}/debt/0/files"),
        "partial cleanup ignored",
        1,
        debt,
    )?);
    c.push(f(
        &format!("{pool}/narrow_refused"),
        "narrow owner accepted six roles",
        json!(false),
        rst,
    )?);

    c.push(t.reject(
        &flip(r, &format!("{e0}/narrow_refused"))?,
        "narrow refusal",
        rst,
    )?);
    c.push(t.reject(&flip(r, &format!("{e0}/wrong_pin"))?, "wrong pin", rst)?);
    c.push(b(&format!("{e0}/expired/keys"), "expired witness", 1, rst)?);
    c.push(t.reject(
        &text(r, &format!("{e0}/stale_ticket"))?,
        "stale ticket",
        rst,
    )?);
    c.push(t.reject(&text(r, &format!("{e0}/blocked"))?, "blocked debt", rst)?);
    c.push(b(&format!("{e0}/recovered"), "recovered count", 1, rst)?);
    c.push(b(&format!("{e0}/repeated"), "repeated count", 1, rst)?);
    c.push(b(
        &format!("{e0}/restored/keys"),
        "restored witness",
        1,
        rst,
    )?);
    c.push(f(
        &format!("{e0}/selected"),
        "selected marker",
        z.clone(),
        rst,
    )?);
    c.push(b(&format!("{e0}/installed/0/0"), "installed id", 1, rst)?);

    c.push(t.reject(
        &truncate(r, &format!("{a1}/sweeps"), 2)?,
        "sweep count",
        "admit sweep count",
    )?);
    c.push(f(
        &format!("{a1}/sweeps/0/answers_sha256"),
        "sweep answer",
        z.clone(),
        "admit sweep: answer",
    )?);
    c.push(f(
        &format!("{a1}/sweeps/0/elapsed_ns"),
        "sweep timing",
        json!(0),
        "admit timing: sweep",
    )?);

    c.push(f("/binary_sha256", "binary pin", z.clone(), pinerr)?);
    c.push(f("/retire_sha256", "retire pin", z, pinerr)?);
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
        "verify-admit",
        &["--retire", "--retire-bin", "--bin", "--pair", "--pair-bin"],
        |trial, raw, report, pin| {
            let mut cases = vec![];
            for role in 0..5 {
                let bank = if role < 2 { 1 } else { 0 };
                let path = format!("sparse/combined/slots/0-{role}-{bank}/{role}.pack");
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
                "sparse/combined/slots/0-0-1/0.root",
                "0.pack",
                "aliased admission file",
                "overlap immutable",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/combined/slots/0-0-1/0.pack",
                "modified admission pack",
                "evidence digest changed",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/combined/slots/0-0-1/0.root",
                "modified admission root",
                "evidence digest changed",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/combined/ACTIVE",
                "modified admission marker",
                "evidence digest changed",
            )?);
            let orphan = trial.dir.join("sparse/combined/slots/0-0-0/0.pack");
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
