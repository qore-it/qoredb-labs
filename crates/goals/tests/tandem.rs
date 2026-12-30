//! One membership copy must serve both retry names and old replay handles.
#[path = "tandem/bound.rs"]
mod bound;
#[path = "tandem/finite.rs"]
mod finite;
#[path = "tandem/hints.rs"]
mod hints;
#[path = "folio_pilot/logs.rs"]
mod logs;
#[path = "page_colours/bound.rs"]
mod single;

use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/tandem-protocol.md");
const INLAY: &[u8] = include_bytes!("../../../docs/research/inlay-protocol.md");

#[test]
fn dual_access_after_repartition() {
    let logs = bound::Factorials::new();
    let rows = [2, 10].map(|pb| logs.report(pb));
    println!(
        "\nQOREDB_TANDEM {}",
        json!({"schema":"qoredb-goals/tandem/v1",
        "protocol_sha256":sha256_hex(PLAN),"inlay_protocol_sha256":sha256_hex(INLAY),
        "hardware_timing":false,"synthetic":true,"promotion":false,
        "qualification_evidence":false,"deployment_authorized":false,
        "one_page_controls":logs.controls(),"finite":finite::verify(),"hints":hints::verify(),"rows":rows})
    );
}
