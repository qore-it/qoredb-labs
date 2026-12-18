//! Negative controls on a disposable D056 custody trial copy.
mod holder_trial;
use holder_trial::{
    Result, Trial, alias, bump, change, check, copy_field, corrupt, execute, truncate, writable,
};
use serde_json::{Value, json};

fn faults(t: &Trial<'_>, r: &Value, pin: &str) -> Result<Vec<Value>> {
    let mut c = vec![];
    let f = |p: &str, l: &str, v: Value, w: &str| t.reject(&change(r, p, v)?, l, w);
    let b = |p: &str, l: &str, d: i64, w: &str| t.reject(&bump(r, p, d)?, l, w);
    let h = "/histories/0";
    let tr = format!("{h}/transfers/0");
    let (trial, src) = ("wrong custody trial", "custody source");
    let (sch, ide, byt) = ("custody schedule", "custody identity", "custody bytes");
    let (tim, ctr, rep) = ("custody timing", "sector counter", "custody replay");
    let (gr, sw, inc) = ("custody grant", "custody sweep", "custody incident");
    let pinerr = "evidence digest changed";
    let z = json!("0".repeat(64));
    c.push(f("/schema", "schema", json!("other"), trial)?);
    c.push(t.reject(&truncate(r, "/histories", 1)?, "history count", trial)?);
    c.push(f(&format!("{h}/dense"), "dense", json!(true), src)?);
    c.push(f(&format!("{h}/root_sha256"), "root", z.clone(), src)?);
    c.push(f(&format!("{h}/cloned"), "clones", json!(23), src)?);
    c.push(t.reject(
        &truncate(r, &format!("{h}/transfers"), 9)?,
        "transfers",
        sch,
    )?);
    c.push(f(&format!("{tr}/full"), "full", json!(false), sch)?);
    c.push(f(
        &format!("{tr}/initial"),
        "initial mask",
        json!([1, 0]),
        sch,
    )?);
    c.push(f(
        &format!("{tr}/watches"),
        "watches",
        json!([15, 16]),
        sch,
    )?);
    c.push(f(&format!("{tr}/donors"), "donors", json!([1, 2, 4]), sch)?);
    c.push(f(&format!("{tr}/old"), "old identity", json!([0, 0]), ide)?);
    c.push(b(&format!("{tr}/staged/1"), "staged identity", 1, ide)?);
    c.push(b(
        &format!("{h}/transfers/1/old/1"),
        "lost prior installation",
        1,
        ide,
    )?);
    c.push(f(
        &format!("{h}/transfers/4/selected"),
        "credited missing role",
        json!([3, 0]),
        sch,
    )?);
    c.push(f(
        &format!("{tr}/pack_sha256"),
        "pack hash",
        json!("0"),
        ide,
    )?);
    c.push(b(&format!("{tr}/read_bytes/0"), "read bytes", 1, byt)?);
    c.push(b(&format!("{tr}/root_bytes"), "root bytes", 1, byt)?);
    c.push(b(&format!("{tr}/stage_bytes"), "stage bytes", 1, byt)?);
    c.push(f(&format!("{tr}/stage_ns"), "stage clock", json!(0), tim)?);
    c.push(t.reject(
        &copy_field(r, &format!("{tr}/isolate_ns"), &format!("{tr}/pause_ns"))?,
        "pause sum",
        tim,
    )?);
    let t1 = format!("{h}/transfers/1");
    c.push(t.reject(
        &copy_field(
            r,
            &format!("{t1}/readback/before/task_bytes"),
            &format!("{t1}/readback/after/task_bytes"),
        )?,
        "short direct task",
        ctr,
    )?);
    c.push(f(
        &format!("{tr}/readback/before/task_bytes"),
        "counter rollback",
        json!(0),
        ctr,
    )?);
    let pack = r
        .pointer(&format!("{tr}/stage_bytes"))
        .and_then(Value::as_i64)
        .ok_or("missing pack size")?;
    c.push(b(
        &format!("{tr}/install/after/task_bytes"),
        "install replay",
        pack,
        rep,
    )?);
    c.push(b(
        &format!("{t1}/install/after/task_bytes"),
        "extra table read",
        163840,
        rep,
    )?);
    c.push(t.reject(
        &copy_field(r, &format!("{tr}/paused"), &format!("{tr}/before"))?,
        "before grant",
        gr,
    )?);
    c.push(t.reject(
        &copy_field(r, &format!("{tr}/current"), &format!("{tr}/paused"))?,
        "paused grant",
        gr,
    )?);
    let s0 = format!("{tr}/sweeps/0");
    c.push(f(
        &format!("{s0}/answers_sha256"),
        "sweep answer",
        z.clone(),
        sw,
    )?);
    c.push(b(&format!("{s0}/charge/requests"), "sweep charge", 1, sw)?);
    c.push(b(
        &format!("{s0}/cross_links"),
        "predecessor transfer",
        1,
        sw,
    )?);
    c.push(t.reject(&truncate(r, &format!("{tr}/sweeps"), 2)?, "sweep count", sw)?);
    let i0 = format!("{h}/incidents/0");
    c.push(t.reject(
        &copy_field(
            r,
            &format!("{tr}/current"),
            &format!("{h}/incidents/6/concurrent"),
        )?,
        "stale concurrent answer",
        inc,
    )?);
    c.push(f(
        &format!("{i0}/result"),
        "incident result",
        json!("Corrupt"),
        inc,
    )?);
    c.push(f(
        &format!("{i0}/changed_sha256"),
        "incident digest",
        json!("0"),
        inc,
    )?);
    c.push(t.reject(
        &truncate(r, &format!("{h}/incidents"), 11)?,
        "incident count",
        inc,
    )?);
    c.push(f("/binary_sha256", "binary pin", z.clone(), pinerr)?);
    c.push(f("/fence_sha256", "fence pin", z, pinerr)?);
    let stale = change(r, "/qualification", json!("promoted"))?;
    let out = t.run(&serde_json::to_vec(&stale)?, pin)?;
    c.push(check(out, "stale pin", pinerr)?);
    Ok(c)
}

fn main() -> Result<()> {
    execute(
        "verify-custody",
        &["--bin", "--fence", "--fence-bin"],
        |trial, raw, report, pin| {
            let mut cases = faults(trial, report, pin)?;
            cases.push(writable(
                trial,
                raw,
                "scattered/0/4.pack",
                "writable fence file",
                "fence immutable",
            )?);
            cases.push(alias(
                trial,
                raw,
                "sparse/0/2.root",
                "0.root",
                "aliased fence file",
                "fence immutable",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "scattered/0/2.pack",
                "modified nonwinning pack",
                "evidence digest changed",
            )?);
            Ok(cases)
        },
    )
}
