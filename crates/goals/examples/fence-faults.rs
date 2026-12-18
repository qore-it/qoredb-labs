//! Negative controls on a disposable D055 fence trial copy.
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
    let o = format!("{h}/opens/0");
    let p = format!("{o}/pairs/0");
    let i = format!("{h}/incidents/0");
    let (trial, lim) = ("wrong fence trial", "fence limits");
    let (src, sch) = ("fence source", "fence schedule");
    let (tim, obs) = ("fence timing", "fence observation");
    let (sw, ctr, inc) = ("fence sweep", "sector counter", "fence incident");
    let pinerr = "evidence digest changed";
    let z = json!("0".repeat(64));
    c.push(f("/schema", "schema", json!("other"), trial)?);
    c.push(t.reject(&truncate(r, "/histories", 1)?, "history count", trial)?);
    c.push(f("/limits/watches", "watches", json!(0), lim)?);
    c.push(f("/limits/queue", "queue", json!(0), lim)?);
    c.push(f(&format!("{h}/dense"), "dense", json!(true), src)?);
    c.push(f(&format!("{h}/root_sha256"), "root", z.clone(), src)?);
    c.push(f(&format!("{h}/copies"), "copies", json!(23), src)?);
    c.push(f(&format!("{o}/adaptive"), "adaptive", json!(true), sch)?);
    c.push(b(&format!("{o}/watches"), "watch coverage", -1, sch)?);
    let m = format!("{h}/opens/2/missing");
    c.push(f(&m, "mask", json!([0, 0]), sch)?);
    c.push(f(&format!("{p}/owner_first"), "order", json!(false), sch)?);
    c.push(f(&format!("{o}/walk_ns"), "open", json!(0), tim)?);
    c.push(f(&format!("{p}/walk/elapsed_ns"), "read", json!(0), tim)?);
    let op = format!("{p}/observations");
    c.push(f(&op, "observations", json!(0), obs)?);
    let ap = format!("{p}/walk/answers_sha256");
    c.push(f(&ap, "answer", z.clone(), sw)?);
    c.push(f(
        &format!("{p}/fenced/answers_sha256"),
        "owner answer",
        z.clone(),
        sw,
    )?);
    c.push(f(&format!("{p}/walk/width"), "width", json!(4096), sw)?);
    c.push(b(&format!("{p}/walk/charge/requests"), "charge", 1, sw)?);
    c.push(b(&format!("{p}/walk/prior_winners"), "earlier", 1, sw)?);
    let wb = format!("{p}/walk/before/task_bytes");
    let wa = format!("{p}/walk/after/task_bytes");
    let fb = format!("{p}/fenced/before/task_bytes");
    c.push(t.reject(&copy_field(r, &wb, &wa)?, "short task", ctr)?);
    c.push(t.reject(&copy_field(r, &fb, &wb)?, "rollback", ctr)?);
    c.push(f(&format!("{i}/status"), "status", json!("accepted"), inc)?);
    c.push(f(&format!("{i}/fault"), "order", json!("Unlink"), inc)?);
    let ib = format!("{i}/before");
    let (is, ir) = (format!("{i}/stale"), format!("{i}/restored"));
    c.push(t.reject(&copy_field(r, &ib, &is)?, "stale answered", inc)?);
    let ist = format!("{h}/incidents/1/stale");
    c.push(t.reject(&copy_field(r, &ist, &ir)?, "witness", inc)?);
    let rb = format!("{h}/incidents/10/checked_bytes");
    c.push(f(&rb, "renewal", json!(0), inc)?);
    let hh = format!("{i}/changed_sha256");
    c.push(f(&hh, "damaged hash", json!("0"), inc)?);
    c.push(f("/columns_sha256", "prior pin", z.clone(), pinerr)?);
    c.push(f("/binary_sha256", "binary pin", z, pinerr)?);
    let stale = change(r, "/qualification", json!("promoted"))?;
    let out = t.run(&serde_json::to_vec(&stale)?, pin)?;
    c.push(check(out, "stale pin", pinerr)?);
    Ok(c)
}

fn main() -> Result<()> {
    execute(
        "verify-fence",
        &["--bin", "--columns", "--columns-bin"],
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
                "scattered/1/4.pack",
                "modified nonwinning pack",
                "evidence digest changed",
            )?);
            Ok(cases)
        },
    )
}
