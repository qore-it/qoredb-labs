use super::*;

const T_DATA: &[u8] = &[5];
const T_NOTICE: &[u8] = &[3];
const T_NDG: &[u8] = &[3, 4, 5];

fn cfg(domain: [u8; 16]) -> Value {
    json!({
        "domain": domain,
        "generation": 1,
        "design": "Complete",
        "placement": [10, 20, 30]
    })
}

fn base() -> data::Frame {
    data::Frame {
        session: 7,
        sequence: 11,
        digest: String::new(),
        body_sha256: None,
        body_bytes: 0,
        copied: 0,
        requested: 0,
        retired: 7,
        before_ns: 1,
        after_ns: 2,
    }
}

fn copy_frame(f: &data::Frame) -> data::Frame {
    data::Frame {
        session: f.session,
        sequence: f.sequence,
        digest: f.digest.clone(),
        body_sha256: f.body_sha256.clone(),
        body_bytes: f.body_bytes,
        copied: f.copied,
        requested: f.requested,
        retired: f.retired,
        before_ns: f.before_ns,
        after_ns: f.after_ns,
    }
}

fn request(config: &Value, member: u8, call: &Value) -> String {
    format!(
        "{{\"config\":{},\"member\":{},\"term\":2,\"call\":{}}}",
        config, member, call
    )
}

fn raw_request(config: &Value, member: u8, body: &str) -> String {
    format!(
        "{{\"config\":{},\"member\":{},\"term\":2,\"call\":{}}}",
        config, member, body
    )
}

fn exchange(request: String, response: Option<String>) -> order::Exchange {
    order::Exchange {
        start_ns: 0,
        finish_ns: 1,
        request,
        response,
        vote: None,
        probing: None,
        cut: None,
    }
}

fn copies(entries: &[order::Exchange]) -> Vec<order::Exchange> {
    entries
        .iter()
        .map(|e| exchange(e.request.clone(), e.response.clone()))
        .collect()
}

fn hex32(s: &str) -> [u8; 32] {
    assert_eq!(s.len(), 64);
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).expect("hex");
    }
    out
}

fn header_bytes(
    opcode: u8,
    member: u8,
    domain: [u8; 16],
    generation: u64,
    f: &data::Frame,
) -> Vec<u8> {
    let mut h = vec![0u8; 64];
    h[0..4].copy_from_slice(b"QD67");
    h[4] = opcode;
    h[5] = member;
    h[6] = 1;
    h[7] = 0;
    h[8..24].copy_from_slice(&domain);
    h[24..32].copy_from_slice(&generation.to_be_bytes());
    h[32..35].copy_from_slice(&[10, 20, 30]);
    h[35..40].fill(0);
    h[40..48].copy_from_slice(&2u64.to_be_bytes());
    h[48..56].copy_from_slice(&f.session.to_be_bytes());
    h[56..64].copy_from_slice(&f.sequence.to_be_bytes());
    h
}

fn inspect_case(domain: [u8; 16]) -> (Vec<order::Exchange>, Value, u64, [[u8; 16]; 2]) {
    let config = cfg(domain);
    let head = json!({
        "slot": 5,
        "digest": sha256_hex(b"inspect-head"),
        "policy": 7
    });
    let volumes = [[1u8; 16], [2u8; 16]];
    let replayed = 3;
    let entries = (0u8..3)
        .map(|member| {
            let call = json!("Inspect");
            let response = (member < 2).then(|| {
                let status = json!({
                    "config": &config,
                    "member": member,
                    "term": 2,
                    "head": &head,
                    "accepted": null,
                    "volumes": &volumes
                });
                let value = json!({"Status": [status, replayed]});
                json!({
                    "member": member,
                    "config": &config,
                    "term": 2,
                    "value": {"Ok": value}
                })
                .to_string()
            });
            exchange(request(&config, member, &call), response)
        })
        .collect();
    (entries, head, replayed, volumes)
}

fn inspect_digest(
    domain: [u8; 16],
    f: &data::Frame,
    head: &Value,
    replayed: u64,
    volumes: [[u8; 16]; 2],
) -> String {
    let mut bytes = Vec::new();
    for member in 0u8..3 {
        bytes.extend(header_bytes(1, member, domain, 1, f));
    }
    let slot = head["slot"].as_u64().expect("slot");
    let policy = head["policy"].as_u64().expect("policy");
    let digest = hex32(head["digest"].as_str().expect("digest"));
    for member in 0u8..2 {
        bytes.extend(header_bytes(2, member, domain, 1, f));
        bytes.extend(slot.to_be_bytes());
        bytes.extend(policy.to_be_bytes());
        bytes.extend(digest);
        bytes.extend(volumes[0]);
        bytes.extend(volumes[1]);
        bytes.extend(replayed.to_be_bytes());
        bytes.extend([0u8; 8]);
    }
    sha256_hex(&bytes)
}

fn inspect_frame(
    domain: [u8; 16],
    head: &Value,
    replayed: u64,
    volumes: [[u8; 16]; 2],
) -> data::Frame {
    let mut f = base();
    f.digest = inspect_digest(domain, &f, head, replayed, volumes);
    f
}

fn refs(entries: &[order::Exchange]) -> Vec<&order::Exchange> {
    entries.iter().collect()
}

fn offer_ops(path: data::Path) -> ([&'static [u8]; 3], u8, u8) {
    match path {
        data::Path::Push => ([T_DATA, T_DATA, T_DATA], 7, 0),
        data::Path::FetchEarly => ([T_DATA, T_NDG, T_NOTICE], 3, 2),
        data::Path::FetchLate => ([T_DATA, T_NDG, T_NDG], 7, 6),
        data::Path::Resident => panic!("resident"),
    }
}

fn offer_digest(domain: [u8; 16], f: &data::Frame, body: &str, ops: [&[u8]; 3]) -> String {
    let digest = hex32(&sha256_hex(body.as_bytes()));
    let len = body.len() as u64;
    let mut bytes = Vec::new();
    for (member, list) in ops.iter().enumerate() {
        for &opcode in *list {
            bytes.extend(header_bytes(opcode, member as u8, domain, 1, f));
            bytes.extend(len.to_be_bytes());
            bytes.extend(digest);
        }
    }
    sha256_hex(&bytes)
}

fn offer_entries(config: &Value, call: &Value) -> Vec<order::Exchange> {
    (0u8..3)
        .map(|member| {
            let response = (member < 2).then(|| {
                json!({
                    "member": member,
                    "config": config,
                    "term": 2,
                    "value": {"Ok": {"Offered": []}}
                })
                .to_string()
            });
            exchange(request(config, member, call), response)
        })
        .collect()
}

fn offer_case(domain: [u8; 16], path: data::Path) -> (Vec<order::Exchange>, data::Frame) {
    let config = cfg(domain);
    let call = json!({"Offer": ["payload", 2]});
    let entries = offer_entries(&config, &call);
    let body = call.to_string();
    let (ops, copied, requested) = offer_ops(path);
    let mut f = base();
    f.body_bytes = body.len() as u64;
    f.body_sha256 = Some(sha256_hex(body.as_bytes()));
    f.copied = copied;
    f.requested = requested;
    f.digest = offer_digest(domain, &f, &body, ops);
    (entries, f)
}

#[test]
fn canonical_inspect_and_offer_pass_for_any_permutation() {
    let domain = [4u8; 16];
    let (entries, head, replayed, volumes) = inspect_case(domain);
    let f = inspect_frame(domain, &head, replayed, volumes);
    for order in [[0usize, 1, 2], [2, 0, 1], [1, 2, 0]] {
        let ordered: Vec<&order::Exchange> = order.iter().map(|&i| &entries[i]).collect();
        for path in [
            data::Path::Push,
            data::Path::FetchEarly,
            data::Path::FetchLate,
        ] {
            check(&f, path, &ordered).unwrap();
        }
    }
    for path in [
        data::Path::Push,
        data::Path::FetchEarly,
        data::Path::FetchLate,
    ] {
        let (entries, f) = offer_case(domain, path);
        let ordered: Vec<&order::Exchange> = [2usize, 0, 1].iter().map(|&i| &entries[i]).collect();
        check(&f, path, &ordered).unwrap();
    }
}

#[test]
fn adverse_tickets_masks_and_paths_are_rejected() {
    let domain = [5u8; 16];
    let (entries, head, replayed, volumes) = inspect_case(domain);
    let good = inspect_frame(domain, &head, replayed, volumes);
    {
        let refs = refs(&entries);
        let mut f = copy_frame(&good);
        f.session = 0;
        assert!(check(&f, data::Path::Push, &refs).is_err());
        f = copy_frame(&good);
        f.sequence = 0;
        assert!(check(&f, data::Path::Push, &refs).is_err());
        f = copy_frame(&good);
        f.retired = 6;
        assert!(check(&f, data::Path::Push, &refs).is_err());
        f = copy_frame(&good);
        f.copied = 1;
        assert!(check(&f, data::Path::Push, &refs).is_err());
        f = copy_frame(&good);
        f.requested = 1;
        assert!(check(&f, data::Path::Push, &refs).is_err());
        f = copy_frame(&good);
        f.body_bytes = 1;
        assert!(check(&f, data::Path::Push, &refs).is_err());
        f = copy_frame(&good);
        f.body_sha256 = Some(sha256_hex(b"x"));
        assert!(check(&f, data::Path::Push, &refs).is_err());
        assert!(check(&good, data::Path::Resident, &refs).is_err());
        f = copy_frame(&good);
        f.session += 1;
        assert!(check(&f, data::Path::Push, &refs).is_err());
        f = copy_frame(&good);
        f.sequence += 1;
        assert!(check(&f, data::Path::Push, &refs).is_err());
    }
    let (offer, offer_good) = offer_case(domain, data::Path::FetchEarly);
    let offer_refs = refs(&offer);
    let mut f = copy_frame(&offer_good);
    f.body_bytes += 1;
    assert!(check(&f, data::Path::FetchEarly, &offer_refs).is_err());
    f = copy_frame(&offer_good);
    f.body_sha256 = None;
    assert!(check(&f, data::Path::FetchEarly, &offer_refs).is_err());
    f = copy_frame(&offer_good);
    f.body_sha256 = f.body_sha256.as_ref().map(|s| s.to_uppercase());
    assert!(check(&f, data::Path::FetchEarly, &offer_refs).is_err());
    f = copy_frame(&offer_good);
    f.copied = 7;
    assert!(check(&f, data::Path::FetchEarly, &offer_refs).is_err());
    f = copy_frame(&offer_good);
    f.requested = 0;
    assert!(check(&f, data::Path::FetchEarly, &offer_refs).is_err());
    assert!(check(&offer_good, data::Path::Resident, &offer_refs).is_err());
    let (push, push_good) = offer_case(domain, data::Path::Push);
    let mut f = copy_frame(&push_good);
    f.requested = 2;
    assert!(check(&f, data::Path::Push, &refs(&push)).is_err());
    let (late, late_good) = offer_case(domain, data::Path::FetchLate);
    let mut f = copy_frame(&late_good);
    f.copied = 3;
    assert!(check(&f, data::Path::FetchLate, &refs(&late)).is_err());
    f = copy_frame(&late_good);
    f.digest.push('0');
    assert!(check(&f, data::Path::FetchLate, &refs(&late)).is_err());
}

#[test]
fn adverse_inspect_status_and_envelope_bindings_are_rejected() {
    let domain = [6u8; 16];
    let (entries, head, replayed, volumes) = inspect_case(domain);
    let f = inspect_frame(domain, &head, replayed, volumes);
    let mutate = |edit: fn(&mut Value)| -> Vec<order::Exchange> {
        let mut copy = copies(&entries);
        let raw = copy[0].response.as_ref().expect("response");
        let mut value: Value = serde_json::from_str(raw).expect("json");
        edit(&mut value);
        copy[0].response = Some(value.to_string());
        copy
    };
    let cases: [fn(&mut Value); 16] = [
        |v| v["value"]["Ok"]["Status"][0]["enrollment"] = json!(null),
        |v| v["value"]["Ok"]["Status"][0]["accepted"] = json!({"term": 1}),
        |v| v["value"]["Ok"]["Status"][0]["config"]["generation"] = json!(2),
        |v| v["value"]["Ok"]["Status"][0]["member"] = json!(1),
        |v| v["value"]["Ok"]["Status"][0]["term"] = json!(3),
        |v| v["value"]["Ok"]["Status"][0]["head"]["slot"] = json!(6),
        |v| v["value"]["Ok"]["Status"][0]["head"]["policy"] = json!(8),
        |v| {
            let upper = v["value"]["Ok"]["Status"][0]["head"]["digest"]
                .as_str()
                .expect("digest")
                .to_uppercase();
            v["value"]["Ok"]["Status"][0]["head"]["digest"] = json!(upper);
        },
        |v| v["value"]["Ok"]["Status"][0]["head"]["extra"] = json!(1),
        |v| v["value"]["Ok"]["Status"][0]["volumes"][0][0] = json!(256),
        |v| v["value"]["Ok"]["Status"][0]["volumes"][0] = json!(vec![0; 15]),
        |v| v["value"]["Ok"]["Status"][1] = json!("3"),
        |v| v["value"]["Ok"]["extra"] = json!(1),
        |v| v["extra"] = json!(1),
        |v| v["member"] = json!(1),
        |v| v["value"] = json!({"Err": "Stale"}),
    ];
    for edit in cases {
        let changed = mutate(edit);
        assert!(check(&f, data::Path::Push, &refs(&changed)).is_err());
    }
    let mut bad = copies(&entries);
    let mut req: Value = serde_json::from_str(&bad[0].request).expect("request");
    req["term"] = json!(3);
    bad[0].request = req.to_string();
    assert!(check(&f, data::Path::Push, &refs(&bad)).is_err());
    bad = copies(&entries);
    let mut req: Value = serde_json::from_str(&bad[0].request).expect("request");
    req["extra"] = json!(1);
    bad[0].request = req.to_string();
    assert!(check(&f, data::Path::Push, &refs(&bad)).is_err());
    bad = copies(&entries);
    let mut req: Value = serde_json::from_str(&bad[2].request).expect("request");
    req["config"]["generation"] = json!(2);
    bad[2].request = req.to_string();
    assert!(check(&f, data::Path::Push, &refs(&bad)).is_err());
    bad = copies(&entries);
    let mut req: Value = serde_json::from_str(&bad[2].request).expect("request");
    req["member"] = json!(1);
    bad[2].request = req.to_string();
    assert!(check(&f, data::Path::Push, &refs(&bad)).is_err());
    bad = copies(&entries);
    bad[0].response = None;
    assert!(check(&f, data::Path::Push, &refs(&bad)).is_err());
    bad = copies(&entries);
    bad[2].response = Some("{}".into());
    assert!(check(&f, data::Path::Push, &refs(&bad)).is_err());
}

#[test]
fn adverse_offer_body_and_response_bindings_are_rejected() {
    let domain = [7u8; 16];
    let config = cfg(domain);
    let (entries, f) = offer_case(domain, data::Path::Push);
    let call = json!({"Offer": ["payload", 2]});
    let mut bad = offer_entries(&config, &call);
    bad[1].request = raw_request(&config, 1, "{\"Offer\": [\"payload\",2]}");
    assert!(check(&f, data::Path::Push, &refs(&bad)).is_err());
    bad = offer_entries(&config, &call);
    bad[2].request = request(&config, 2, &json!({"Offer": ["other", 2]}));
    assert!(check(&f, data::Path::Push, &refs(&bad)).is_err());
    let huge = json!({"Offer": ["a".repeat(65_536)]});
    let huge_entries = offer_entries(&config, &huge);
    let huge_body = huge.to_string();
    let (ops, copied, requested) = offer_ops(data::Path::Push);
    let mut huge_frame = base();
    huge_frame.body_bytes = huge_body.len() as u64;
    huge_frame.body_sha256 = Some(sha256_hex(huge_body.as_bytes()));
    huge_frame.copied = copied;
    huge_frame.requested = requested;
    huge_frame.digest = offer_digest(domain, &huge_frame, &huge_body, ops);
    assert!(check(&huge_frame, data::Path::Push, &refs(&huge_entries)).is_err());
    bad = offer_entries(&config, &call);
    bad[0].response = None;
    assert!(check(&f, data::Path::Push, &refs(&bad)).is_err());
    bad = offer_entries(&config, &call);
    bad[2].response = Some("{}".into());
    assert!(check(&f, data::Path::Push, &refs(&bad)).is_err());
    let unknown = json!({"Learn": [0, 1]});
    let unknown_entries = offer_entries(&config, &unknown);
    let mut unknown_frame = base();
    unknown_frame.digest = f.digest.clone();
    assert!(check(&unknown_frame, data::Path::Push, &refs(&unknown_entries)).is_err());
    assert!(!entries.is_empty());
}
