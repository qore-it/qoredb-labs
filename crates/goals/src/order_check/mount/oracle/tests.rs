use super::*;
use serde_json::json;

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 15) as usize] as char);
    }
    out
}

fn twice(value: u8) -> u8 {
    (value << 1) ^ if value & 0x80 == 0 { 0 } else { 0x1d }
}

type Input<'a> = (&'a [u8], &'a str, &'a [(u8, i64)]);

fn record(base_id: u64, tip_slot: u64, tip_digest: [u8; 32], inputs: &[Input<'_>]) -> Vec<u8> {
    assert_eq!(inputs.len(), 8);
    let mut body = Vec::new();
    let mut requests = Vec::new();
    let mut keys: Vec<(u8, i64, usize, usize)> = Vec::new();
    for (input, &(bytes, verdict, writes)) in inputs.iter().enumerate() {
        let start = body.len();
        requests.push(json!([
            base_id + input as u64,
            start,
            bytes.len(),
            hex(&digest(bytes)),
            verdict
        ]));
        body.extend_from_slice(bytes);
        if verdict == "Committed" {
            for (ordinal, &(key, time)) in writes.iter().enumerate() {
                keys.push((key, time, input, ordinal));
            }
        }
    }
    keys.sort_unstable();
    let keys: Vec<Value> = keys
        .into_iter()
        .map(|(key, time, input, ordinal)| json!([key, time, input, ordinal]))
        .collect();
    let padded = body.len().next_multiple_of(PAGE);
    body.resize(padded, 0);
    let directory = json!({
        "schema":"quorum/indexed/v1",
        "config":{"domain":vec![1;16],"generation":1,"design":"Complete","placement":[10,20,30]},
        "term":2,
        "parent":{"slot":tip_slot.saturating_sub(8),"digest":hex(&[0u8;32]),"policy":0},
        "tip":{"slot":tip_slot,"digest":hex(&tip_digest),"policy":0},
        "previous":null,
        "proof":null,
        "body_bytes":padded,
        "body_sha256":hex(&digest(&body)),
        "requests":requests,
        "keys":keys
    });
    let raw = serde_json::to_vec(&directory).unwrap();
    assert!(raw.len() <= PAGE - 4);
    let mut out = Vec::new();
    out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
    out.extend_from_slice(&raw);
    out.resize(PAGE, 0);
    out.extend_from_slice(&body);
    out
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let taken: [u8; N] = self.bytes[self.at..self.at + N].try_into().unwrap();
        self.at += N;
        taken
    }

    fn u8(&mut self) -> u8 {
        self.take::<1>()[0]
    }

    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.take())
    }

    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take())
    }

    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.take())
    }
}

fn check_root(
    out: &Expected,
    domain: [u8; 16],
    epoch: u64,
    k: usize,
    file: &[u8],
    tip_digest: [u8; 32],
    tip_slot: u64,
) -> usize {
    assert_eq!(out.root.len(), PAGE);
    let mut cursor = Cursor {
        bytes: &out.root,
        at: 0,
    };
    assert_eq!(cursor.take::<8>(), *b"QDBMNT01");
    assert_eq!(cursor.u64(), epoch);
    assert_eq!(cursor.take::<16>(), domain);
    assert_eq!(cursor.u64(), 1);
    assert_eq!(cursor.u64(), 2);
    assert_eq!(cursor.u64(), tip_slot);
    assert_eq!(cursor.take::<32>(), tip_digest);
    assert_eq!(cursor.take::<3>(), [10u8, 20, 30]);
    assert_eq!(cursor.u8(), k as u8);
    assert_eq!(cursor.u32() as usize, file.len());
    assert_eq!(cursor.take::<32>(), digest(file));
    for pack in &out.packs {
        assert_eq!(cursor.take::<32>(), digest(pack));
    }
    let page_count = file.len() / PAGE;
    for page in file.as_chunks::<PAGE>().0 {
        assert_eq!(cursor.take::<32>(), digest(page));
    }
    for stripe in 0..page_count.div_ceil(k) {
        let mut transposed = vec![0u8; k * PAGE];
        for lane in 0..k {
            let index = stripe * k + lane;
            if index < page_count {
                let page = &file[index * PAGE..(index + 1) * PAGE];
                for (byte, &value) in page.iter().enumerate() {
                    transposed[byte * k + lane] = value;
                }
            }
        }
        assert_eq!(cursor.take::<32>(), digest(&transposed));
    }
    let rows_start = cursor.at;
    for _ in 0..tip_slot {
        let _id = cursor.u64();
        let _start = cursor.u32();
        let _len = cursor.u16();
        let _stamp = cursor.take::<32>();
        let code = cursor.u8();
        let count = cursor.u8();
        assert!((1..=5).contains(&code));
        if code == 1 {
            assert!(count > 0);
        } else {
            assert_eq!(count, 0);
        }
        for _ in 0..count {
            let _key = cursor.u8();
            let _time = cursor.take::<8>();
        }
    }
    assert!(out.root[cursor.at..].iter().all(|&byte| byte == 0));
    rows_start
}

#[test]
fn root_layout_and_parity_roles_match_every_width() {
    let bytes: Vec<Vec<u8>> = (0..8)
        .map(|i| vec![(i as u8).wrapping_add(1); 1600])
        .collect();
    let writes: &[(u8, i64)] = &[(0, 10)];
    let none: &[(u8, i64)] = &[];
    let inputs = [
        (bytes[0].as_slice(), "Committed", writes),
        (bytes[1].as_slice(), "ReadOnly", none),
        (bytes[2].as_slice(), "ReadOnly", none),
        (bytes[3].as_slice(), "ReadOnly", none),
        (bytes[4].as_slice(), "ReadOnly", none),
        (bytes[5].as_slice(), "ReadOnly", none),
        (bytes[6].as_slice(), "ReadOnly", none),
        (bytes[7].as_slice(), "ReadOnly", none),
    ];
    let tip_digest = [9u8; 32];
    let file = record(100, 8, tip_digest, &inputs);
    let page_count = file.len() / PAGE;
    assert_eq!(page_count, 5);
    for k in 1..=4 {
        let out = build([1u8; 16], k, 7, std::slice::from_ref(&file)).unwrap();
        assert_eq!(out.root.len(), PAGE);
        assert_eq!(out.packs.len(), k + 2);
        if k == 1 {
            assert_eq!(out.packs.len(), 3);
            for pack in &out.packs {
                assert_eq!(pack, &file);
            }
        } else {
            let stripes = page_count.div_ceil(k);
            for pack in &out.packs {
                assert_eq!(pack.len(), stripes * PAGE);
            }
            for stripe in 0..stripes {
                for (lane, pack) in out.packs.iter().take(k).enumerate() {
                    let index = stripe * k + lane;
                    let got = &pack[stripe * PAGE..(stripe + 1) * PAGE];
                    if index < page_count {
                        assert_eq!(got, &file[index * PAGE..(index + 1) * PAGE]);
                    } else {
                        assert!(got.iter().all(|&byte| byte == 0));
                    }
                }
                for byte in 0..PAGE {
                    let mut xor = 0u8;
                    let mut weighted = 0u8;
                    for lane in 0..k {
                        let index = stripe * k + lane;
                        let value = if index < page_count {
                            file[index * PAGE + byte]
                        } else {
                            0
                        };
                        xor ^= value;
                        let mut scaled = value;
                        for _ in 0..lane {
                            scaled = twice(scaled);
                        }
                        weighted ^= scaled;
                    }
                    assert_eq!(out.packs[k][stripe * PAGE + byte], xor);
                    assert_eq!(out.packs[k + 1][stripe * PAGE + byte], weighted);
                }
            }
        }
        let rows_start = check_root(&out, [1u8; 16], 7, k, &file, tip_digest, 8);
        let mut row = Cursor {
            bytes: &out.root,
            at: rows_start,
        };
        assert_eq!(row.u64(), 100);
        assert_eq!(row.u32() as usize, PAGE);
        assert_eq!(row.u16() as usize, 1600);
        assert_eq!(row.take::<32>(), digest(&bytes[0]));
        assert_eq!(row.u8(), 1);
        assert_eq!(row.u8(), 1);
        assert_eq!(row.u8(), 0);
        assert_eq!(row.take::<8>(), 10i64.to_le_bytes());
    }
}

#[test]
fn page_histograms_count_hits_feed_and_retries_with_multiplicity() {
    let bytes: Vec<Vec<u8>> = (0..8)
        .map(|i| vec![(i as u8).wrapping_add(20); 600])
        .collect();
    let two_writes: &[(u8, i64)] = &[(0, 10), (1, 10)];
    let unprobed: &[(u8, i64)] = &[(100, 2)];
    let key63: &[(u8, i64)] = &[(63, 10)];
    let key254: &[(u8, i64)] = &[(254, 10)];
    let none: &[(u8, i64)] = &[];
    let inputs = [
        (bytes[0].as_slice(), "Committed", two_writes),
        (bytes[1].as_slice(), "Committed", unprobed),
        (bytes[2].as_slice(), "Conflict", none),
        (bytes[3].as_slice(), "Committed", key63),
        (bytes[4].as_slice(), "ReadOnly", none),
        (bytes[5].as_slice(), "Exists", none),
        (bytes[6].as_slice(), "Committed", key254),
        (bytes[7].as_slice(), "ReadOnly", none),
    ];
    let file = record(200, 8, [4u8; 32], &inputs);
    let out = build([2u8; 16], 2, 5, std::slice::from_ref(&file)).unwrap();
    let count =
        |pages: &[usize], number: usize| pages.iter().filter(|&&page| page == number).count();
    assert_eq!(out.hit_pages.len(), 50);
    assert_eq!(count(&out.hit_pages, 0), 0);
    assert_eq!(count(&out.hit_pages, 1), 46);
    assert_eq!(count(&out.hit_pages, 2), 4);
    assert_eq!(out.feed_pages.len(), 24);
    assert_eq!(count(&out.feed_pages, 0), 0);
    assert_eq!(count(&out.feed_pages, 1), 22);
    assert_eq!(count(&out.feed_pages, 2), 2);
    assert_eq!(out.retry_pages.len(), 18);
    assert_eq!(count(&out.retry_pages, 0), 0);
    assert_eq!(count(&out.retry_pages, 1), 14);
    assert_eq!(count(&out.retry_pages, 2), 4);
    let page_count = file.len() / PAGE;
    for page in out
        .hit_pages
        .iter()
        .chain(&out.feed_pages)
        .chain(&out.retry_pages)
    {
        assert!(*page >= 1 && *page < page_count);
    }
}
