//! Command help. Kept out of `main.rs` so dispatch stays small.

pub(crate) const USAGE: &str = "\
qoredb-goals — evidence-gated optimisation rounds

Usage:
  qoredb-goals assess  --evidence FILE [--json]
  qoredb-goals assess  --screen FILE [--json]
  qoredb-goals verify-intervals --inventory FILE --inventory-sha256 PIN --trace FILE --trace-sha256 PIN [--json]
  qoredb-goals record-rehearsal --evidence-dir DIR --archive DIR [--json]
  qoredb-goals record-design --decision FILE --plan FILE --evidence FILE --archive DIR [--json]
  qoredb-goals project-status --labs LABS_DIR --production PRODUCTION_DIR [--json]
  qoredb-goals register-source --repo LABS_DIR --registry DIR --name ID --revision JJ_COMMIT_ID --head PIN_OR_empty [--json]
  qoredb-goals verify-source --repo LABS_DIR --registry DIR --sha256 SOURCE_PIN [--json]
  qoredb-goals release-registry --registry DIR [--history PRODUCTION_DIR] [--since SOURCE_PIN] [--since-event EVENT_PIN] [--json]
  qoredb-goals record-release --registry DIR --history PRODUCTION_DIR --head PIN_OR_empty --event FILE --sha256 EVENT_FILE_PIN --evidence FILE [--json]
  qoredb-goals release-plan [--plan FILE] [--json]
  qoredb-goals stage-release --registry DIR --source-sha256 SOURCE_PIN --bin FILE --revision JJ_COMMIT_ID --store REPORT --performance DIR --out FRESH_DIR [--plan FILE] [--json]
  qoredb-goals verify-release --bundle DIR --sha256 MANIFEST_SHA256 [--registry DIR --bin FILE] [--drill DIR [--evidence DIR --evidence-sha256 PIN]] [--json]
  qoredb-goals designs --archive DIR [--task ID] [--failure-family ID] [--json]
  qoredb-goals synthesize --target FILE --channels FILE [--json]
  qoredb-goals release-space --plan FILE [--json]
  qoredb-goals envelope --plan FILE [--json]
  qoredb-goals repair-space --plan FILE [--json]
  qoredb-goals read-space --plan FILE [--json]
  qoredb-goals prefix-space --plan FILE [--json]
  qoredb-goals gate-space --plan FILE [--json]
  qoredb-goals splice-space --plan FILE [--json]
  qoredb-goals field-space --plan FILE [--json]
  qoredb-goals edge-space --plan FILE [--json]
  qoredb-goals select-space --plan FILE [--json]
  qoredb-goals weave-space --plan FILE [--json]
  qoredb-goals frontier-space --plan FILE [--out FRESH_JSONL] [--json]
  qoredb-goals research-intake --sources FILE [--archive DIR] [--json]
  qoredb-goals price-inputs --file DIR --file-sha256 PIN --file-bin FILE --wave DIR --wave-bin FILE --out FRESH_INPUTS [--json]
  qoredb-goals finite-prices --plan FILE --inputs FILE [--out FRESH_REPORT] [--json]
  qoredb-goals verify-prices --plan FILE --inputs FILE --report FILE --sha256 PIN [--file DIR --file-bin FILE --wave DIR --wave-bin FILE] [--json]
  qoredb-goals upstream-study --plan FILE --prices FILE [--out FRESH_REPORT] [--json]
  qoredb-goals verify-upstream --plan FILE --prices FILE --report FILE --sha256 PIN [--json]
  qoredb-goals converge --plan FILE --sources FILE [--archive DIR] [--out FRESH_REPORT] [--json]
  qoredb-goals explain-convergence --plan FILE --sources FILE [--archive DIR] --candidate ID --scenario ID [--json]
  qoredb-goals verify-convergence --plan FILE --sources FILE [--archive DIR] --report FILE --sha256 PIN [--json]
  qoredb-goals trial-convergence --plan FILE --sources FILE [--archive DIR] --report FILE --sha256 PIN --bin REFERENCE --bin-sha256 PIN --work FRESH_DIR [--json]
  qoredb-goals verify-convergence-trial --plan FILE --sources FILE [--archive DIR] --report FILE --sha256 PIN --bin REFERENCE --bin-sha256 PIN --work DIR --trial-sha256 PIN --scratch FRESH_DIR [--json]
  qoredb-goals check-store --bin FILE --work FRESH_DIR [--plan FILE] [--against REPORT] [--history DIR] [--json]
  qoredb-goals bench-server --bin FILE --work FRESH_DIR [--clients N] [--operations N] [--payload-bytes N] [--group-size N] [--against REPORT] [--json]
  qoredb-goals check-performance --control FILE --bin FILE --work FRESH_DIR [--plan FILE] [--json]
  qoredb-goals verify-order --bin QOREDB_REFERENCE --work ORDER_DIR --sha256 REPORT_SHA256 [--json]
  qoredb-goals verify-vote --bin QOREDB_REFERENCE --work VOTE_DIR --sha256 REPORT_SHA256 [--json]
  qoredb-goals verify-incremental --bin QOREDB_REFERENCE --work INCREMENTAL_DIR --sha256 REPORT_SHA256 [--json]
  qoredb-goals verify-cut --bin QOREDB_REFERENCE --work CUT_DIR --sha256 REPORT_SHA256 [--json]
  qoredb-goals verify-wave --bin QOREDB_REFERENCE --work WAVE_DIR --sha256 REPORT_SHA256 [--json]
  qoredb-goals dispatch-space --plan FILE --prices FILE --upstream FILE [--out FRESH_REPORT] [--json]
  qoredb-goals owner-space --plan FILE --prices FILE --upstream FILE [--out FRESH_REPORT] [--json]
  qoredb-goals delivery-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT [--out FRESH_REPORT] [--json]
  qoredb-goals online-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT [--out FRESH_REPORT] [--json]
  qoredb-goals layout-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT [--out FRESH_REPORT] [--json]
  qoredb-goals lifecycle-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT [--out FRESH_REPORT] [--json]
  qoredb-goals native-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 [--out FRESH_REPORT] [--json]
  qoredb-goals tournament --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --native D071_RECEIPT --causal D072_RECEIPT --address D073_V3 [--out FRESH_REPORT] [--json]
  qoredb-goals verify-tournament --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --native D071_RECEIPT --causal D072_RECEIPT --address D073_V3 --report FILE --sha256 REPORT_SHA256 [--json]
  qoredb-goals address-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --native D071_RECEIPT --causal D072_RECEIPT [--out FRESH_REPORT] [--json]
  qoredb-goals verify-address --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --native D071_RECEIPT --causal D072_RECEIPT --bin QOREDB_REFERENCE --work ADDRESS_DIR --sha256 REPORT_SHA256 --inventory-sha256 INVENTORY_SHA256 [--stores PHYSICAL_DIR] [--out FRESH_REPORT] [--json]
  qoredb-goals causal-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --native D071_RECEIPT [--out FRESH_REPORT] [--json]
  qoredb-goals verify-causal --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --native D071_RECEIPT --bin QOREDB_REFERENCE --work CAUSAL_DIR --sha256 REPORT_SHA256 [--stores PHYSICAL_DIR] [--out FRESH_REPORT] [--json]
  qoredb-goals verify-native --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --source D070_DIR --bin QOREDB_REFERENCE --work NATIVE_DIR --sha256 REPORT_SHA256 [--out FRESH_REPORT] [--json]
  qoredb-goals verify-lifecycle --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --bin QOREDB_REFERENCE --work LIFECYCLE_DIR --sha256 REPORT_SHA256 [--stores PHYSICAL_DIR] [--out FRESH_REPORT] [--json]
  qoredb-goals verify-layout --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --bin QOREDB_REFERENCE --work LAYOUT_DIR --sha256 REPORT_SHA256 [--out FRESH_REPORT] [--json]
  qoredb-goals verify-online --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --bin QOREDB_REFERENCE --work ONLINE_DIR --sha256 REPORT_SHA256 [--out FRESH_REPORT] [--json]
  qoredb-goals verify-delivery --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --bin QOREDB_REFERENCE --work DELIVERY_DIR --sha256 REPORT_SHA256 [--out FRESH_REPORT] [--json]
  qoredb-goals verify-owner --plan FILE --prices FILE --upstream FILE --bin QOREDB_REFERENCE --work OWNER_DIR --sha256 REPORT_SHA256 --dispatch DISPATCH_DIR --dispatch-bin DISPATCH_REFERENCE --dispatch-sha256 DISPATCH_SHA256 [--out FRESH_REPORT] [--json]
  qoredb-goals verify-dispatch --plan FILE --prices FILE --upstream FILE --bin QOREDB_REFERENCE --work DISPATCH_DIR --sha256 REPORT_SHA256 [--out FRESH_REPORT] [--json]
  qoredb-goals verify-file --bin QOREDB_REFERENCE --work FILE_DIR --sha256 REPORT_SHA256 --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals verify-mount --bin MOUNT_REFERENCE --work MOUNT_DIR --sha256 REPORT_SHA256 --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals verify-value --bin VALUE_REFERENCE --work VALUE_DIR --sha256 REPORT_SHA256 --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals verify-sector --bin SECTOR_REFERENCE --work SECTOR_DIR --sha256 REPORT_SHA256 --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals verify-routes --bin ROUTE_REFERENCE --work ROUTE_DIR --sha256 REPORT_SHA256 --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals verify-directory --bin DIRECTORY_REFERENCE --work DIRECTORY_DIR --sha256 REPORT_SHA256 --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals verify-columns --bin COLUMN_REFERENCE --work COLUMN_DIR --sha256 REPORT_SHA256 --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals verify-fence --bin FENCE_REFERENCE --work FENCE_DIR --sha256 REPORT_SHA256 --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals verify-custody --bin CUSTODY_REFERENCE --work CUSTODY_DIR --sha256 REPORT_SHA256 --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals verify-overlap --bin OVERLAP_REFERENCE --work OVERLAP_DIR --sha256 REPORT_SHA256 --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals verify-pair --bin PAIR_REFERENCE --work PAIR_DIR --sha256 REPORT_SHA256 --overlap OVERLAP_DIR --overlap-bin OVERLAP_REFERENCE --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals verify-retire --bin RETIRE_REFERENCE --work RETIRE_DIR --sha256 REPORT_SHA256 --pair PAIR_DIR --pair-bin PAIR_REFERENCE --overlap OVERLAP_DIR --overlap-bin OVERLAP_REFERENCE --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals verify-admit --bin ADMIT_REFERENCE --work ADMIT_DIR --sha256 REPORT_SHA256 --retire RETIRE_DIR --retire-bin RETIRE_REFERENCE --pair PAIR_DIR --pair-bin PAIR_REFERENCE --overlap OVERLAP_DIR --overlap-bin OVERLAP_REFERENCE --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals verify-readback --bin READBACK_REFERENCE --work READBACK_DIR --sha256 REPORT_SHA256 --admit ADMIT_DIR --admit-bin ADMIT_REFERENCE --retire RETIRE_DIR --retire-bin RETIRE_REFERENCE --pair PAIR_DIR --pair-bin PAIR_REFERENCE --overlap OVERLAP_DIR --overlap-bin OVERLAP_REFERENCE --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
  qoredb-goals bench-maintenance --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--maintenance-rows N] [--maintenance-ms N] [--json]
  qoredb-goals bench-backfill --bin FILE --bin-sha256 PIN --work FRESH_DIR --rate 600|1200 [--seconds N] [--order forward|reverse] [--json]
  qoredb-goals verify-backfill --work DIR --sha256 REPORT_PIN [--json]
  qoredb-goals bench-handoff --bin FILE --bin-sha256 PIN --test-server FILE --server-sha256 PIN --work FRESH_DIR --pattern wave|pairs [--seconds 4|32] [--order forward|reverse] [--json]
  qoredb-goals verify-handoff --work DIR --sha256 REPORT_PIN [--json]
  qoredb-goals verify-handoff-cost --report FILE --sha256 REPORT_PIN [--json]
  qoredb-goals verify-handoff-reuse --report FILE --sha256 REPORT_PIN [--json]
  qoredb-goals bench-partition --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--hot-rows N] [--partition-ms N] [--repetitions N] [--tier-work FRESH_DIR [--tier-ms N]] [--json]
  qoredb-goals bench-frames --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--repetitions N] [--tier-work FRESH_DIR] [--json]
  qoredb-goals bench-cache --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--tier-cache-bytes N] [--repetitions N] [--tier-work FRESH_DIR] [--json]
  qoredb-goals bench-repair --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--ranges N] [--mirror-ms N] [--repetitions N] [--tier-work FRESH_DIR] [--json]
  qoredb-goals bench-pool --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--ranges N] [--tier-work FRESH_DIR] [--json]
  qoredb-goals bench-layout --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--ranges N] [--tier-work FRESH_DIR] [--json]
  qoredb-goals bench-code --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--ranges N] [--tier-work FRESH_DIR] [--json]
  qoredb-goals bench-pack --bin FILE --work FRESH_DIR [--shape revisions|churn|shift|template|printable] [--keys N] [--operations N] [--payload-bytes N] [--partition-rows N] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--json]
  qoredb-goals bench-demand --bin FILE --work FRESH_DIR [--trace FILE | --profile middle|skew|alternate|drift|uniform|blind|weak-first|churn --rounds N --payload-bytes N] [--order forward|reverse] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--json]
  qoredb-goals bench-proof --bin FILE --work FRESH_DIR [--trace FILE | --profile middle|skew|alternate|drift|uniform|blind|weak-first|churn --rounds N --payload-bytes N] [--sweeps N] [--order forward|reverse] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--json]
  qoredb-goals bench-placement --bin FILE --work FRESH_DIR [--sizes FILE | --profile churn|periodic|alternating|burst|ramp|revisions --rounds N --payload-bytes N --small-bytes N] [--seed-package DIR] [--order forward|reverse] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--json]
  qoredb-goals bench-window --bin FILE --work FRESH_DIR [--backlog N] [--protection-ms N] [--sizes FILE | --profile churn|periodic|alternating|burst|ramp|revisions --rounds N --payload-bytes N --small-bytes N] [--seed-package DIR] [--order forward|reverse] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--json]
  qoredb-goals bench-scrub --bin FILE --work FRESH_DIR [--policy balanced|online|window] [--scrub-ms N] [--failure-at-s N] [--return-after-s N] [--checked-ranges N] [--backlog N] [--protection-ms N] [--sizes FILE | --profile NAME --rounds N --payload-bytes N --small-bytes N] [--seed-package DIR] [--order forward|reverse] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--json]
  qoredb-goals bench-extent --bin FILE --work FRESH_DIR [--extent-ranges N] [--batch N] [--lanes N] [--policy balanced|online|window] [--scrub-ms N] [--backlog N] [--protection-ms N] [--sizes FILE | --profile NAME --rounds N --payload-bytes N --small-bytes N] [--seed-package DIR] [--order forward|reverse] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--damage-repair whole|reflink] [--json]
  qoredb-goals bench-domains --bin QOREDB_DOMAINS --trial EXTENT_DIR --work FRESH_DIR [--tier-input OBJECTS] [--order forward|reverse] [--json]
  qoredb-goals verify-domains --bin QOREDB_DOMAINS --trial EXTENT_DIR --work DOMAIN_DIR [--tier-input OBJECTS] [--json]
  qoredb-goals bench-renew --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --work FRESH_DIR [--base-bin PRIOR_DOMAINS] [--tier-input OBJECTS] [--json]
  qoredb-goals verify-renew --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --work RENEW_DIR [--base-bin PRIOR_DOMAINS] [--tier-input OBJECTS] [--json]
  qoredb-goals bench-flow --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --renew RENEW_DIR --work FRESH_DIR [--base-bin FILE] [--renew-bin FILE] [--tier-input OBJECTS] [--json]
  qoredb-goals verify-flow --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --renew RENEW_DIR --work FLOW_DIR [--base-bin FILE] [--renew-bin FILE] [--tier-input OBJECTS] [--json]
  qoredb-goals bench-cells --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --renew RENEW_DIR --work FRESH_DIR [--scenario recovery|priority] [--base-bin FILE] [--renew-bin FILE] [--tier-input OBJECTS] [--json]
  qoredb-goals verify-cells --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --renew RENEW_DIR --work CELL_DIR [--scenario recovery|priority] [--base-bin FILE] [--renew-bin FILE] [--tier-input OBJECTS] [--json]
  qoredb-goals bench-containers --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --renew RENEW_DIR --cells CELL_DIR --work FRESH_DIR [--base-bin FILE] [--renew-bin FILE] [--cells-bin FILE] [--tier-input OBJECTS] [--json]
  qoredb-goals verify-containers --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --renew RENEW_DIR --cells CELL_DIR --work PACK_DIR [--base-bin FILE] [--renew-bin FILE] [--cells-bin FILE] [--tier-input OBJECTS] [--json]
  qoredb-goals progress --history DIR [--record REPORT] [--json]
  qoredb-goals seed    --archive DIR --evidence FILE [--json]
  qoredb-goals round   --archive DIR --nomination FILE --incumbent FILE --challenger FILE [--json]
  qoredb-goals verify-replay --reference FILE --answers FILE --context FILE [--out FILE] [--json]
  qoredb-goals history --archive DIR [--task ID] [--failure-family ID] [--json]
  qoredb-goals memory  --archive DIR --task ID --failure-family ID [--limit N] [--json]
  qoredb-goals gate    [--profile research|FILE] [--json]
  qoredb-goals profile [--profile research|FILE] [--json]
  qoredb-goals --help

assess, seed, round and gate accept --profile research|FILE; default is the QoreDB
multi-PB gate (G01–G09 together, minimum 2 PB). Research is not qualification.
QoreDB Labs registers committed source and verification references only. The
production project owns builds and decisions. record-release only logs facts.
stage-release writes evidence, not executables. verify-release needs the registry
and externally built binary for v2; v1 is read-only. It exits 3 when blocked;
even a complete review never publishes, deploys or qualifies the multi-PB product.
Rounds are archived even without promotion. verify-replay produces research-only
evidence; it executes no candidate output. synthesize, release-space, envelope,
repair-space, read-space, prefix-space, gate-space, splice-space, field-space,
edge-space, select-space, weave-space and frontier-space are planning tests only.
check-performance runs paired, repeated bench-server measurements of a control and
candidate binary and fails on gated per-metric regressions. It is local regression
evidence only, not a performance, multi-PB or production qualification claim.
";

#[cfg(test)]
mod tests {
    use super::USAGE;

    #[test]
    fn documents_check_performance() {
        assert!(USAGE.contains("check-performance --control"));
        assert!(USAGE.contains("--group-size N"));
    }
}
