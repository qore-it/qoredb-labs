//! One logical request/response; the bank still pays two dependent local reads.
use super::*;

const CHALLENGE: &[u8] = include_bytes!("../../../../docs/research/resident-contact-protocol.md");

#[derive(Clone, Copy)]
struct Question<'a> {
    domain: StoreId,
    window: usize,
    loc: &'a Locator,
    id: u64,
}

#[derive(Debug, PartialEq)]
enum Evidence<'a> {
    AbsentInWindow,
    Found {
        position: u64,
        status: Verdict,
        body: &'a [u8],
    },
}

struct Probe<'a> {
    source: &'a File,
    reads: std::cell::RefCell<Vec<(u64, usize)>>,
}

impl Source for Probe<'_> {
    fn load(&self, bytes: &mut [u8], offset: u64) -> std::io::Result<()> {
        self.reads.borrow_mut().push((offset, bytes.len()));
        self.source.read_exact_at(bytes, offset)
    }
}

fn at_bank(source: &impl Source, q: Question<'_>) -> Option<Vec<u8>> {
    let mut reply = vec![0; PAGE];
    source.load(&mut reply, q.loc.offset).ok()?;
    let page = directory(&reply, &q.loc.stamp, q.domain, q.window)?;
    if let Some(entry) = page.requests.iter().find(|e| e.0 == q.id) {
        reply.extend(fetch(source, q.loc, entry)?);
    }
    Some(reply)
}

// Only a locator from trusted admission can select this window. No result
// flag, verdict, address, or claimed position supplied by the bank is used.
fn check<'a>(q: Question<'_>, response: &'a [u8]) -> Option<Evidence<'a>> {
    let raw = response.get(..PAGE)?;
    let page = directory(raw, &q.loc.stamp, q.domain, q.window)?;
    let body = &response[PAGE..];
    let Some((slot, e)) = page.requests.iter().enumerate().find(|(_, e)| e.0 == q.id) else {
        return body.is_empty().then_some(Evidence::AbsentInWindow);
    };
    if e.2 != body.len() || sha256_hex(body) != e.3 {
        return None;
    }
    let input: Input = serde_json::from_slice(body).ok()?;
    if input.id != q.id {
        return None;
    }
    Some(Evidence::Found {
        position: page.parent.slot + 1 + slot as u64,
        status: e.4,
        body,
    })
}

#[test]
fn no_directory_means_no_evidence() {
    let loc = Locator {
        stamp: String::new(),
        offset: 0,
    };
    let q = Question {
        domain: StoreId([1; 16]),
        window: 0,
        loc: &loc,
        id: 1,
    };
    assert!(check(q, &[]).is_none());
    assert!(at_bank(&tempfile::tempfile().unwrap(), q).is_none());
}

#[test]
#[ignore = "retained D071 adaptive archives only"]
fn answer_verified_id_probes_without_a_second_caller_round() {
    let root = std::env::var_os("QOREDB_MOUNT_SOURCE").expect("provide retained D071 directory");
    let root = Path::new(&root);
    let (_, raw) = pinned(&root.join("report.json"), REPORT, 4 << 20);
    let report: native::Report = serde_json::from_slice(&raw).unwrap();
    let domain = StoreId(report.domain);
    let (mut hits, mut misses, mut refusals) = (0, 0, 0);
    let (mut peak, mut max_span, mut total) = (0, 0, 0);
    let mut reads = 0;
    for shape in native::SHAPES {
        for member in [0, 1] {
            let a = admit(root, &report, shape, member);
            for (window, loc) in a.index.iter().enumerate() {
                let expected = &a.expected[window * WIDTH..(window + 1) * WIDTH];
                let mut span = PAGE;
                for (i, e) in expected.iter().enumerate() {
                    let q = Question {
                        domain,
                        window,
                        loc,
                        id: e.id,
                    };
                    let probe = Probe {
                        source: &a.file,
                        reads: Default::default(),
                    };
                    let reply = at_bank(&probe, q).unwrap();
                    let observed = probe.reads.into_inner();
                    assert_eq!(
                        observed,
                        [
                            (loc.offset, PAGE),
                            (loc.offset + span as u64, e.bytes.len())
                        ]
                    );
                    reads += observed.len();
                    let receipt = check(q, &reply).unwrap();
                    assert_eq!(
                        receipt,
                        Evidence::Found {
                            position: (window * WIDTH + i + 1) as u64,
                            status: e.outcome,
                            body: &e.bytes
                        }
                    );
                    assert_eq!(reply.len(), PAGE + e.bytes.len());
                    hits += 1;
                    span += e.bytes.len();
                    peak = peak.max(reply.len());
                    total += reply.len();

                    let mut wrong = domain;
                    wrong.0[0] ^= 1;
                    let mut damaged = reply.clone();
                    damaged[PAGE - 1] ^= 1;
                    let mut other_input = reply[..PAGE].to_vec();
                    other_input.extend(&expected[(i + 1) % WIDTH].bytes);
                    for suspect in [
                        check(q, &reply[..PAGE]),
                        check(q, &reply[..reply.len() - 1]),
                        check(q, &damaged),
                        check(q, &other_input),
                        check(Question { domain: wrong, ..q }, &reply),
                        check(
                            Question {
                                window: (window + 1) % WINDOWS,
                                ..q
                            },
                            &reply,
                        ),
                    ] {
                        assert!(suspect.is_none());
                        refusals += 1;
                    }
                }
                max_span = max_span.max(span);
                // Absent here but present in the next window, including
                // wraparound. A missing window cannot be skipped.
                let elsewhere = (window + 1) % WINDOWS;
                let id = a.expected[elsewhere * WIDTH].id;
                let q = Question {
                    domain,
                    window,
                    loc,
                    id,
                };
                let absent = at_bank(&a.file, q).unwrap();
                assert_eq!(check(q, &absent), Some(Evidence::AbsentInWindow));
                assert_eq!(absent.len(), PAGE);
                let other = Question {
                    domain,
                    window: elsewhere,
                    loc: &a.index[elsewhere],
                    id,
                };
                assert!(matches!(
                    check(other, &at_bank(&a.file, other).unwrap()),
                    Some(Evidence::Found { .. })
                ));
                let incomplete: Vec<_> = a
                    .index
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != elsewhere)
                    .map(|(_, slot)| (&a.file, slot))
                    .collect();
                assert!(mount(domain, &incomplete).is_none());
                misses += 1;
            }
        }
    }
    assert_eq!((hits, misses, refusals), (96, 12, 576));
    assert_eq!((peak, max_span), (6_525, 22_950));
    println!(
        "\nQOREDB_RESIDENT_CONTACT {}",
        json!({
            "protocol_sha256":sha256_hex(CHALLENGE),"source_sha256":REPORT,
            "hits":hits,"window_only_misses":misses,"negative_checks":refusals,
            "largest_reply_bytes":peak,"hit_reply_bytes":total,"largest_contiguous_bytes":max_span,
            "logical_rounds_per_hit":1,"local_reads_per_hit":reads/hits,"hardware_timing":false,
            "synthetic":true,"qualification_evidence":false,"promotion":false,"deployment_authorized":false
        })
    );
}
