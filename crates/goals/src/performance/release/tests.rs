//! Deterministic offline replay tests over synthetic saved reports.

mod fixture;
mod tamper;
mod valid;

pub(crate) fn bundle_fixture(sha: &str) -> (Vec<u8>, std::collections::BTreeMap<String, Vec<u8>>) {
    let mut f = fixture::steady();
    let mut report = f.report();
    report.candidate.binary.sha256 = sha.into();
    for scenario in &mut report.scenarios {
        for pair in &mut scenario.pairs {
            let row = &mut pair.candidate;
            row.binary.sha256 = sha.into();
            let rel = row
                .report_path
                .strip_prefix(&format!("{}/", f.root))
                .unwrap();
            let file = f.files.get_mut(rel).unwrap();
            let mut bench: crate::bench_server::report::Report =
                serde_json::from_slice(file).unwrap();
            bench.binary.sha256 = sha.into();
            *file = crate::bench_server::report::encoded(&bench).unwrap();
            row.report_sha256 = qoredb_goals::canonical::sha256_hex(file);
            row.report_bytes = file.len() as u64;
        }
    }
    (fixture::Fixture::encoded(&report), f.files)
}
