#!/usr/bin/env nu
# Unit-normalized prices and one-domain sensitivities, not qualification.
use capacity-fleet-budget.nu [compute-hint requests]

const PB = 1_000_000_000_000_000
const GIB = 1_073_741_824
const TIB = 1_099_511_627_776
const DAY = 86_400
const MONTH = 2_592_000
const YEAR = 31_536_000
const PORT_1G = 125_000_000
const PORT_10G = 1_250_000_000
const N2_EGRESS = 4_000_000_000
const N2_FLOW = 375_000_000
const TEN_TIB_GIB = 10_240
const MID_TIB_GIB = 143_360
const HUNDRED_FIFTY_TIB_GIB = 153_600
const LIMIT = 9_000_000_000_000_000_000
const HOT_SITES = 3
const CODED_SITES = 8
const CODED_READ_DOMAINS = 5
const COPIED_SITES = 3
const RAM_LADDER = [4 8 16 64]
const INDEX_BYTES_PER_VERSION = 64

def cdiv [a:int b:int] { ($a // $b) + (if ($a mod $b) == 0 { 0 } else { 1 }) }
def fail [msg:string] { error make {msg: $"capacity-fleet: ($msg)"} }
def guard [a:int] {
    if ($a > $LIMIT) or ($a < (0 - $LIMIT)) { fail "integer range" }
    $a
}
# Scale a price-sheet number to six decimals (micro-units, or ppm for ratios).
def s6 [v:any] {
    if (($v | describe) == "int") { $v * 1_000_000 } else { ($v * 1_000_000 | math round | into int) }
}
# a * ppm / 1e6 without forming a * ppm.
def mul-ppm [a:int p:int] {
    guard ((($a // 1_000_000) * $p) + (cdiv ((($a mod 1_000_000)) * $p) 1_000_000))
}
# Provisioned capacity that keeps `pct` of it unused: ceil(a/(1-pct)).
def with-reserve [a:int pct:int] {
    if $pct < 0 or $pct >= 100 { fail "reserve percent" }
    let keep = (100 - $pct)
    guard ($a + (($a // $keep) * $pct) + (cdiv ((($a mod $keep)) * $pct) $keep))
}

def card [sources:list title:string] {
    let hit = ($sources | where {|s| ($s.title == $title) and $s.verified})
    if ($hit | length) != 1 { fail $"price card ($title)" }
    $hit | first | get values
}

def price-book [sheet:record] {
    if not (($sheet.scope | str contains "Published examples")) { fail "price scope" }
    let g = (card $sheet.sources "Google Cloud Storage pricing")
    let gn = (card $sheet.sources "Cloud Storage request rate and access distribution guidelines")
    let gq = (card $sheet.sources "Cloud Storage quotas and limits")
    let e = (card $sheet.sources "Google Compute Engine VM instance pricing")
    let b = (card $sheet.sources "Compute Engine network bandwidth")
    let h = (card $sheet.sources "Hetzner SX295 dedicated storage server")
    let l = (card $sheet.sources "Hetzner 10G uplink")
    let a = (card $sheet.sources "Hetzner dedicated server add-on prices")
    let eg = ($g.internet_egress_usd_per_gib)
    let p = {
        gcs_gib_micro: (s6 $g.standard_usd_per_gib_month)
        gcs_decimal_gb_micro: (s6 $g.standard_usd_per_decimal_gb_month)
        class_a_micro: (s6 $g.class_a_usd_per_1000_operations)
        class_b_micro: (s6 $g.class_b_usd_per_1000_operations)
        egress_micro: {tier1: (s6 ($eg | get "first_10_tib")), tier2: (s6 ($eg | get "ten_to_150_tib")), tier3: (s6 ($eg | get "above_150_tib"))}
        n2_hour_micro: (s6 $e.usd_per_hour_on_demand)
        n2_vcpus: ($e.vcpus | into int) n2_memory_gib: ($e.memory_gib | into int)
        n2_max_egress: ($b.n2_per_instance_max_egress_gbps | into int) n2_flow_egress: ($b.per_flow_egress_outside_vpc_gbps | into int)
        writes_per_s_bucket: ($gn.initial_writes_per_s_per_bucket | into int) reads_per_s_bucket: ($gn.initial_reads_per_s_per_bucket | into int)
        object_max_tib: ($gq.max_object_size_tib | into int)
        sx_month_micro: (s6 $h.eur_per_month_excl_vat)
        sx_setup_micro: (s6 $h.setup_eur_excl_vat)
        sx_ram: (($h.ram_gb | into int) * 1_000_000_000)
        sx_hdd_count: ($h.hdd_count | into int)
        sx_hdd_tb: ($h.hdd_tb_each | into int)
        sx_raw: (($h.raw_hdd_tb | into int) * 1_000_000_000_000)
        sx_nvme: ((s6 $h.nvme_tb) * 1_000_000)
        sx_port_gbps: ($h.guaranteed_bandwidth_gbps | into int)
        sx_locations: 2
        uplink_month_micro: (s6 $a.uplink_10gbit_eur_per_month)
        uplink_tb_included: ($l.included_outbound_tb | into int)
        uplink_tb_overage_micro: (s6 $l.overage_eur_per_tb)
    }
    let conversions = (
        ($p.gcs_gib_micro == 20_000) and ($p.class_a_micro == 5_000) and ($p.class_b_micro == 400)
        and ($p.n2_hour_micro == 1_553_888) and ($p.sx_month_micro == 879_000_000)
        and ($p.sx_setup_micro == 439_000_000) and ($p.uplink_month_micro == 43_000_000)
        and ($p.egress_micro.tier1 == 120_000) and ($p.egress_micro.tier3 == 80_000)
        and ($p.sx_hdd_count * $p.sx_hdd_tb * 1_000_000_000_000 == $p.sx_raw)
        and ($p.sx_port_gbps == 1))
    if not $conversions { fail "price conversion" }
    $p | merge {conversions: $conversions, unverified: ($sheet.sources | where {|s| not $s.verified} | get title)}
}

def measurements-check [m:record] {
    let need = [schema qualification_evidence source_sha256 frame_low_ppm frame_high_ppm
        fg_min_ns fg_max_ns voter_min_ns voter_max_ns bytes_per_group positions]
    let miss = ($need | where {|c| $c not-in ($m | columns)})
    if ($miss | length) > 0 { fail $"measurement fields ($miss)" }
    if $m.schema != "qoredb-capacity/resources/v1" { fail "measurement schema" }
    if $m.qualification_evidence != false { fail "qualification flag" }
    if not ($m.source_sha256 =~ '^[0-9a-f]{64}$') { fail "source digest" }
    let low = ($m.frame_low_ppm | into int)
    let high = ($m.frame_high_ppm | into int)
    if $low < 1_000_000 or $high < $low { fail "frame ratio" }
    let fg_lo = ($m.fg_min_ns | into int)
    let fg_hi = ($m.fg_max_ns | into int)
    let v_lo = ($m.voter_min_ns | into int)
    let v_hi = ($m.voter_max_ns | into int)
    if $fg_lo <= 0 or $fg_lo > $fg_hi { fail "foreground times" }
    if $v_lo <= 0 or $v_lo > $v_hi { fail "voter times" }
    if ($m.bytes_per_group | into int) <= 0 or ($m.positions | into int) <= 0 { fail "group geometry" }
    {
        source_sha256: $m.source_sha256
        frame_low_ppm: $low
        frame_high_ppm: $high
        fg_min_ns: $fg_lo
        fg_max_ns: $fg_hi
        voter_min_ns: $v_lo
        voter_max_ns: $v_hi
        bytes_per_group: ($m.bytes_per_group | into int)
        positions: ($m.positions | into int)
    }
}

def plan-check [plan:record m:record] {
    if $plan.schema != "qoredb-capacity/plan/v1" { fail "plan schema" }
    if $plan.qualification_evidence != false { fail "plan qualification flag" }
    if $plan.reserve_pct != 20 or $plan.audit_days != 30 or $plan.repair_days != 7 { fail "plan budgets" }
    if $plan.growth_bps != 100_000_000 or $plan.logical_pb != [2 10 50] { fail "plan scale" }
    let per_position = (($plan.new_bytes_per_version | into int) * ($plan.versions_per_write | into int))
    if ($plan.writes_per_group | into int) != $m.positions { fail "plan positions" }
    if ($per_position * $m.positions) != $m.bytes_per_group { fail "plan group bytes" }
    true
}
def pinned [dir:string file:string digest:string] {
    let path = ($dir | path join "frozen.sha256")
    if not ($path | path exists) { return false }
    let hit = (open --raw $path | lines | where {|x| ($x | str ends-with $"  ($file)")})
    if ($hit | length) != 1 { return false }
    ((($hit | first) | split row " " | first) == $digest)
}

# One rung of the byte model: data across copies, explicit index, hot day.
def geometry [case:string payload:int ppm:int index_ppm:int ctx:record] {
    let coded = ($case == "Coded8Cold")
    let day = if $coded {$ctx.growth * $DAY} else {0}
    let data = if $coded {
        (cdiv (($payload - $day) * $CODED_SITES) $CODED_READ_DOMAINS)
    } else if $case == "Raw3" {
        (guard ($payload * $COPIED_SITES))
    } else {
        (mul-ppm $payload $ppm)
    }
    let index = if $coded { (mul-ppm $payload $index_ppm) } else { 0 }
    let hot = $ctx.hot_copies * $day
    {data: $data index: $index hot: $hot protected: (guard ($data + $index + $hot))}
}

def links [share:int write_bps:int ctx:record sites:int coded:bool] {
    let write = if $coded { (cdiv ($write_bps - $ctx.growth * $ctx.hot_copies) $sites) + $ctx.growth } else {cdiv $write_bps $sites}
    # Balanced original locations; a lost systematic packet needs five reads.
    let read = cdiv ($ctx.read_bps * (if $coded {12} else {3})) ($sites * ($sites - 1))
    let repair = (cdiv $share ($ctx.repair_days * $DAY))
    let donors = if $coded { $CODED_READ_DOMAINS } else { $sites - 1 }
    let hot = if $coded {cdiv ($ctx.growth * $DAY) ($ctx.repair_days * $DAY)} else {0}
    let cold = if $coded {cdiv ($share - $ctx.growth * $DAY) ($ctx.repair_days * $DAY)} else {$repair}
    let donor_total = if $coded {5 * $cold + $hot} else {$repair}
    let donor = if $coded {$cold + (cdiv $hot 2)} else {cdiv $donor_total $donors}
    let audit = (cdiv $share ($ctx.audit_days * $DAY))
    let steady = 2 * $write + $read + $audit
    let peak = $steady + ([$repair $donor] | math max)
    {write: $write read: $read audit: $audit repair: $repair donors: $donors donor: $donor donor_total: $donor_total
        steady: $steady peak: $peak}
}

def egress [bytes:int p:record] {
    let gib = (cdiv $bytes $GIB)
    let first = ([$gib $TEN_TIB_GIB] | math min)
    let middle = ([([$gib $TEN_TIB_GIB] | math max) - $TEN_TIB_GIB, $MID_TIB_GIB] | math min)
    let last = (([$gib $HUNDRED_FIFTY_TIB_GIB] | math max) - $HUNDRED_FIFTY_TIB_GIB)
    guard (($first * $p.egress_micro.tier1) + ($middle * $p.egress_micro.tier2) + ($last * $p.egress_micro.tier3))
}

# Detail for one (case, payload) cell. Fleet totals unless a field says per_site.
def detail [case:string payload:int ppm:int ctx:record p:record plan:record] {
    let coded = ($case == "Coded8Cold"); let sites = (if $coded { $CODED_SITES } else { $COPIED_SITES })
    let g = (geometry $case $payload $ppm $ctx.index_ppm $ctx)
    let total_ppm = (if $coded { 1_600_000 + $ctx.index_ppm } else { $ppm })
    let hot_write = (if $coded { $ctx.hot_copies * $ctx.growth } else { 0 })
    let write_bps = (guard ((mul-ppm $ctx.growth $total_ppm) + $hot_write))
    let share = (guard ((cdiv $g.data $sites) + (cdiv $g.index $sites) + (if $coded { $ctx.growth * $DAY } else { 0 })))
    let per_site = (with-reserve $share $ctx.reserve_pct)
    let backup = (with-reserve $g.protected $ctx.reserve_pct)
    let minimal = (guard ($sites * $per_site))
    let provisioned = (guard ($minimal + $per_site + $backup))
    let l = (links $share $write_bps $ctx $sites $coded)
    let peak = with-reserve $l.peak $ctx.reserve_pct
    let by_port_1g = (cdiv $peak $PORT_1G); let by_port_10g = (cdiv $peak $PORT_10G)
    let srv_capacity = (cdiv $per_site $p.sx_raw)
    let srv_1g = ([$srv_capacity $by_port_1g] | math max)
    let srv_10g = ([$srv_capacity $by_port_10g] | math max)
    let restore_bps = (cdiv $g.protected ($ctx.repair_days * $DAY))
    let backup_peak = with-reserve ($restore_bps + $write_bps) $ctx.reserve_pct
    let srv_backup = (cdiv $backup $p.sx_raw)
    let backup_1g = [$srv_backup (cdiv $backup_peak $PORT_1G)] | math max
    let backup_10g = [$srv_backup (cdiv $backup_peak $PORT_10G)] | math max
    let steady_1g = (guard (($sites * $srv_1g) + $backup_1g))
    let total_1g = (guard ($steady_1g + $srv_1g))
    let steady_10g = (guard (($sites * $srv_10g) + $backup_10g))
    let total_10g = (guard ($steady_10g + $srv_10g))
    let donor_servers = (guard ($l.donors * $srv_10g)); let donor_tb = (cdiv ((cdiv $l.donor $srv_10g) * $ctx.repair_days * $DAY) 1_000_000_000_000)
    let over_tb = ([($donor_tb - $p.uplink_tb_included) 0] | math max)
    let stored_gib = (cdiv ($g.protected + $g.protected) $GIB)
    let overlap_gib = (cdiv $share $GIB)
    let ops = requests $ctx $p $write_bps $g.protected $l
    let inst_repair = cdiv (with-reserve $l.donor_total $ctx.reserve_pct) $N2_EGRESS
    let audit_bps = $l.audit
    let audit_fleet = with-reserve (cdiv $g.protected $MONTH) $ctx.reserve_pct
    let ram_available = (guard ($srv_10g * $p.sx_ram))
    {
        case: $case coded: $coded copies: (if $coded { $CODED_SITES } else { $COPIED_SITES })
        sites: $sites ppm: $ppm payload_bytes: $payload
        data_bytes: $g.data index_bytes: $g.index hot_bytes: $g.hot protected_bytes: $g.protected
        site_share_bytes: $share per_site_provisioned: $per_site backup_site_provisioned: $backup
        provisioned_bytes: $provisioned minimal_bytes: $minimal
        free_minimal_bytes: ($minimal - $g.protected)
        rebuild_shortfall_bytes: ([($per_site - ($minimal - $g.protected)) 0] | math max)
        write_bps: $write_bps hot_write_bps: $hot_write total_ppm: $total_ppm
        hetzner: {
            usable_bytes_per_server: $p.sx_raw servers_by_capacity_per_site: $srv_capacity
            servers_per_site_1g: $srv_1g servers_per_site_10g: $srv_10g
            backup_1g:$backup_1g backup_10g:$backup_10g required_bps_per_site:$peak
            servers_steady_1g: $steady_1g servers_with_rebuild_1g: $total_1g
            servers_steady_10g: $steady_10g servers_with_rebuild_10g: $total_10g
            binding_1g: (if $by_port_1g > $srv_capacity { "port" } else { "capacity" })
            binding_10g: (if $by_port_10g > $srv_capacity { "port" } else { "capacity" })
            steady_bps_per_site: $l.steady
            peak_bps_per_site: $l.peak
            write_bps_per_site: $l.write
            read_bps_per_site: $l.read
            audit_bps_per_site: $audit_bps
            repair_bps_per_site: $l.repair
            donor_bps_each: $l.donor
            donor_total_bps: $l.donor_total
            donor_ports_1g: (cdiv (with-reserve $l.donor $ctx.reserve_pct) $PORT_1G)
            donor_ports_10g: (cdiv (with-reserve $l.donor $ctx.reserve_pct) $PORT_10G)
            audit_mb_s_per_server: (cdiv $audit_bps ($srv_10g * 1_000_000))
            peak_mb_s_per_server_10g: (cdiv $l.peak ($srv_10g * 1_000_000))
            server_rebuild_days_1g: (cdiv $p.sx_raw ($PORT_1G * $DAY))
            server_rebuild_days_10g: (cdiv $p.sx_raw ($PORT_10G * $DAY))
            monthly_eur_micro_1g: (guard ($steady_1g * $p.sx_month_micro))
            monthly_eur_micro_1g_rebuild: (guard ($total_1g * $p.sx_month_micro))
            monthly_eur_micro_10g: (guard ($steady_10g * ($p.sx_month_micro + $p.uplink_month_micro)))
            monthly_eur_micro_10g_rebuild: (guard ($total_10g * ($p.sx_month_micro + $p.uplink_month_micro)))
            setup_eur_micro: (guard ($steady_10g * $p.sx_setup_micro))
            rebuild_overage_eur_micro_10g: (guard ($over_tb * $donor_servers * $p.uplink_tb_overage_micro))
            rebuild_overage_eur_micro_1g: 0
        }
        gcs: ($ops | merge {
            stored_gib: $stored_gib
            index_gib: (cdiv $g.index $GIB)
            overlap_gib: $overlap_gib
            storage_usd_micro_month: (guard ($stored_gib * $p.gcs_gib_micro))
            index_usd_micro_month: (guard ((cdiv $g.index $GIB) * $p.gcs_gib_micro))
            storage_usd_micro_month_no_backup: (guard ((cdiv $g.protected $GIB) * $p.gcs_gib_micro))
            overlap_usd_micro_month: (guard ($overlap_gib * $p.gcs_gib_micro))
            repair_instances: $inst_repair
            repair_flows: (cdiv (with-reserve $l.donor_total $ctx.reserve_pct) $N2_FLOW)
            repair_compute_usd_micro: (guard ($inst_repair * $ctx.repair_days * 24 * $p.n2_hour_micro))
            audit_instances: (cdiv $audit_fleet $N2_EGRESS) audit_flows: (cdiv $audit_fleet $N2_FLOW)
            audit_compute_usd_micro: (guard ((cdiv $audit_fleet $N2_EGRESS) * 730 * $p.n2_hour_micro))
            egress_full_pass_usd_micro: (egress $g.protected $p)
        })
        restore: {
            days: $ctx.repair_days
            read_bps: $restore_bps write_bps_per_site: $l.repair
            instances: (cdiv $backup_peak $N2_EGRESS)
            flows: (cdiv $backup_peak $N2_FLOW)
            ports_1g: (cdiv $backup_peak $PORT_1G)
            ports_10g: (cdiv $backup_peak $PORT_10G)
            local_scan_mb_s_per_server: (cdiv $l.repair ($srv_1g * 1_000_000))
        }
        ram: ($ctx.ram_ladder | each {|bpv|
            let fleet = (guard ((cdiv $payload $plan.new_bytes_per_version) * $bpv))
            let site = (cdiv $fleet $sites)
            let provision = with-reserve $site $ctx.reserve_pct
            {bytes_per_version: $bpv fleet_bytes: $fleet site_bytes: $site required_bytes:$provision
                available_bytes: $ram_available fits: ($provision <= $ram_available)}
        })
    }
}

def compact [d:record] {
    {payload_bytes: $d.payload_bytes protected_bytes: $d.protected_bytes
        provisioned_bytes: $d.provisioned_bytes minimal_bytes: $d.minimal_bytes
        free_minimal_bytes: $d.free_minimal_bytes rebuild_shortfall_bytes: $d.rebuild_shortfall_bytes
        servers_steady_10g: $d.hetzner.servers_steady_10g
        monthly_eur_micro_10g: $d.hetzner.monthly_eur_micro_10g
        storage_usd_micro_month: $d.gcs.storage_usd_micro_month}
}

export def fleet [data:path measurements:record] {
    let dir = ($data | path expand)
    let example = $dir == ('docs/research' | path expand)
    let prefix = if $example {'capacity-'} else {''}
    let plan_raw = open --raw ($dir | path join $"($prefix)plan.json")
    let prices_raw = open --raw ($dir | path join $"($prefix)prices.nuon")
    let plan = $plan_raw | from json
    let sheet = $prices_raw | from nuon
    let m = (measurements-check $measurements)
    plan-check $plan $m | ignore
    let p = (price-book $sheet)
    let plan_sha = $plan_raw | hash sha256
    let prices_sha = $prices_raw | str trim --right | hash sha256
    let pin_plan = if $example {$plan_sha == '1a5e68099aac74c1d253b28ac3382c7d1e71ad5e59b9e6aa1eec99fda776520c'} else {pinned $dir "plan.json" $plan_sha}
    let pin_prices = if $example {$prices_sha == 'abe8f40b8091bf2540f205fdf8b82f584a00e887e3d55c6314a4e1d2b08cc833'} else {pinned $dir "prices.nuon" $prices_sha}
    if $pin_plan == false or $pin_prices == false { fail "frozen pins" }
    let growth = ($plan.growth_bps | into int)
    let index_ppm = (cdiv (1_600_000 * $INDEX_BYTES_PER_VERSION) ($plan.new_bytes_per_version | into int))
    let ctx = {
        growth: $growth
        read_bps: 200_000_000
        reserve_pct: ($plan.reserve_pct | into int)
        audit_days: ($plan.audit_days | into int)
        repair_days: ($plan.repair_days | into int)
        hot_copies: $HOT_SITES
        index_ppm: $index_ppm
        ram_ladder: $RAM_LADDER
    }
    let cases = [
        {case: "Raw3" ppm: 3_000_000}
        {case: "FramesLow" ppm: $m.frame_low_ppm}
        {case: "FramesHigh" ppm: $m.frame_high_ppm}
        {case: "Coded8Cold" ppm: 1_600_000}
    ]
    let sizes = ($plan.logical_pb | each {|pb| ($pb | into int)})
    let rows = ($cases | each {|c|
        $sizes | each {|pb|
            let payload = (guard ($pb * $PB))
            let year_growth = (guard ($growth * $YEAR))
            let after = (guard ($payload + $year_growth))
            let d_now = (detail $c.case $payload $c.ppm $ctx $p $plan)
            let d_year = (detail $c.case $after $c.ppm $ctx $p $plan)
            $d_year | merge {
                pb: $pb
                year_growth_bytes: $year_growth
                year_payload_bytes: $after
                now: (compact $d_now)
            }
        }
    } | flatten)
    let bind = ($rows | where {|r| $r.pb == 50 and $r.case == "FramesHigh"} | first)
    let coded50 = ($rows | where {|r| $r.pb == 50 and $r.case == "Coded8Cold"} | first)
    let reserve_ladder = ([0 10 20 30 50] | each {|pct|
        let d = (detail "FramesHigh" ($bind.year_payload_bytes) $m.frame_high_ppm ($ctx | merge {reserve_pct: $pct}) $p $plan)
        {reserve_pct: $pct provisioned_bytes: $d.provisioned_bytes servers_steady_10g: $d.hetzner.servers_steady_10g
            monthly_eur_micro_10g: $d.hetzner.monthly_eur_micro_10g storage_usd_micro_month: $d.gcs.storage_usd_micro_month}
    })
    let index_ladder = ([0 1 2 4] | each {|mult|
        let ppm = ($index_ppm * $mult)
        let d = (detail "Coded8Cold" ($coded50.year_payload_bytes) 1_600_000 ($ctx | merge {index_ppm: $ppm}) $p $plan)
        {index_multiple: $mult index_ppm: $ppm protected_bytes: $d.protected_bytes
            servers_steady_10g: $d.hetzner.servers_steady_10g
            monthly_eur_micro_10g: $d.hetzner.monthly_eur_micro_10g
            storage_usd_micro_month: $d.gcs.storage_usd_micro_month}
    })
    let hot_ladder = ([1 2 3] | each {|copies|
        let d = (detail "Coded8Cold" ($coded50.year_payload_bytes) 1_600_000 ($ctx | merge {hot_copies: $copies}) $p $plan)
        {hot_copies: $copies hot_bytes: $d.hot_bytes provisioned_bytes: $d.provisioned_bytes
            monthly_eur_micro_10g: $d.hetzner.monthly_eur_micro_10g}
    })
    let read_ladder = ([0 200 1000] | each {|mb|
        let d = (detail "FramesHigh" ($bind.year_payload_bytes) $m.frame_high_ppm ($ctx | merge {read_bps: ($mb * 1_000_000)}) $p $plan)
        {read_mb_s: $mb peak_bps_per_site: $d.hetzner.peak_bps_per_site
            class_b_usd_micro_month: $d.gcs.class_b_usd_micro_month servers_per_site_10g: $d.hetzner.servers_per_site_10g}
    })
    let energy = {
        hypothetical: true source: "not from prices.nuon; rent already includes power"
        w_per_server: 450 eur_per_kwh_micro: 300_000
        eur_micro_month_at_50pb: (guard ($bind.hetzner.servers_steady_10g * 450 * 730 * 300_000 // 1_000))
        note: "hypothetical owned-hardware energy only; not added to any total"
    }
    let independent = $p.sx_locations >= $CODED_SITES
    let checks = {
        measurements: true plan: true price_conversion: $p.conversions
        pin_plan: ($pin_plan != false) pin_prices: ($pin_prices != false)
        units: (($growth * $YEAR) == 3_153_600_000_000_000 and $m.bytes_per_group == (1888 * 4))
        reserve: ((with-reserve 1_000_000_000 20) == 1_250_000_000)
        link: ((([ (cdiv 4_300_000_000 $PORT_1G) (cdiv 4_300_000_000 $PORT_10G) ]) == [35 4]))
        coded_no_credit: ($coded50.coded and not $independent) rows: (($rows | length) == 12)
    }
    {
        schema: "qoredb-capacity/fleet/v1"
        model: "planning-arithmetic-not-qualification"
        qualification_evidence: false
        source_sha256: $m.source_sha256
        plan_sha256: $plan_sha
        prices_sha256: $prices_sha
        prices_as_of: $sheet.as_of
        pins: {plan: $pin_plan, prices: $pin_prices}
        currencies: {hetzner: "EUR", gcs: "USD", fx: "none", tax: "excluded"}
        units: {
            bytes_per_pb: $PB gib_bytes: $GIB tib_bytes: $TIB day_seconds: $DAY month_seconds: $MONTH
            year_seconds: $YEAR growth_bytes_year: ($growth * $YEAR) port_1g_bytes_s: $PORT_1G
            port_10g_bytes_s: $PORT_10G n2_instance_bytes_s: $N2_EGRESS n2_flow_bytes_s: $N2_FLOW
        }
        plan: {
            reserve_pct: ($plan.reserve_pct | into int) audit_days: ($plan.audit_days | into int)
            repair_days: ($plan.repair_days | into int) growth_bps: $growth logical_pb: $sizes
            bytes_per_version: ($plan.new_bytes_per_version | into int)
            versions_per_write: ($plan.versions_per_write | into int)
        }
        measurements: $m
        assumptions: {
            copies: $COPIED_SITES coded_sites: $CODED_SITES coded_read_domains: $CODED_READ_DOMAINS
            coded_expansion_ppm: 1_600_000 raw3_ppm: 3_000_000 hot_copies: $HOT_SITES
            index_bytes_per_version: $INDEX_BYTES_PER_VERSION index_ppm: $index_ppm backup_copies: 1
            rebuild_overlap_sites: 1 read_bps: 200_000_000 read_unit_bytes: 4096
            priced_objects_bytes: [450_000_000_000 1_000_000] sx_raw_bytes_per_server: $p.sx_raw
            sx_ram_bytes_per_server: $p.sx_ram sx_locations: $p.sx_locations
            per_copy_note: "frame ppm is live summed frames over retained payload for all three copies combined; a small matched sample, used only as a stress projection, with no compression or retired-copy credit"
        }
        price_sheet: $p
        compute: (compute-hint $m $plan)
        sites: {
            copied_sites: $COPIED_SITES copied_domains_available: $p.sx_locations
            coded_sites: $CODED_SITES coded_credit_available: false
            gcs_region_domains: 1
            note: "no erasure-coding credit is taken; eight independent domains are not established"
        }
        scenarios: $rows
        sensitivities: {
            reserve: $reserve_ladder
            coded_index: $index_ladder
            coded_hot_copies: $hot_ladder
            read_rate: $read_ladder
            frame_ratio_ppm: {raw3: 3_000_000 low: $m.frame_low_ppm high: $m.frame_high_ppm}
            hypothetical_energy: $energy
        }
        open_costs: [
            {id: "three_independent_domains", why: "Hetzner lists FSN1 and HEL1; three copies need three failure domains"}, {id: "eight_independent_domains", why: "coded credit needs eight domains; none established, so its price is unearned"}
            {id: "gcs_region_independence", why: "one region is one failure domain; cross-region egress is unpriced here"}, {id: "site_switch_capacity", why: "no per-site or per-customer aggregate switch bandwidth is published"}
            {id: "hdd_throughput_iops", why: "no published disk IOPS, sequential rate or rebuild rate; only bytes and ports are checked"}, {id: "drive_replacement_sla", why: "99.9% network availability is not a drive or durability SLA"}
            {id: "operator_labour", why: "no public operations price; not guessed anywhere in this model"}, {id: "rack_and_power_distribution", why: "rent bundles power; racks, PDUs and cooling are unpriced"}
            {id: "energy", why: "only the explicitly hypothetical owned-hardware line exists"}, {id: "local_redundancy", why: "raw HDD capacity assumed; RAID would cut usable bytes"}
            {id: "gcs_autoscale_sla", why: "initial per-bucket rates ramp over minutes; not a throughput guarantee"}, {id: "gcs_egress_choice", why: "egress is priced only when a pass leaves the region; in-region is free"}
            {id: "aws_s3_unverified", why: "the price sheet records no verified S3 rate; none substituted"}, {id: "backblaze_throughput", why: "B2 publishes no throughput ceiling, so no capacity card"}
        ]
        checks: $checks
        ok: (($checks | values | all {|v| $v}))
    }
}
export def main [data:path = 'docs/research' input:path = 'docs/research/capacity-resources.json'] {
    let m = (open --raw ($input | path expand) | from json)
    print (fleet $data $m | to json -r)
}
