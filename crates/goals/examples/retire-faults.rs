//! Negative controls on a disposable D059 retirement trial copy.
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
    let inline = "/histories/0/arms/0";
    let arm = "/histories/0/arms/1";
    let win = "/histories/0/arms/1/windows/0";
    let ev = "/histories/0/arms/1/windows/0/events/0";
    let cut = format!("{ev}/cut");
    let w0 = format!("{ev}/workers/0");
    let cl = format!("{ev}/cleanup");
    let sw = format!("{win}/sweeps/0");
    let inc0 = format!("{arm}/incidents/0");
    let inc2 = format!("{arm}/incidents/2");
    let inc6 = format!("{arm}/incidents/6");
    let inc7 = format!("{arm}/incidents/7");
    let inc11 = format!("{arm}/incidents/11");
    let (trial, src, sch, ide) = (
        "wrong retire trial",
        "retire source",
        "retire schedule",
        "retire identity",
    );
    let (tim, debt, byt, gr) = (
        "retire timing",
        "retire debt",
        "retire bytes",
        "retire grant",
    );
    let (ctr, rep, swp, inc) = (
        "sector counter",
        "pair replay",
        "retire sweep",
        "retire incident",
    );
    let (pid, pim, pby) = ("pair identity", "pair timing", "pair bytes");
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
    c.push(f(
        &format!("{inline}/cloned"),
        "clone count",
        json!(23),
        src,
    )?);

    c.push(f(
        &format!("{inline}/queued"),
        "queued order",
        json!(true),
        sch,
    )?);
    c.push(t.reject(
        &truncate(r, &format!("{arm}/windows"), 2)?,
        "window count",
        sch,
    )?);
    c.push(t.reject(
        &truncate(r, &format!("{win}/events"), 1)?,
        "event count",
        sch,
    )?);
    c.push(f(&format!("{w0}/volume"), "volume", json!(1), sch)?);
    c.push(f(&format!("{w0}/role"), "role", json!(1), sch)?);
    c.push(f(&format!("{w0}/donors"), "donors", json!([0, 1, 2]), sch)?);
    c.push(f(&format!("{cut}/mask"), "cut mask", json!(1), sch)?);
    c.push(f(
        &format!("{cut}/masks"),
        "omitted role",
        json!([1, 0]),
        sch,
    )?);
    c.push(f(&format!("{cut}/banks"), "cut banks", json!([1, 0]), sch)?);

    c.push(b(&format!("{w0}/old/0"), "old identity", 1, pid)?);
    c.push(b(&format!("{w0}/staged/0"), "staged identity", 1, pid)?);

    c.push(f(
        &format!("{cut}/selected_sha256"),
        "selected hash",
        z.clone(),
        ide,
    )?);
    c.push(b(
        &format!("{cut}/installed/0/0"),
        "installed identity",
        1,
        ide,
    )?);
    c.push(b(&format!("{ev}/packs/0/0"), "ticket packs", 1, ide)?);

    c.push(t.reject(
        &copy_field(r, &format!("{w0}/marks/0/1"), &format!("{w0}/marks/1/1"))?,
        "worker marks",
        pim,
    )?);

    c.push(f(
        &format!("{cut}/marks/0/0"),
        "cut order",
        json!("Built"),
        tim,
    )?);
    c.push(f(&format!("{cut}/held_end_ns"), "held_end", json!(0), tim)?);
    c.push(f(
        &format!("{cut}/resume_ns"),
        "no response",
        json!(0),
        tim,
    )?);
    c.push(t.reject(
        &copy_field(r, &format!("{cut}/start_ns"), &format!("{ev}/free_ns"))?,
        "free before publication",
        tim,
    )?);
    c.push(t.reject(
        &copy_field(r, &format!("{cl}/marks/0/1"), &format!("{cl}/marks/1/1"))?,
        "cleanup order",
        tim,
    )?);
    c.push(f(
        &format!("{win}/total_ns"),
        "window total",
        json!(0),
        tim,
    )?);
    c.push(f(&format!("{arm}/restart_ns"), "restart", json!(0), tim)?);

    c.push(b(&format!("{ev}/bytes"), "bytes", 1, debt)?);
    c.push(f(&format!("{ev}/depth"), "depth zero", json!(0), debt)?);
    c.push(f(&format!("{ev}/depth"), "depth peak", json!(3), debt)?);
    c.push(b(&format!("{cut}/retired"), "retired count", 1, debt)?);
    c.push(b(&format!("{cl}/removed"), "removed count", 1, debt)?);
    c.push(t.reject(
        &truncate(r, &format!("{cl}/marks"), 6)?,
        "unconfirmed cleanup sync",
        debt,
    )?);
    c.push(f(
        &format!("{cl}/marks/0/0"),
        "cleanup phase",
        json!("Released"),
        debt,
    )?);
    c.push(f(
        &format!("{ev}/replay"),
        "replay",
        json!("Accepted"),
        debt,
    )?);
    c.push(f(
        &format!("{win}/outstanding"),
        "outstanding",
        json!(1),
        debt,
    )?);

    c.push(b(&format!("{cut}/io/0"), "selector io", 1, byt)?);
    c.push(b(&format!("{cl}/io/0"), "extra cleanup read", 4096, byt)?);
    c.push(b(&format!("{cl}/io/1"), "extra cleanup write", 4096, byt)?);

    c.push(b(&format!("{w0}/pack"), "pack charge", 1, pby)?);
    c.push(b(&format!("{w0}/table"), "table charge", 1, pby)?);

    c.push(t.reject(
        &copy_field(
            r,
            &format!("{w0}/before/task_bytes"),
            &format!("{w0}/after/task_bytes"),
        )?,
        "short worker",
        ctr,
    )?);
    c.push(b(
        &format!("{w0}/after/task_bytes"),
        "replay surplus",
        163840,
        rep,
    )?);

    c.push(f(
        &format!("{sw}/answers_sha256"),
        "sweep answer",
        z.clone(),
        swp,
    )?);
    c.push(b(&format!("{sw}/cross_links"), "sweep link", 1, swp)?);
    c.push(b(&format!("{sw}/charge/data/0"), "sweep charge", 1, swp)?);
    c.push(t.reject(
        &truncate(r, &format!("{win}/sweeps"), 2)?,
        "sweep count",
        swp,
    )?);

    let stale = json!({"Refusal": ["Stale", "Stale"]});
    for k in ["entry", "stale"] {
        c.push(t.reject(
            &copy_field(r, &format!("{cut}/fresh"), &format!("{cut}/{k}"))?,
            k,
            gr,
        )?);
    }
    c.push(f(
        &format!("{cut}/serving/result"),
        "pre-cleanup service unavailable",
        stale.clone(),
        gr,
    )?);
    c.push(f(
        &format!("{cut}/held/result"),
        "held witness",
        stale.clone(),
        gr,
    )?);
    c.push(f(
        &format!("{arm}/expired/result"),
        "expired grant",
        json!({"Answers": z.clone()}),
        gr,
    )?);
    c.push(f(
        &format!("{arm}/restored/result"),
        "restored grant",
        stale,
        gr,
    )?);

    c.push(f(
        &format!("{inc0}/fault"),
        "fault order",
        json!("AfterOne"),
        inc,
    )?);
    c.push(f(&format!("{inc0}/markers/0"), "markers", z.clone(), inc)?);
    c.push(f(
        &format!("{inc11}/trace/1/0"),
        "active failure",
        json!("Unavailable"),
        inc,
    )?);
    c.push(f(
        &format!("{inc0}/recovered"),
        "recovered count",
        json!(1),
        inc,
    )?);
    c.push(f(
        &format!("{inc0}/trace/1/0"),
        "trace order",
        json!("Unlinked"),
        inc,
    )?);
    c.push(f(&format!("{inc0}/blocked"), "blocked", json!(true), inc)?);
    c.push(f(
        &format!("{inc2}/stale_ticket"),
        "lost claim replay",
        json!("Unavailable"),
        inc,
    )?);
    c.push(b(&format!("{inc2}/reused/0/0"), "reused old id", 1, inc)?);
    c.push(f(
        &format!("{inc0}/old/result"),
        "old answer",
        json!({"Answers": z.clone()}),
        inc,
    )?);
    c.push(f(
        &format!("{inc0}/live/result"),
        "live answer",
        json!({"Refusal": ["Stale", "Stale"]}),
        inc,
    )?);
    c.push(f(
        &format!("{inc0}/expired/result"),
        "stale answer",
        json!({"Answers": z.clone()}),
        inc,
    )?);
    c.push(f(
        &format!("{inc0}/wrong_pin"),
        "wrong selection accepted",
        json!(false),
        inc,
    )?);
    c.push(f(
        &format!("{inc0}/depths/1"),
        "depth peaks",
        json!(3),
        inc,
    )?);
    c.push(f(
        &format!("{inc6}/trace/1/0"),
        "partial before",
        json!("Stale"),
        inc,
    )?);
    c.push(f(
        &format!("{inc7}/trace/2/0"),
        "partial after",
        json!("Stale"),
        inc,
    )?);

    c.push(f("/binary_sha256", "binary pin", z.clone(), pinerr)?);
    c.push(f("/pair_sha256", "pair pin", z, pinerr)?);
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
        "verify-retire",
        &["--bin", "--pair", "--pair-bin"],
        |trial, raw, report, pin| {
            let mut cases = vec![];
            for role in 0..5 {
                let path = format!("sparse/inline/slots/0-{role}-0/{role}.pack");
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
                "sparse/inline/slots/0-2-0/2.root",
                "2.pack",
                "aliased retire file",
                "overlap immutable",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/inline/slots/0-3-0/3.pack",
                "modified pack",
                "evidence digest changed",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/inline/slots/0-1-0/1.root",
                "modified root",
                "evidence digest changed",
            )?);
            cases.push(corrupt(
                trial,
                raw,
                "sparse/inline/ACTIVE",
                "modified active marker",
                "evidence digest changed",
            )?);
            let orphan = trial.dir.join("sparse/inline/slots/0-0-1/0.pack");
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
