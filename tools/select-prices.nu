#!/usr/bin/env nu
# Independent integer verification of the original Select 024 price grid.
# Rebuilds the temporal directories, the depth-six prior rows, every 48-case
# deployment and its thresholds, then compares against the frozen artifacts.
use edge-prices.nu [shift-stats edge-query]
use select-prices-model.nu *
use select-prices-grid.nu *
use select-prices-physical.nu [pack-files regular-clock]

def sha [p: path] { open --raw $p | hash sha256 }
def load [dir: path, name: string] { open --raw ($dir | path join $name) | from json }
def as-bool [v: any] { $v | into bool }
def row-time [r: record] { $"($r.pb)/($r.slow)/($r.replace)/($r.churn)/($r.allocation)/($r.shape)/($r.layout)/($r.whole_entry)" }

def profile-checks [prof: record] {
    {
        schema: ($prof.schema == "qoredb-select/study/v1")
        shapes: ($prof.shapes == $SHAPES)
        layouts: ($prof.layouts == $LAYOUTS)
        keys: ($prof.keys == 16)
        bands: ($prof.bands == 4)
        views: ($prof.views == 9)
        branches: ($prof.branches == 3)
        cut: ($prof.cut == 18)
        window: ($prof.window_bytes == 4096)
        record: ($prof.record_bytes == 5120)
        range: ($prof.event_min == -1 and $prof.event_max == 64)
        table: ($prof.table_bytes == 352)
        descriptor: ($prof.descriptor_bytes == 32)
        segment: ($prof.segment_bytes == 16)
        positions: ($prof.positions == 8)
        step: ($prof.step_ns == 32000)
        pb: ($prof.pb == [2 10])
        slow: ($prof.slow == [100 25])
        allocation: ($prof.allocation == [512 4096])
        miss: ($prof.metadata_miss_ppm == $POINTS)
        resident: ($prof.resident_gb == $MEMORY)
        query: ($prof.query_bps == $QUERY)
        extra_read: ($prof.extra_read_bps == (edge-query 4608))
    }
}
def bindings [dir: path, prof: record, price: record, physical: record, canopy: record,
    edge: record, verify: record, names: list] {
    let hashes = ($names | reduce --fold {} {|name, acc| $acc | insert $name (sha ($dir | path join $name)) })
    let roots = $edge.roots
    let input = $edge.input.profile
    {
        hashes: $hashes
        plan: ($price.plan_sha256 == $hashes."profile.frozen.json")
        protocol: ($price.protocol_sha256 == $hashes."protocol.frozen.md")
        cost: ($price.cost_sha256 == $hashes."cost.frozen.md")
        physical: ($price.physical_sha256 == $hashes."physical.out")
        canopy_price: ($prof.price_sha256 == $hashes."canopy-price.out")
        edge: ($prof.edge_sha256 == $hashes."edge.json")
        mix: ($prof.mix_sha256 == $hashes."mix.json" and $input.mix_sha256 == $hashes."mix.json")
        schedule: ($prof.schedule_sha256 == $hashes."schedule.out")
        ledger: ($input.ledger_sha256 == $hashes."ledger.ndjson")
        records: ($prof.records_sha256 == $hashes."canopy/records.bin")
        catalog: ($prof.catalog_sha256 == $hashes."canopy/catalog.bin")
        run: ($canopy.run_sha256 == $hashes."canopy.out" and $roots.canopy == $hashes."canopy.out")
        root_price: ($roots.canopy-price == $hashes."canopy-price.out")
        audit: ($verify.ok == true and $verify.sha256 == $hashes."physical.out")
        qualification: ($price.qualification_evidence == false and $physical.qualification_evidence == false and $canopy.qualification_evidence == false and $edge.qualification_evidence == false)
        rows: ($price.prior_bills == 1536 and $price.miss_ppm == $POINTS and $price.gb == $MEMORY)
        splice_cost: ($input.cost_sha256 == $hashes."cost.out")
        edge_schedule: ($input.schedule_sha256 == $hashes."schedule.out")
    }
}
def physical_oks [rows: list, blocked: list] {
    let used = ["anchor" "index" "replay" "auxiliary_pages" "longest" "sizes" "occupancy"]
    let rebuilt = ($rows | each {|r| {shape: $r.shape, layout: $r.layout, files: (pack-files $r.shape $r.layout)} })
    let pairs = (0..<($rows | length) | each {|i|
        (($rebuilt | get $i).files | select ...$used) == (($rows | get $i).files | select ...$used) })
    let expected = ($SHAPES | each {|s| $LAYOUTS | where {|l| $l != "Formula" or $s == "Clock" } | each {|l| $"($s)/($l)" } } | flatten | sort)
    let seen = ($rows | each {|r| $"($r.shape)/($r.layout)" } | sort)
    let shapes = ($blocked | get shape | sort)
    let manifests = ($rows | enumerate | all {|e| let r = $e.item
        let key_bytes = (do {
            let s = (($rebuilt | get $e.index).files.sizes)
            if ($s | is-empty) { 0 } else { $s | math sum }
        })
        [
            (($r.files.manifest | columns | sort) == ["anchor.bin" "feed.bin" "index.bin" "records.bin"])
            (($r.files.manifest | values | all {|v| $v =~ '^[0-9a-f]{64}$' }))
            (($r.files.fence.anchor | length) == 32)
            ($r.files.fence.purged == null)
            ($r.files.key_bytes == $key_bytes)
            ($r.files.body_pages * 5120 == $r.files.records)
            (($r.files.bodies | length) == 32)
        ] | all {|v| $v } })
    {
        rows: (($rows | length) == 19)
        files: ($pairs | all {|x| $x })
        layout: ($seen == $expected)
        blocked: (($blocked | length) == 5 and ($blocked | get fallback | uniq) == ["Switch"] and $shapes == (($SHAPES | where {|s| $s != "Clock" }) | sort))
        formula: ((regular-clock) == [])
        diagnostics: $manifests
    }
}
def prior-checks [rows: list, star: record, grids: record] {
    let depth = ($rows | where {|r| $r.canopy.depth == 6 })
    mut checks = []
    mut produced = []
    for r in $depth {
        let p = (canopy-pack $r.pack.unit)
        let got = (prior-row ($grids | get ($r.pb | into string)) $star $p $r.pb $r.slow (as-bool $r.replace) (as-bool $r.churn))
        let meta = (canopy-meta $p $r.pb 6 $got.all_limit)
        let derived = ($p | reject locator_accesses max_accesses)
        let declared = ($r.pack | reject locator_accesses max_accesses)
        $checks = ($checks | append {
            id: $"($r.pb)/($r.slow)/($r.pack.unit)/($r.replace)/($r.churn)"
            pack: ($derived == $declared and $r.pack.locator_accesses == 8 and $r.pack.max_accesses == 1)
            groups: ($got.groups == $r.groups)
            limits: ($got.limits == $r.limits)
            all_limit: ($got.all_limit == $r.all_limit)
            masks: ($got.masks == $r.masks)
            pass: ($got.pass == $r.pass)
            hit: ($got.case190_hit == $r.case190_hit)
            miss: ($got.case190_miss == $r.case190_miss)
            temporary: ($got.temporary_bytes == $r.temporary_bytes)
            billing: ($got.bills_sha256 == $r.bills_sha256)
            canopy: ($meta == $r.canopy)
        })
        $produced = ($produced | append $got)
    }
    let flags = ["pack" "groups" "limits" "all_limit" "masks" "pass" "hit" "miss" "temporary" "billing" "canopy"]
    {
        rows: (($depth | length) == 32)
        fields: ($checks | all {|c| ($flags | all {|f| $c | get $f }) })
        failures: ($checks | where {|c| ($flags | any {|f| not ($c | get $f) }) } | get id)
        cases: (($produced | get limits | first | length))
        bills_sha256: ($produced | get bills_sha256)
    }
}
def select-checks [rows: list, physical: list, star: record, grids: record, prior: list] {
    let plans = ($physical | select shape layout files)
    let keyed = ($plans | reduce --fold {} {|r, acc| $acc | insert $"($r.shape)/($r.layout)" $r })
    let depth = ($prior | where {|r| $r.canopy.depth == 6 })
    let want = ($rows | reduce --fold {} {|r, acc| $acc | insert (row-time $r) $r })
    mut checks = []
    mut produced = []
    for before in $depth {
        let p = (canopy-pack $before.pack.unit)
        let grid = ($grids | get ($before.pb | into string))
        for shape in $SHAPES {
            for layout in $LAYOUTS {
                if $layout == "Formula" and $shape != "Clock" { continue }
                let files = ($keyed | get $"($shape)/($layout)" | get files)
                for entire in [false true] {
                    let got = (select-row $grid $star $p $files $shape $layout $entire $before.pb $before.slow (as-bool $before.replace) (as-bool $before.churn))
                    let key = (row-time $got)
                    let target = if $key in ($want | columns) { $want | get $key } else { null }
                    let fields = ["shape" "layout" "pb" "slow" "replace" "churn" "allocation" "whole_entry"
                        "directory" "ceilings" "all_limit" "minimum" "fixed" "extra" "cache" "adversarial"
                        "pass" "under_cap" "stress" "billing_sha256" "case190" "miss190"]
                    let same = ($target != null and ($fields | all {|f| ($got | get $f) == ($target | get $f) }))
                    $checks = ($checks | append {
                        key: $key, found: ($target != null), same: $same
                        bad: ($fields | where {|f| $target != null and ($got | get $f) != ($target | get $f) })
                    })
                    $produced = ($produced | append $got)
                }
            }
        }
    }
    let keys = ($produced | each {|r| row-time $r })
    let final = $produced
    let checked = $checks
    let by_layout = ($LAYOUTS | each {|l|
        let rs = ($final | where {|r| $r.layout == $l })
        {
            layout: $l, rows: ($rs | length)
            fixed: (0..5 | each {|j| ($rs | each {|r| $r.pass | get $j } | math sum) })
        }
    })
    {
        rows: (($final | length) == 1216)
        cases: (($final | get ceilings | first | length))
        distinct: (($keys | uniq | length) == 1216)
        found: ($checked | all {|c| $c.found })
        fields: ($checked | all {|c| $c.same })
        failures: ($checked | where {|c| not $c.same } | first 8 | to json -r)
        thresholds: $POINTS
        resident_gb: $MEMORY
        allocations: ($final | get allocation | uniq | sort)
        entry_modes: ($final | get whole_entry | uniq | sort)
        pass_totals: (0..5 | each {|j| ($final | each {|r| $r.pass | get $j } | math sum) })
        complete: (0..5 | each {|j| ($final | where {|r| ($r.pass | get $j) == 48 } | length) })
        under_cap_totals: (0..4 | each {|j| ($final | each {|r| $r.under_cap | get $j } | math sum) })
        stress_totals: (0..3 | each {|j| ($final | each {|r| $r.stress | get $j } | math sum) })
        by_layout: $by_layout
        case190: {
            hit: ($final | where {|r| $r.case190.fits } | length)
            miss: ($final | where {|r| $r.miss190.fits } | length)
            cap_null: ($final | where {|r| $r.all_limit == null } | length)
            cap_full: ($final | where {|r| $r.all_limit == $ONE } | length)
            cap_room: ($final | where {|r| $r.all_limit != null and $r.all_limit < $ONE } | length)
        }
        rows_sha256: ($final | to json -r | hash sha256)
    }
}
export def prices [data: path] {
    let dir = ($data | path expand)
    if not (($dir | path type) == "dir") { fail $"no data directory ($dir)" }
    let names = ["profile.frozen.json" "protocol.frozen.md" "cost.frozen.md" "physical.out"
        "canopy-price.out" "edge.json" "mix.json" "ledger.ndjson" "schedule.out"
        "canopy.out" "canopy/records.bin" "canopy/catalog.bin" "cost.out" "verify.out" "price.out"]
    let missing = ($names | where {|n| not (($dir | path join $n) | path exists) })
    if ($missing | length) > 0 { fail $"missing ($missing | str join ', ')" }
    let prof = (open ($dir | path join "profile.frozen.json"))
    let mix = (open ($dir | path join "mix.json"))
    let physical = (load $dir "physical.out")
    let canopy = (load $dir "canopy-price.out")
    let price = (load $dir "price.out")
    let edge = (open ($dir | path join "edge.json"))
    let verify = (load $dir "verify.out")
    let cost = (load $dir "cost.out")
    let bound = (bindings $dir $prof $price $physical $canopy $edge $verify $names)
    let profile = (profile-checks $prof)
    let stats = (shift-stats 1024)
    let frozen = ($cost.stats | where {|s| $s.page == 1024 and $s.shape == "Shift" } | first)
    let shared = ["leaves" "tree_nodes" "tree_bytes" "kept_summaries" "dropped_summaries"
        "opened_leaves" "opened_bytes" "proof_old_bytes" "fragments" "fragment_bytes"
        "removed_bytes" "inherited_bytes" "literals" "literal_bytes" "output_parts"
        "merges" "new_nodes" "new_node_bytes"]
    let frontier_ok = (($stats | select ...$shared) == ($frozen | select ...$shared))
    let frontier = {stats: ($stats | select ...$shared), frozen: ($frozen | select ...$shared), ok: $frontier_ok}
    let star = (prior-star $stats)
    let bulk = (bulks-of $mix)
    let grids = (grids-of $mix $bulk)
    let physical_ok = (physical_oks $physical.rows $physical.blocked)
    let prior = (prior-checks $canopy.rows $star $grids)
    let select = (select-checks $price.rows $physical.rows $star $grids $canopy.rows)
    let checks = {
        bindings: ($bound | reject hashes | values | all {|v| $v })
        profile: ($profile | values | all {|v| $v })
        frontier: $frontier.ok
        physical: (($physical_ok | reject rows | values | all {|v| $v }) and $physical_ok.rows)
        prior: (($prior | get rows) and ($prior | get fields))
        select: (($select | get rows) and ($select | get distinct) and ($select | get found) and ($select | get fields))
    }
    {
        schema: "qoredb-select/prices/v1"
        qualification_evidence: false
        plan_sha256: $price.plan_sha256
        protocol_sha256: $price.protocol_sha256
        cost_sha256: $price.cost_sha256
        physical_sha256: $price.physical_sha256
        bindings: $bound
        profile: $profile
        frontier: {page: $frozen.page, shape: $frozen.shape, kept_summaries: $stats.kept_summaries,
            proof_old_bytes: $stats.proof_old_bytes, new_node_bytes: $stats.new_node_bytes,
            tree_bytes: $stats.tree_bytes, ok: $frontier.ok}
        physical: $physical_ok
        prior: ($prior | select rows fields failures cases)
        select: $select
        checks: $checks
        ok: ($checks | values | all {|v| $v })
    }
}

export def main [data: path] { prices $data | to json -r }
