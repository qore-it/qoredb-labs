use super::*;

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

fn header_bytes(member: u8, domain: [u8; 16], f: &data::Frame) -> Vec<u8> {
    let mut h = vec![0u8; 64];
    h[0..4].copy_from_slice(b"QD67");
    h[4] = if member == 0 { 6 } else { 5 };
    h[5] = member;
    h[6] = 1;
    h[8..24].copy_from_slice(&domain);
    h[24..32].copy_from_slice(&1u64.to_be_bytes());
    h[32..35].copy_from_slice(&[10, 20, 30]);
    h[40..48].copy_from_slice(&2u64.to_be_bytes());
    h[48..56].copy_from_slice(&f.session.to_be_bytes());
    h[56..64].copy_from_slice(&f.sequence.to_be_bytes());
    h
}

fn raw_body(call: &Value) -> Vec<u8> {
    let items = call["Slices"].as_array().unwrap();
    let head = serde_json::to_vec(&serde_json::to_value(&items[0]).unwrap()).unwrap();
    let lengths: [u16; WIDTH] = serde_json::from_value(items[1]["lengths"].clone()).unwrap();
    let stamp = items[1]["stamp"].as_str().unwrap();
    let data = items[1]["data"].as_str().unwrap();
    let mut body = Vec::new();
    body.extend_from_slice(b"Q73S");
    body.extend_from_slice(&(head.len() as u16).to_be_bytes());
    body.extend_from_slice(&head);
    for len in lengths {
        body.extend_from_slice(&len.to_be_bytes());
    }
    body.extend_from_slice(stamp.as_bytes());
    body.extend_from_slice(data.as_bytes());
    body
}

fn slices_call(domain: [u8; 16]) -> Value {
    let inputs: Vec<Value> = (0..WIDTH)
        .map(|i| {
            json!({
                "actor": 0,
                "base": {"branch": 0, "cut": {"commitment": "c".repeat(64), "domain": domain,
                    "epoch": 1, "group": 0, "through": 0}, "policy": 0},
                "id": 100 + i as u64,
                "reads": [],
                "spans": [],
                "unique": [],
                "writes": [{"key": 1, "time": 7, "edit": {"Put": "quote:\" slash:\\ newline:\n é"}}]
            })
        })
        .collect();
    let canonical: Vec<String> = inputs
        .iter()
        .map(|input| serde_json::to_string(input).unwrap())
        .collect();
    let data = canonical.concat();
    let lengths: Vec<u16> = canonical
        .iter()
        .map(|slice| u16::try_from(slice.len()).unwrap())
        .collect();
    let padded = data.len().div_ceil(PAGE) * PAGE;
    let mut bytes = data.as_bytes().to_vec();
    bytes.resize(padded, 0);
    let stamp = sha256_hex(&bytes);
    let head = json!({"slot": 4, "digest": sha256_hex(b"compact-head"), "policy": 0});
    json!({"Slices": [head, {"lengths": lengths, "stamp": stamp, "data": data}]})
}

fn frame_for(domain: [u8; 16], call: &Value) -> data::Frame {
    let body = raw_body(call);
    let digest = sha256_hex(&body);
    let mut raw = [0u8; 32];
    for (i, pair) in digest.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        raw[i] = u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap();
    }
    let mut f = base();
    f.body_bytes = body.len() as u64;
    f.body_sha256 = Some(digest);
    f.copied = 6;
    f.requested = 0;
    let mut transcript = Vec::new();
    for member in 0u8..3 {
        transcript.extend(header_bytes(member, domain, &f));
        transcript.extend((body.len() as u64).to_be_bytes());
        transcript.extend(raw);
    }
    f.digest = sha256_hex(&transcript);
    f
}

fn entries_for(domain: [u8; 16], call: &Value) -> Vec<order::Exchange> {
    let config = cfg(domain);
    (0u8..3)
        .map(|member| {
            let response = (member < 2).then(|| "{}".to_string());
            exchange(request(&config, member, call), response)
        })
        .collect()
}

fn ref_entries(entries: &[order::Exchange]) -> Vec<&order::Exchange> {
    entries.iter().collect()
}

#[test]
fn compact_slices_pass_push_with_escapes_and_any_permutation() {
    let domain = [8u8; 16];
    let call = slices_call(domain);
    let f = frame_for(domain, &call);
    let entries = entries_for(domain, &call);
    for order in [[0usize, 1, 2], [2, 0, 1], [1, 2, 0]] {
        let ordered: Vec<&order::Exchange> = order.iter().map(|&i| &entries[i]).collect();
        super::super::check(&f, data::Path::Push, &ordered).unwrap();
    }
    for path in [
        data::Path::FetchEarly,
        data::Path::FetchLate,
        data::Path::Resident,
    ] {
        assert!(super::super::check(&f, path, &ref_entries(&entries)).is_err());
    }
}

#[test]
fn adverse_compact_slices_frames_and_bindings_are_rejected() {
    let domain = [9u8; 16];
    let call = slices_call(domain);
    let f = frame_for(domain, &call);
    let entries = entries_for(domain, &call);
    let refs = ref_entries(&entries);
    super::super::check(&f, data::Path::Push, &refs).unwrap();
    let mut bad = copy_frame(&f);
    bad.session = 0;
    assert!(super::super::check(&bad, data::Path::Push, &refs).is_err());
    bad = copy_frame(&f);
    bad.sequence = 0;
    assert!(super::super::check(&bad, data::Path::Push, &refs).is_err());
    bad = copy_frame(&f);
    bad.retired = 6;
    assert!(super::super::check(&bad, data::Path::Push, &refs).is_err());
    bad = copy_frame(&f);
    bad.copied = 7;
    assert!(super::super::check(&bad, data::Path::Push, &refs).is_err());
    bad = copy_frame(&f);
    bad.requested = 2;
    assert!(super::super::check(&bad, data::Path::Push, &refs).is_err());
    bad = copy_frame(&f);
    bad.body_bytes += 1;
    assert!(super::super::check(&bad, data::Path::Push, &refs).is_err());
    bad = copy_frame(&f);
    bad.body_sha256 = None;
    assert!(super::super::check(&bad, data::Path::Push, &refs).is_err());
    bad = copy_frame(&f);
    bad.digest.push('0');
    assert!(super::super::check(&bad, data::Path::Push, &refs).is_err());
    bad = copy_frame(&f);
    bad.session += 1;
    assert!(super::super::check(&bad, data::Path::Push, &refs).is_err());
    bad = copy_frame(&f);
    bad.sequence += 1;
    assert!(super::super::check(&bad, data::Path::Push, &refs).is_err());
    let mut lost: Vec<order::Exchange> = entries
        .iter()
        .map(|e| exchange(e.request.clone(), e.response.clone()))
        .collect();
    lost[2].response = Some("{}".into());
    assert!(super::super::check(&f, data::Path::Push, &ref_entries(&lost)).is_err());
    lost = entries
        .iter()
        .map(|e| exchange(e.request.clone(), e.response.clone()))
        .collect();
    lost[0].response = None;
    assert!(super::super::check(&f, data::Path::Push, &ref_entries(&lost)).is_err());
}

#[test]
fn changed_slices_format_is_rejected_even_with_matching_frame_evidence() {
    let domain = [10u8; 16];
    let call = slices_call(domain);
    let valid_frame = frame_for(domain, &call);
    let cases: [fn(&mut Value); 10] = [
        |v| v["Slices"][0]["extra"] = json!(1),
        |v| v["Slices"][0]["slot"] = json!("4"),
        |v| v["Slices"][1]["lengths"][0] = json!(0),
        |v| v["Slices"][1]["lengths"][1] = json!(65_536),
        |v| v["Slices"][1]["lengths"][0] = json!(1),
        |v| v["Slices"][1]["stamp"] = json!("0".repeat(64)),
        |v| v["Slices"][1]["stamp"] = json!("G".repeat(64)),
        |v| v["Slices"][1]["data"] = json!("{}"),
        |v| v["Slices"][1]["extra"] = json!(1),
        |v| v["Slices"][1]["lengths"] = json!([]),
    ];
    for edit in cases {
        let mut changed = call.clone();
        edit(&mut changed);
        let entries = entries_for(domain, &changed);
        assert!(
            super::super::check(&valid_frame, data::Path::Push, &ref_entries(&entries)).is_err()
        );
    }
    // A noncanonical slice spelling with a matching frame digest must fail.
    let mut changed = call.clone();
    let items = changed["Slices"].as_array_mut().unwrap();
    let data = items[1]["data"].as_str().unwrap().to_string();
    let lengths: Vec<u16> = serde_json::from_value(items[1]["lengths"].clone()).unwrap();
    let first = usize::from(lengths[0]);
    let first_slice = &data[..first];
    let replacement = format!(" {first_slice}{}", &data[first..]);
    let mut lengths_new = lengths.clone();
    lengths_new[0] = u16::try_from(first + 1).unwrap();
    let mut bytes = replacement.as_bytes().to_vec();
    let padded = bytes.len().div_ceil(PAGE) * PAGE;
    bytes.resize(padded, 0);
    items[1]["data"] = json!(replacement);
    items[1]["lengths"] = json!(lengths_new);
    items[1]["stamp"] = json!(sha256_hex(&bytes));
    let entries = entries_for(domain, &changed);
    let f = frame_for(domain, &changed);
    assert!(super::super::check(&f, data::Path::Push, &ref_entries(&entries)).is_err());
    // Missing data fields and wrong call shape are rejected.
    let mut wrong = call.clone();
    wrong["Slices"] = json!([]);
    let entries = entries_for(domain, &wrong);
    assert!(super::super::check(&valid_frame, data::Path::Push, &ref_entries(&entries)).is_err());
}
