#!/usr/bin/env nu
# Focused tests for tools/capacity-fleet.nu. Synthetic, marked input only.
use std assert
use ./capacity-fleet.nu [fleet]

const PB = 1_000_000_000_000_000
const GIB = 1_073_741_824
const YEAR_GROWTH = 3_153_600_000_000_000
const PORT_1G = 125_000_000
const PORT_10G = 1_250_000_000

def ceil [a:int b:int] { ($a // $b) + (if ($a mod $b) == 0 { 0 } else { 1 }) }
# reserve 20% of provisioned capacity means consumed * 5/4.
def quarter [a:int] { ceil ($a * 5) 4 }
def rejects [data:path m:record] {
    try { fleet $data $m | ignore; false } catch {|e| true }
}
def row [d:record pb:int case:string] { $d.scenarios | where {|r| $r.pb == $pb and $r.case == $case} | first }

def main [data:path = 'docs/research'] {
    let dir = ($data | path expand)
    let raw = {schema:"qoredb-capacity/resources/v1" qualification_evidence:false
        source_sha256:(1..64 | each {"0"} | str join) frame_low_ppm:3100000 frame_high_ppm:4300000
        fg_min_ns:37890000 fg_max_ns:38775000 voter_min_ns:11400000 voter_max_ns:11600000
        bytes_per_group:7552 positions:4}
    let d = (fleet $data $raw)

    assert ($d.units.bytes_per_pb == $PB)
    assert ($d.units.gib_bytes == $GIB)
    assert ($d.units.growth_bytes_year == $YEAR_GROWTH)
    assert ($d.plan.growth_bps == 100_000_000 and $d.plan.logical_pb == [2 10 50])
    assert ($d.compute.bytes_per_position == 1888)
    assert (1888 == ($d.plan.bytes_per_version * $d.plan.versions_per_write))
    assert ($d.measurements.bytes_per_group == 7552 and 7552 == 1888 * 4)
    assert ($d.assumptions.index_ppm == (ceil 102_400_000 $d.plan.bytes_per_version))
    assert ($d.compute.positions_1888_s == 52967 and $d.compute.group_budget_ns == 60416)
    assert ($d.price_sheet.conversions)
    assert ($d.price_sheet.gcs_gib_micro == 20_000)
    assert ($d.price_sheet.sx_raw == 308_000_000_000_000)
    assert ($d.price_sheet.uplink_month_micro == 43_000_000)

    let payload = ($d.scenarios | where {|r| $r.pb == 50} | first | get year_payload_bytes)
    assert ($payload == 50 * $PB + $YEAR_GROWTH)
    assert ((row $d 50 "Raw3").protected_bytes == $payload * 3)
    assert ((row $d 50 "FramesLow").protected_bytes == ($payload * 31) // 10)
    assert ((row $d 50 "FramesHigh").protected_bytes == ($payload * 43) // 10)
    let coded = (row $d 50 "Coded8Cold")
    let day = $d.plan.growth_bps * 86400
    assert ($coded.data_bytes == (($payload - $day) * 8) // 5)
    assert ($coded.hot_bytes == 3 * $day)
    assert (($coded.protected_bytes - $coded.data_bytes - $coded.index_bytes) == $coded.hot_bytes)
    assert ($coded.index_bytes == ($payload // 1000000) * 216950)

    let now2 = (row $d 2 "Raw3")
    assert ($now2.now.minimal_bytes == 3 * (quarter ($now2.now.protected_bytes // 3)))
    assert ($now2.now.provisioned_bytes == ($now2.now.minimal_bytes + (quarter ($now2.now.protected_bytes // 3)) + (quarter $now2.now.protected_bytes)))
    assert ($now2.now.servers_steady_10g == (3 * (ceil (quarter ($now2.now.protected_bytes // 3)) 308_000_000_000_000) + (ceil (quarter $now2.now.protected_bytes) 308_000_000_000_000)))
    assert ($now2.now.free_minimal_bytes == ($now2.now.minimal_bytes - $now2.now.protected_bytes))
    let ladder = ($d.sensitivities.reserve | get provisioned_bytes)
    assert (($ladder | window 2 | all {|w| ($w | get 1) > ($w | get 0)}))
    let bind_provisioned = (row $d 50 "FramesHigh").provisioned_bytes
    assert ((($d.sensitivities.reserve | where {|r| $r.reserve_pct == 20} | first | get provisioned_bytes)) == $bind_provisioned)
    assert ((($d.sensitivities.reserve | where {|r| $r.reserve_pct == 0} | first | get provisioned_bytes)) < $bind_provisioned)

    let hi = (row $d 50 "FramesHigh")
    assert ($hi.hetzner.binding_1g == "port")
    assert ($hi.hetzner.servers_per_site_1g > $hi.hetzner.servers_per_site_10g)
    assert ($hi.hetzner.servers_per_site_10g == ([ (ceil (quarter $hi.hetzner.peak_bps_per_site) $PORT_10G) (ceil $hi.per_site_provisioned 308_000_000_000_000) ] | math max))
    assert ((ceil $hi.hetzner.peak_bps_per_site $hi.hetzner.servers_per_site_10g) <= 1000000000)
    let hot = ceil $day (7 * 86400)
    let cold = ceil ($coded.site_share_bytes - $day) (7 * 86400)
    assert ($coded.hetzner.donor_total_bps == 5 * $cold + $hot)
    assert ($coded.hetzner.donor_bps_each == $cold + (ceil $hot 2))
    assert ($hi.hetzner.donor_total_bps == $hi.hetzner.repair_bps_per_site)
    assert ($hi.hetzner.donor_bps_each == (ceil $hi.hetzner.repair_bps_per_site 2))
    assert ($hi.hetzner.donor_ports_10g == (ceil $hi.hetzner.donor_bps_each 1000000000))
    assert ((ceil $hi.hetzner.peak_bps_per_site $hi.hetzner.servers_per_site_1g) <= 100000000)
    assert ($hi.hetzner.repair_bps_per_site == (ceil $hi.site_share_bytes (7 * 86_400)))
    assert ($hi.hetzner.donor_bps_each == (ceil $hi.hetzner.repair_bps_per_site 2))
    assert ($hi.hetzner.steady_bps_per_site == (2 * $hi.hetzner.write_bps_per_site + $hi.hetzner.read_bps_per_site + $hi.hetzner.audit_bps_per_site))
    assert ($hi.hetzner.peak_bps_per_site == ($hi.hetzner.steady_bps_per_site + $hi.hetzner.repair_bps_per_site))
    # a bare 308 TB server cannot be rebuilt in seven days over 1 GbE, but can over 10 GbE
    assert ($hi.hetzner.server_rebuild_days_1g > 7 and $hi.hetzner.server_rebuild_days_10g <= 7)
    assert ($hi.restore.read_bps == (ceil $hi.protected_bytes (7 * 86_400)))
    assert ($hi.restore.ports_10g == (ceil ($hi.restore.read_bps + $hi.write_bps) 1000000000))
    assert ($d.compute.spacing_min_ns == (ceil ($d.measurements.fg_min_ns * 5) 4))
    assert ($d.compute.spacing_min_ns > $d.compute.group_budget_ns)
    assert ($d.compute.lanes_fg_1888 > 1 and $d.compute.lanes_fg_1000 > $d.compute.lanes_fg_1888)
    assert (not $d.compute.partitioned)

    let reads = (ceil 200_000_000 4096)
    assert ($hi.gcs.reads_s_4k == $reads)
    assert ($hi.gcs.class_b_ops_month == ((200000000 * 2592000 // 4096) + (ceil $hi.protected_bytes 1000000)))
    assert ($hi.gcs.class_b_usd_micro_month == (ceil ($hi.gcs.class_b_ops_month * 400) 1000))
    assert ($hi.gcs.storage_usd_micro_month_no_backup == (ceil $hi.protected_bytes $GIB) * 20_000)
    assert ($hi.gcs.storage_usd_micro_month > $hi.gcs.storage_usd_micro_month_no_backup)
    assert ($hi.gcs.egress_full_pass_usd_micro > $hi.gcs.storage_usd_micro_month)
    assert ($d.sensitivities.hypothetical_energy.hypothetical)

    assert ($d.sites.copied_domains_available < $d.sites.copied_sites)
    assert (not $d.sites.coded_credit_available)
    assert (($d.open_costs | where {|c| $c.id == "three_independent_domains"} | length) == 1)
    assert (($d.open_costs | where {|c| $c.id == "operator_labour"} | length) == 1)

    assert ($d.ok and (($d.checks | values | all {|v| $v})))
    assert ($d.qualification_evidence == false)
    assert ($d.source_sha256 == $raw.source_sha256)
    assert ($d.prices_sha256 =~ '^[0-9a-f]{64}$')
    assert (($d.scenarios | length) == 12)
    assert ((fleet $data $raw | to json -r) == ($d | to json -r))

    let stress = ($raw | merge {frame_low_ppm: 3_000_000, frame_high_ppm: 8_000_000
        fg_min_ns: 1_000_000, fg_max_ns: 2_000_000, voter_min_ns: 200_000, voter_max_ns: 400_000})
    let s = (fleet $data $stress)
    assert $s.ok
    assert ((row $s 50 "FramesHigh").protected_bytes == $payload * 8)
    assert ((row $s 50 "FramesLow").protected_bytes == $payload * 3)
    assert ((row $s 50 "FramesHigh").hetzner.binding_1g == "port")
    assert ($s.compute.spacing_min_ns == 1_250_000)
    assert ($s.compute.lanes_fg_1888 < $d.compute.lanes_fg_1888)

    assert (rejects $data ($raw | merge {qualification_evidence: true}))
    assert (rejects $data ($raw | merge {schema: "qoredb-capacity/resources/v2"}))
    assert (rejects $data ($raw | merge {source_sha256: "ABC"}))
    assert (rejects $data ($raw | merge {positions: 8}))
    assert (rejects $data ($raw | merge {frame_low_ppm: 5_000_000, frame_high_ppm: 4_000_000}))
    assert (rejects $data ($raw | merge {fg_min_ns: 0}))
    assert (rejects $data ($raw | reject bytes_per_group | into record))

    print ({schema: "qoredb-capacity/fleet-tests/v1" ok: true rows: ($d.scenarios | length)
        spacing_min_ns: $d.compute.spacing_min_ns group_budget_ns: $d.compute.group_budget_ns
        lanes_fg_1888: $d.compute.lanes_fg_1888
        servers_1g: $hi.hetzner.servers_per_site_1g servers_10g: $hi.hetzner.servers_per_site_10g
        prices_sha256: $d.prices_sha256} | to json -r)
}
