//! Typed CPU kernel. Owners are trusted; a receipt is not a signature.
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub type Digest32 = [u8; 32];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Scope {
    pub small: u32,
    pub bulk: u32,
    pub generation: u32,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub position: u32,
    pub key: u32,
    pub intent: u8,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Projection {
    pub verdict: u8,
    pub posting: Option<[u64; 4]>,
}

#[derive(Clone)]
pub struct Pack {
    pub scope: Scope,
    pub bodies: Vec<Body>,
    pub index: Vec<Projection>,
}

#[derive(Clone, Copy)]
pub struct Seal {
    pub owner: u8,
    pub tag: Digest32,
}

pub type Decision<T> = Result<T, &'static str>;

const PUT: u8 = 1;
const INSERT: u8 = 2;
const READ: u8 = 3;
const BULK: u8 = 4;
const WRITE: u8 = 1;
const CONFLICT: u8 = 2;
const OBSERVED: u8 = 3;

pub fn build(scope: Scope) -> Pack {
    let mut bodies = vec![];
    let mut index = vec![];
    for position in 0..scope.small + scope.bulk {
        let q = position / 4;
        let (key, intent, len, verdict) = if position >= scope.small {
            (position, BULK, 100000, WRITE)
        } else {
            match position % 4 {
                0 => (2 * q, PUT, 1000, WRITE),
                1 => (2 * q + 1, INSERT, 1000, WRITE),
                2 => (2 * q + 1, INSERT, 1000, CONFLICT),
                _ => (2 * q, READ, 0, OBSERVED),
            }
        };
        let mut bytes = vec![b'.'; len];
        let hits = 1 + ((position + scope.generation) % 13) as usize;
        if len != 0 {
            bytes[0..4].copy_from_slice(&position.to_le_bytes());
            bytes[4..8].copy_from_slice(&scope.generation.to_le_bytes());
            bytes[8..8 + hits].fill(b'#');
        }
        let posting =
            (verdict == WRITE).then_some([position as u64, key as u64, len as u64, hits as u64]);
        index.push(Projection { verdict, posting });
        bodies.push(Body {
            position,
            key,
            intent,
            bytes,
        });
    }
    Pack {
        scope,
        bodies,
        index,
    }
}

fn project(body: &Body, keys: &mut BTreeSet<u32>) -> Decision<Projection> {
    let size = match body.intent {
        READ => 0,
        PUT | INSERT => 1000,
        BULK => 100_000,
        _ => return Err("invalid-intent"),
    };
    if body.bytes.len() != size {
        return Err("body-length");
    }
    let verdict = match body.intent {
        READ => OBSERVED,
        INSERT if keys.contains(&body.key) => CONFLICT,
        _ => WRITE,
    };
    let posting = if verdict == WRITE {
        keys.insert(body.key);
        let hits = body.bytes[8..].iter().filter(|&&v| v == b'#').count();
        Some([
            u64::from(body.position),
            u64::from(body.key),
            body.bytes.len() as u64,
            hits as u64,
        ])
    } else {
        None
    };
    Ok(Projection { verdict, posting })
}

fn seal(scope: Scope, body: &Body, projection: Projection) -> Digest32 {
    let mut hash = Sha256::new();
    hash.update(b"mix-017\0");
    for field in [
        scope.small,
        scope.bulk,
        scope.generation,
        body.position,
        body.key,
        body.bytes.len() as u32,
    ] {
        hash.update(field.to_le_bytes());
    }
    hash.update([body.intent, projection.verdict]);
    if let Some(fields) = projection.posting {
        for value in fields {
            hash.update(value.to_le_bytes());
        }
    }
    hash.update(&body.bytes);
    hash.finalize().into()
}

// The issuer binds its actual inputs, never a regenerated copy of the fixture.
pub fn issue(scope: Scope, input: &[Body]) -> Decision<Vec<Digest32>> {
    let mut keys = BTreeSet::new();
    input
        .iter()
        .map(|b| Ok(seal(scope, b, project(b, &mut keys)?)))
        .collect()
}

fn scan(
    pack: &Pack,
    scope: Scope,
    intent: &[Digest32],
    mut emit: impl FnMut(Digest32),
) -> Decision<()> {
    if pack.scope != scope {
        return Err("scope");
    }
    if pack.index.len() != intent.len()
        || pack.bodies.len() != intent.len()
        || intent.len() != (scope.small + scope.bulk) as usize
    {
        return Err("length");
    }
    let mut keys = BTreeSet::new();
    for (i, ((body, &stored), &required)) in
        pack.bodies.iter().zip(&pack.index).zip(intent).enumerate()
    {
        if body.position as usize != i {
            return Err("position");
        }
        let actual = project(body, &mut keys)?;
        if actual != stored {
            return Err("coverage");
        }
        let tag = seal(scope, body, actual);
        if tag != required {
            return Err("intent");
        }
        emit(tag);
    }
    Ok(())
}

pub fn owner(pack: &Pack, scope: Scope, intent: &[Digest32], id: u8) -> Decision<Vec<Seal>> {
    let mut receipts = Vec::with_capacity(intent.len());
    scan(pack, scope, intent, |tag| {
        receipts.push(Seal { owner: id, tag })
    })?;
    Ok(receipts)
}

pub fn publish(
    intent: &[Digest32],
    pair: [&[Seal]; 2],
    content: Option<(&Pack, Scope)>,
) -> Decision<()> {
    for (id, rows) in pair.into_iter().enumerate() {
        if rows.len() != intent.len() {
            return Err("length");
        }
        for (r, tag) in rows.iter().zip(intent) {
            if r.owner as usize != id {
                return Err("owner");
            }
            if r.tag != *tag {
                return Err("binding");
            }
        }
    }
    if let Some((pack, scope)) = content {
        scan(pack, scope, intent, |_| {})?;
    }
    Ok(())
}

pub fn corruptions(base: &Pack) -> Vec<&'static str> {
    let scope = base.scope;
    let expected = issue(scope, &base.bodies).unwrap();
    let a = owner(base, scope, &expected, 0).unwrap();
    let b = owner(base, scope, &expected, 1).unwrap();
    let mut rejected = vec![];
    let mut check = |name, pack: &Pack, why| {
        assert_eq!(owner(pack, scope, &expected, 1).err(), Some(why));
        assert_eq!(publish(&expected, [&a, &b], Some((pack, scope))), Err(why));
        rejected.push(name);
    };
    let mut copy = base.clone();
    copy.bodies[1].bytes[99] ^= 1;
    check("body", &copy, "intent");
    copy.bodies[1].bytes[99] ^= 1;
    copy.index[1].posting = None;
    check("absent-posting", &copy, "coverage");
    copy.index[1] = base.index[1];
    copy.index[2].verdict = WRITE;
    check("false-commit", &copy, "coverage");
    copy.index[2] = base.index[2];
    copy.scope.generation += 1;
    check("generation", &copy, "scope");
    copy.scope = scope;
    copy.bodies.swap(0, 1);
    check("position", &copy, "position");
    copy.bodies.swap(0, 1);
    copy.bodies[1].intent = PUT;
    check("intent", &copy, "intent");
    let mut swapped = b.clone();
    swapped.swap(0, 1);
    let mut forged = [a.clone(), b.clone()];
    for rows in &mut forged {
        rows[0].tag[0] ^= 1;
    }
    for (name, pair, code) in [
        ("duplicate-owner", [a.as_slice(), a.as_slice()], "owner"),
        ("missing-owner-row", [&a, &b[1..]], "length"),
        ("reordered-receipt", [&a, &swapped], "binding"),
        ("matching-wrong-seals", [&forged[0], &forged[1]], "binding"),
    ] {
        for extra in [None, Some((base, scope))] {
            assert_eq!(publish(&expected, pair, extra), Err(code));
        }
        rejected.push(name);
    }
    rejected
}
