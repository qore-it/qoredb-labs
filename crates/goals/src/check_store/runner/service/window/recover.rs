//! Portable recovery of the masked history: a verified backup restores the
//! sealed positions without the external placement or its mask marker.
use super::*;
use std::path::Path;

pub(super) struct Recovered {
    pub head: u64,
    pub external_ranges: u64,
    pub answered: u64,
}

fn path(run: &Run<'_>, name: &str) -> Result<String> {
    let path = Path::new(&run.session.work).join(name);
    path.to_str()
        .map(str::to_string)
        .ok_or_else(|| invalid("a window scratch path is not UTF-8"))
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    windowed: &routed::Placed,
) -> Result<Recovered> {
    let package = path(run, "window-package")?;
    let restored = path(run, "window-restored")?;
    let backup = run
        .cmd(vec![
            "backup".into(),
            windowed.root.clone(),
            package.clone(),
            "--tier-code".into(),
            windowed.dir.clone(),
        ])?
        .0;
    let verified = run.cmd(vec!["verify".into(), package.clone()])?.0;
    ensure(
        verified == backup && backup["sha256"].as_str().is_some_and(|s| s.len() == 64),
        "the coded backup is not a verified portable package",
    )?;
    let restored_report = run
        .cmd(vec!["restore".into(), package.clone(), restored.clone()])?
        .0;
    ensure(
        restored_report == backup,
        "the restored store differs from its verified package",
    )?;

    let server = Host::plain(run, &restored, f.store, "window-restored.log")?;
    let mut peer = server.connect()?;
    let info = peer.rpc(serde_json::json!({"op":"info"}))?;
    ensure(
        info["store_id"] == serde_json::json!(f.store) && info["head"] == serde_json::json!(RANGES),
        "the portable restore changed the store identity or head",
    )?;
    let answered = answers(&mut peer, f)?;
    let placement = Reported::parse(peer.code_placement()?)?;
    ensure(
        !placement.enabled
            && !placement.durable
            && placement.external_through == 0
            && placement.external_ranges == 0
            && placement.marker_bytes == 0,
        "a portable restore kept external placement or its marker",
    )?;
    server.finish(run)?;

    let audit = run
        .cmd(vec!["audit".into(), restored, "--after".into(), "0".into()])?
        .0;
    ensure(
        audit["transactions"] == serde_json::json!(RANGES)
            && audit["events"] == serde_json::json!(RANGES)
            && audit.get("next") == Some(&serde_json::Value::Null)
            && answered == RANGES,
        "the restored history needed its tier or lost a position",
    )?;
    Ok(Recovered {
        head: RANGES,
        external_ranges: placement.external_ranges,
        answered,
    })
}
