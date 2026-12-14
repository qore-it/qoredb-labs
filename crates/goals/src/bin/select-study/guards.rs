use super::*;
use qoredb_goals::temporal::{
    Choice, PAGE,
    compact::Codec,
    pages::{Request, Scan},
    reader::{Query, State},
};

#[derive(Default)]
struct Tests(Vec<&'static str>);
impl Tests {
    fn require(&mut self, name: &'static str, held: bool) -> Result<()> {
        if !held {
            return Err(format!("unsafe selection: {name}").into());
        }
        self.0.push(name);
        Ok(())
    }
}

const PARTS: [&str; 4] = ["anchor.bin", "records.bin", "feed.bin", "index.bin"];

fn duplicate(src: &Path, dir: &Path) -> Result<Fence> {
    fs::create_dir(dir)?;
    for part in PARTS {
        fs::copy(src.join(part), dir.join(part))?;
    }
    Ok(Fence::allowed(edge::digest(
        b"pinned",
        &[&fs::read(dir.join("anchor.bin"))?],
    )))
}

fn gaps(data: &Path, dir: &Path, tests: &mut Tests) -> Result<()> {
    let src = data.join("history/Gaps-Log");
    let f = duplicate(&src, dir)?;
    let q = Query {
        key: temporal::label("Gaps", 0),
        branch: 1,
        cut: 12,
        page: 1,
        choice: Choice::Latest,
    };
    let mut reader = Reader::new(dir, "Log", f.anchor, true)?;
    let v = reader.point(q, f, f)?.selected.ok_or("no tombstone")?;
    let erased = Fence {
        purged: Some(v.version),
        ..f
    };
    tests.require(
        "erased_delete",
        reader.point(q, erased, erased)?.state == State::NotRetained,
    )?;
    tests.require(
        "erased_transaction",
        reader.transaction(1, 12, erased, erased).is_err(),
    )?;
    let history = Request {
        branch: 1,
        cut: 18,
        page: 1,
        query: Scan::All { key: q.key },
    };
    let cursor = history
        .scan(&mut reader, f, f, None, 4)?
        .next
        .ok_or("missing cursor")?;
    let retry = |r: &mut Reader, request: Request, fence: Fence| {
        request.scan(r, fence, fence, Some(cursor), 4)
    };
    let a = retry(&mut reader, history, f)?;
    let mut reopened = Reader::new(dir, "Log", f.anchor, false)?;
    let b = retry(&mut reopened, history, f)?;
    if a.items.len() != 4
        || serde_json::to_vec(&a.items)? != serde_json::to_vec(&b.items)?
        || a.items
            .iter()
            .zip(&b.items)
            .any(|(x, y)| x.payload != y.payload)
    {
        return Err("unstable retry".into());
    }
    tests.require(
        "new_page",
        retry(&mut reader, Request { page: 2, ..history }, f).is_err(),
    )?;
    tests.require(
        "new_key",
        retry(
            &mut reader,
            Request {
                query: Scan::All { key: q.key + 1 },
                ..history
            },
            f,
        )
        .is_err(),
    )?;
    tests.require(
        "new_selector",
        retry(
            &mut reader,
            Request {
                query: Scan::Changes {
                    key: q.key,
                    lo: 0,
                    hi: 18,
                    recorded: true,
                },
                ..history
            },
            f,
        )
        .is_err(),
    )?;
    tests.require("new_purge", retry(&mut reader, history, erased).is_err())?;
    tests.require(
        "grant_subset",
        retry(&mut reader, history, Fence { branches: 2, ..f }).is_err(),
    )?;
    tests.require(
        "revoked_before_read",
        reader.point(q, Fence { branches: 1, ..f }, f)?.state == State::Unauthorized,
    )?;
    let alt = data.join("history/Gaps-Switch");
    let switched = Fence::allowed(edge::digest(
        b"pinned",
        &[&fs::read(alt.join("anchor.bin"))?],
    ));
    let mut successor = Reader::new(&alt, "Switch", switched.anchor, true)?;
    tests.require(
        "new_generation",
        retry(&mut successor, history, switched).is_err(),
    )?;
    tests.require(
        "cross_pin",
        Reader::new(&alt, "Switch", f.anchor, false).is_err(),
    )?;
    for (part, name) in
        PARTS
            .into_iter()
            .zip(["short_anchor", "short_data", "short_replay", "short_index"])
    {
        let p = dir.join(part);
        let bytes = fs::read(&p)?;
        fs::write(&p, &bytes[..bytes.len() - 1])?;
        tests.require(name, Reader::new(dir, "Log", f.anchor, false).is_err())?;
        fs::write(p, bytes)?;
    }
    let replay = dir.join("feed.bin");
    let mut bytes = fs::read(&replay)?;
    bytes[..32].fill(0);
    fs::write(&replay, &bytes)?;
    tests.require(
        "missing_member",
        index::decode(&bytes).is_err() && reopened.transaction(0, 1, f, f).is_err(),
    )?;
    let mut repeated = fs::read(src.join("feed.bin"))?;
    repeated.copy_within(0..32, 32);
    tests.require("duplicate_member", index::decode(&repeated).is_err())?;
    let mut bad_index = fs::read(dir.join("index.bin"))?;
    bad_index[32] ^= 1;
    fs::write(dir.join("index.bin"), &bad_index)?;
    tests.require("bad_route_cold", reopened.point(q, f, f).is_err())?;
    tests.require(
        "bad_route_hot",
        Reader::new(dir, "Log", f.anchor, true).is_err(),
    )?;
    let records = dir.join("records.bin");
    fs::copy(alt.join("records.bin"), &records)?;
    tests.require("intact_other_run", reader.point(q, f, f).is_err())?;
    let mut raw = fs::read(src.join("records.bin"))?;
    let width = edge::canopy::WIDTH;
    let at = (2 * KEYS * edge::PAGES + 1) * width;
    let (guard, inside) = raw[at..at + width].split_at_mut(qoredb_goals::edge_space::GUARD);
    inside[64 + 12] ^= 1;
    guard.copy_from_slice(&edge::guard(at / width, inside));
    fs::write(records, raw)?;
    tests.require("rehashed_descriptor", reader.point(q, f, f).is_err())?;
    Ok(())
}

fn threshold(data: &Path, dir: &Path, tests: &mut Tests) -> Result<()> {
    let old = duplicate(&data.join("compact/Clock-Steps-1"), dir)?;
    let anchor = dir.join("anchor.bin");
    let mut head = fs::read(&anchor)?;
    let mut table = fs::read(dir.join("index.bin"))?;
    if table[16] != 2 || table[22] != 0 {
        return Err("unexpected Clock boundary".into());
    }
    table[22] = 9;
    let at = 128 + 16 * KEYS;
    head[at..at + 32].copy_from_slice(&edge::digest(b"auxiliary", &[&table[..PAGE]]));
    let root = edge::digest(b"temporal-coverage", &[&head[..96], &head[128..]]);
    head[96..128].copy_from_slice(&root);
    fs::write(dir.join("index.bin"), table)?;
    fs::write(anchor, &head)?;
    let forged = edge::digest(b"pinned", &[&head]);
    tests.require(
        "rehash_under_old_pin",
        Reader::new(dir, "Steps", old.anchor, true).is_err(),
    )?;
    tests.require(
        "rehash_against_replay",
        delta::validate(dir, "Clock", Codec::Steps, 1, forged).is_err(),
    )?;
    let attacker = Fence::allowed(forged);
    let q = Query {
        key: 1,
        branch: 0,
        cut: 18,
        page: 1,
        choice: Choice::Effective(54),
    };
    let mut unadmitted = Reader::new(dir, "Steps", forged, true)?;
    if unadmitted
        .point(q, attacker, attacker)?
        .selected
        .map(|v| v.position)
        != Some(9)
    {
        return Err("mutation did not change the untrusted winner".into());
    }
    Ok(())
}

pub(super) fn test(data: &Path, dir: &Path) -> Result<Value> {
    fs::create_dir(dir)?;
    let mut tests = Tests::default();
    gaps(data, &dir.join("gaps"), &mut tests)?;
    threshold(data, &dir.join("clock"), &mut tests)?;
    Ok(
        json!({"schema":"qoredb-select/guards/v1","qualification_evidence":false,"rejected":tests.0,
        "retry_equal":true,"untrusted_position":9,"admitted_position":18}),
    )
}
