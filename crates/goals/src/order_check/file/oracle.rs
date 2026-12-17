//! Build the one-copy log from the scalar oracle, not the file's own directory.
use super::*;
use history::waves::expected;
use std::collections::BTreeMap;

pub(in crate::order_check) struct Expected {
    pub records: Vec<Vec<u8>>,
    pub facts: Facts,
    pub useful: u64,
}

fn record(config: &Value, run: &history::Run, previous: Option<String>) -> Result<Vec<u8>> {
    let mut body = vec![];
    let mut requests = vec![];
    let mut keys = vec![];
    for (i, t) in run.inputs.iter().enumerate() {
        let bytes = serde_json::to_vec(t)?;
        let verdict = run.claims[i].1;
        requests.push(json!([
            t["id"],
            body.len(),
            bytes.len(),
            sha256_hex(&bytes),
            verdict
        ]));
        body.extend_from_slice(&bytes);
        if verdict == "Committed" {
            let writes = t["writes"].as_array().ok_or_else(|| bad("not writes"))?;
            for (ordinal, w) in writes.iter().enumerate() {
                keys.push((number(w, "key")?, number(w, "time")?, i, ordinal));
            }
        }
    }
    keys.sort_unstable();
    body.resize(body.len().next_multiple_of(PAGE), 0);
    let page = json!({
        "schema":"quorum/indexed/v1","config":config,"term":2,"parent":run.parent,"tip":run.tip,
        "previous":previous,"proof":previous.as_ref().map(|_|[0,1]),"body_bytes":body.len(),
        "body_sha256":sha256_hex(&body),"requests":requests,"keys":keys
    });
    let raw = serde_json::to_vec(&page)?;
    require(raw.len() <= PAGE - 4, "directory out of bounds")?;
    let mut output = Vec::from((raw.len() as u32).to_le_bytes());
    output.extend_from_slice(&raw);
    output.resize(PAGE, 0);
    output.extend(body);
    Ok(output)
}

pub(in crate::order_check) fn image(domain: [u8; 16], shape: Shape) -> Result<Expected> {
    let h = expected(domain, shape)?;
    let count = if shape == Shape::Abandon { 1 } else { 3 };
    let end = count * 8;
    let cfg = json!({"domain":domain,"generation":1,"design":"Complete","placement":[10,20,30]});
    let mut records = vec![];
    let mut previous = None;
    let mut decisions = vec![];
    let mut transcripts = BTreeMap::new();
    let mut feed_bytes = 0;
    let mut retry_bytes = 0;
    let mut useful = 0;
    for (g, run) in h.runs[..count].iter().enumerate() {
        let encoded = record(&cfg, run, previous.take())?;
        previous = Some(sha256_hex(&encoded[..PAGE]));
        records.push(encoded);
        useful += run.useful;
        for (i, t) in run.inputs.iter().enumerate() {
            let pos = 8 * g + i + 1;
            let n = serde_json::to_vec(t)?.len() as u64;
            transcripts.insert(pos as u64, n);
            retry_bytes += 2 * n;
            if run.claims[i].1 == "Committed" {
                feed_bytes += (end + 1 - pos) as u64 * n;
            }
            decisions.push(&run.plan["outcomes"][i]);
        }
    }
    let mut documents = BTreeMap::new();
    for page in &h.pages[..count] {
        for update in page.as_array().ok_or_else(|| bad("no feed"))? {
            for doc in update["changes"]
                .as_array()
                .ok_or_else(|| bad("no changes"))?
            {
                require(
                    documents.insert(number(doc, "key")?, doc).is_none(),
                    "unexpected update to key",
                )?;
            }
        }
    }
    let mut points = vec![];
    let mut point_hits = 0;
    let mut point_bytes = 0;
    for through in 0..=end as u64 {
        for key in (0..48).chain(128..176).chain([63, 254]) {
            for (select, at) in [
                (json!("Latest"), u64::MAX),
                (json!({"Effective":1}), 1),
                (json!({"Effective":10}), 10),
            ] {
                let mut value = &Value::Null;
                if let Some(doc) = documents.get(&key) {
                    let pos = number(&doc["id"], "transaction")?;
                    if pos <= through && number(doc, "time")? <= at {
                        value = *doc;
                        point_hits += 1;
                        point_bytes += transcripts[&pos];
                    }
                }
                points.push(json!([through, key, select, value]));
            }
        }
    }
    let bytes = records.concat();
    let directory_bytes = (count * PAGE) as u64;
    let facts = Facts {
        file_sha256: sha256_hex(&bytes),
        bytes: bytes.len() as u64,
        directory_bytes,
        verified_body_bytes: bytes.len() as u64 - directory_bytes,
        cuts: h.cuts[..=end].to_vec(),
        feed_bytes,
        point_sha256: sha256_hex(&serde_json::to_vec(&points)?),
        point_hits,
        point_queries: points.len() as u64,
        point_bytes,
        retry_sha256: sha256_hex(&serde_json::to_vec(&decisions)?),
        retry_bytes,
        changed_refusals: end as u64,
    };
    Ok(Expected {
        records,
        facts,
        useful,
    })
}
