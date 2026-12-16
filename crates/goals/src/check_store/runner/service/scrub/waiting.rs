//! A held group is never credited: every return is refused until its two
//! directories exist, and the service keeps answering from the surviving pair.
use super::{Fixture, HELD, Result, Run, answers, degraded::Held, ensure, tools};
use serde_json::json;

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, mut held: Held) -> Result<Held> {
    let _ = run;
    ensure(
        tools::refused(&mut held.peer, tools::request(u64::from(HELD)))?,
        "a held group admitted a return before its directories existed",
    )?;
    held.refusals += 1;
    ensure(
        tools::refused(&mut held.peer, tools::request(u64::from((HELD + 1) % 4)))?,
        "a different group was returned while one was held",
    )?;
    held.refusals += 1;
    for request in [
        json!({"op": "code_scrub_return"}),
        tools::request(4),
        json!({"op": "code_scrub_return", "group": "1"}),
    ] {
        let mut probe = held.server.connect()?;
        ensure(
            tools::refused(&mut probe, request)?,
            "a malformed return was admitted",
        )?;
        held.refusals += 1;
        held.malformed += 1;
    }
    let status = tools::status(&mut held.peer, f.store)?;
    ensure(
        status == held.status,
        "a refused return changed the held state or credited the prefix",
    )?;
    tools::live(&mut held.peer, f.store, Some(held.mask))?;
    held.answers += answers(&mut held.peer, f)?;
    Ok(held)
}
