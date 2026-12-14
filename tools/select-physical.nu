# Independent Select 024 physical transcript verifier.
#
# Reconstructs the labelled fixture from docs/research/select-protocol.md and
# checks the original physical.out, installed.out, recovery.out, repair.out and
# verified-repair.out against the bytes in DATA. Exports `records`, which
# returns a concise evidence record with counts and notable checks.
#
# Scope: file manifests, canonical feeds, routing indexes, sealed record tables,
# outer guards, anchors and fences, the finite effective/recorded answer counts,
# layout-independent identities, install gate state and coded-stripe repair
# arithmetic. It does not decode coded bodies or re-run the Rust reader.
# Every result is derived from DATA bytes; no stored path is returned.

use ./select-physical-fixture.nu *
use ./select-physical-files.nu *
use ./select-physical-install.nu [install-checks]
use ./select-physical-repair.nu [repair-checks]

export def sha [b: binary] { $b | hash sha256 }

def read-json [d: path, name: string] { open --raw ($d | path join $name) | from json }

def file-hash [d: path, name: string] {
    let p = ($d | path join $name)
    if not ($p | path exists) { error make {msg: $"missing ($name)"} }
    (sha (open --raw $p | into binary))
}

def frozen-files [d: path, name: string] {
    open --raw ($d | path join $name) | lines
    | where {|l| ($l | str trim | str length) > 0 }
    | parse --regex '^(?<hash>[0-9a-f]{64})\s+(?<file>\S.*)$'
}

export def points-checks [row: record, tally: record] {
    let f = $row.files
    let p = $row.points
    let h = $row.history
    let key_sum = (if ($f.sizes | length) == 0 { 0 } else { $f.sizes | math sum })
    if $key_sum != $f.key_bytes { error make {msg: 'key entry sizes do not add up'} }
    if $f.body_pages * 5120 != $f.records or $f.records != 8192000 { error make {msg: 'record page count differs'} }
    if $f.auxiliary_pages * 4096 != $f.index + $f.replay or $f.replay != 20480 { error make {msg: 'auxiliary page count differs'} }
    if $p.effective != $tally.effective or $p.recorded != $tally.recorded { error make {msg: 'answer axis totals differ'} }
    if $p.live != $tally.live or $p.empty != $tally.empty or $p.deleted != $tally.deleted { error make {msg: 'effective answer states differ'} }
    if $p.different_axes != $tally.different_axes or $p.hits != $p.live { error make {msg: 'answer distinction counts differ'} }
    if $p.cold.feed != 0 or $p.cold.resident != 0 or $p.hot.auxiliary != 0 { error make {msg: 'uncounted residency appears'} }
    let flat = ($row.layout == 'Flat')
    let formula = ($row.layout == 'Formula')
    if $flat { if $p.index_only != $p.empty { error make {msg: 'Flat index-only answers differ'} } } else if $p.index_only != 0 { error make {msg: 'derived layouts cannot have index-only answers'} }
    let charged = ($p.live + $p.deleted)
    if $flat {
        if $p.cold.data != $charged or $p.hot.data != $charged { error make {msg: 'Flat data charges differ'} }
        if $p.cold.auxiliary != $p.effective or $p.recorded_auxiliary != $p.recorded { error make {msg: 'Flat directory charges differ'} }
        if $p.recorded_data != $tally.rec_live + $tally.rec_del { error make {msg: 'Flat recorded charges differ'} }
    } else {
        if $p.cold.data != $p.effective or $p.hot.data != $p.effective { error make {msg: 'non-Flat data charges differ'} }
        if $p.recorded_data != $p.recorded { error make {msg: 'non-Flat recorded charges differ'} }
        if $formula {
            if $p.cold.auxiliary != 0 or $p.recorded_auxiliary != 0 or $p.hot.resident != 0 { error make {msg: 'Formula must be fully derived'} }
        } else {
            if $p.cold.auxiliary != $p.effective or $p.recorded_auxiliary != $p.recorded { error make {msg: 'switch directory charges differ'} }
        }
    }
    if not $formula and $p.hot.resident != $p.effective * ($f.key_bytes // 16) { error make {msg: 'resident bytes differ'} }
    let base = ['private' 'revoked' 'tenant' 'epoch' 'stale' 'purge' 'coverage' 'sibling' 'unknown' 'absent_key' 'selection_before_match' 'literal_absence' 'cursor']
    let late = if $row.shape == 'Corrections' or $row.shape == 'Gaps' { ['late_insert' 'empty_changes'] } else { [] }
    let gone = if $row.shape == 'Gaps' { ['delete' 'restore'] } else { [] }
    if $h.controls != ($base | append $late | append $gone) { error make {msg: 'held controls differ'} }
    if $h.transactions != 54 { error make {msg: 'transaction count differs'} }
    if $h.feed != {auxiliary: 0, data: 0, feed: 54, resident: 0} { error make {msg: 'feed read meter differs'} }
    if $h.exact != 14400 { error make {msg: 'exact page answer count differs'} }
    let exact = if $flat { {auxiliary: 14400, data: 14400} } else if $formula { {auxiliary: 0, data: 28800} } else { {auxiliary: 14400, data: 28800} }
    if $h.exact_cost.auxiliary != $exact.auxiliary or $h.exact_cost.data != $exact.data or $h.exact_cost.feed != 0 or $h.exact_cost.resident != 0 {
        error make {msg: 'exact page charge differs'}
    }
    if $formula {
        if $h.range.auxiliary != 0 or $h.range.data != 10080 or $h.range.feed != 0 or $h.range.resident != 0 { error make {msg: 'Formula range charge differs'} }
    } else if $h.range.auxiliary != 10080 or $h.range.feed != 0 or $h.range.resident != 0 {
        error make {msg: 'range directory charge differs'}
    }
    if not $formula and $flat {
        if $h.range.data > $h.range.auxiliary { error make {msg: 'Flat range reads exceed the directory charge'} }
    } else if not $formula and $h.range.data != 10080 { error make {msg: 'non-Flat range reads differ'} }
    if $h.control_io.resident != 0 or $h.pages <= 0 or $h.examined <= 0 { error make {msg: 'control charge or scan counts differ'} }
    if $formula and $h.control_io.auxiliary != 0 { error make {msg: 'Formula controls read a directory'} }
    true
}

export def records [d: path] {
    let physical = (read-json $d 'physical.out')
    let installed = (read-json $d 'installed.out')
    let recovery = (read-json $d 'recovery.out')
    let verified = (read-json $d 'verified-repair.out')
    let repair_raw = (open --raw ($d | path join 'repair.out'))
    let repair = ($repair_raw | from json)
    let repair_copy = (open --raw ($d | path join 'coded/repair.json'))
    if ($repair_copy | str trim) != ($repair_raw | str trim) { error make {msg: 'repair.out and coded/repair.json differ'} }
    let manifest = (open ($d | path join 'coded/manifest.json'))
    let profile = (open ($d | path join 'profile.frozen.json'))

    # Frozen inputs and the admitted grid.
    let frozen = (frozen-files $d 'frozen.sha256')
    let extension = (frozen-files $d 'extension.sha256')
    for item in ($frozen | append $extension) {
        if (file-hash $d $item.file) != $item.hash { error make {msg: $"frozen digest differs for ($item.file)"} }
    }
    let plan_sha = (file-hash $d 'profile.frozen.json')
    let protocol_sha = (file-hash $d 'protocol.frozen.md')
    let cost_sha = (file-hash $d 'cost.frozen.md')
    if $profile.shapes != $SHAPES or $profile.layouts != $LAYOUTS { error make {msg: 'frozen grid differs'} }
    if $profile.keys != 16 or $profile.bands != 4 or $profile.views != 9 or $profile.branches != 3 or $profile.cut != 18 { error make {msg: 'frozen dimensions differ'} }
    if $profile.window_bytes != 4096 or $profile.record_bytes != 5120 or $profile.table_bytes != 352 or $profile.descriptor_bytes != 32 or $profile.positions != 8 { error make {msg: 'frozen record shape differs'} }
    if $profile.event_min != -1 or $profile.event_max != 64 { error make {msg: 'frozen threshold range differs'} }
    for item in [
            [$profile.edge_sha256 'edge.json'] [$profile.price_sha256 'canopy-price.out'] [$profile.schedule_sha256 'schedule.out']
            [$profile.mix_sha256 'mix.json'] [$profile.catalog_sha256 'canopy/catalog.bin'] [$profile.records_sha256 'canopy/records.bin']
        ] {
        if (file-hash $d $item.1) != $item.0 { error make {msg: $"admitted predecessor differs ($item.1)"} }
    }
    for report in [$physical $repair] {
        if $report.plan_sha256 != $plan_sha or $report.protocol_sha256 != $protocol_sha or $report.cost_sha256 != $cost_sha { error make {msg: 'a transcript cites different frozen digests'} }
        if $report.qualification_evidence != false { error make {msg: 'a transcript claims qualification'} }
    }
    if $installed.plan_sha256 != $plan_sha or $installed.qualification_evidence != false { error make {msg: 'the install transcript cites different frozen digests'} }
    if $physical.schema != 'qoredb-select/physical/v1' or $repair.schema != 'qoredb-select/repair/v1' { error make {msg: 'a transcript schema differs'} }
    if $manifest.plan_sha256 != $plan_sha or $manifest.protocol_sha256 != $protocol_sha or $manifest.cost_sha256 != $cost_sha { error make {msg: 'the repair manifest cites different frozen digests'} }

    # Grid: Formula is admitted only where the dense-regular premise holds.
    let expected = ($SHAPES | each {|shape| $LAYOUTS | each {|layout| if $layout == 'Formula' and (regular-violations $shape).total > 0 { null } else { $"($shape)-($layout)" } } } | flatten | where {|x| $x != null } | sort)
    let actual = ($physical.rows | each {|r| $"($r.shape)-($r.layout)" } | sort)
    if $actual != $expected { error make {msg: 'the stored grid differs from the admitted grid'} }
    if ($physical.blocked | length) != 5 { error make {msg: 'blocked Formula count differs'} }
    let dirs = (ls ($d | path join 'history') | get name | each {|p| $p | path basename } | sort)
    if $dirs != $expected { error make {msg: 'the stored case directories differ'} }

    # Canonical feed per shape, then every stored layout against it.
    let magic = (magic)
    let per_shape = ($SHAPES | each {|shape|
            let rows = ($physical.rows | where {|r| $r.shape == $shape })
            let facts = (fixture $shape)
            let feed = (canonical-feed $d $shape $rows.0.layout $facts $magic)
            let feed_sha = (sha (read-bin ($d | path join 'history' $"($shape)-($rows.0.layout)" 'feed.bin')))
            for row in $rows {
                let dir = ($d | path join 'history' $"($shape)-($row.layout)")
                if (sha (read-bin ($dir | path join 'feed.bin'))) != $feed_sha { error make {msg: $"feed differs between layouts ($shape)"} }
            }
            {shape: $shape, facts: $facts, feed: $feed}
        })
    mut verified_rows = 0
    mut total_guards = 0
    mut total_tables = 0
    mut total_index_facts = 0
    let tallies = ($SHAPES | each {|shape| (counts $shape) | insert shape $shape })
    mut body_ids = []
    mut logical_ids = []
    mut history_ids = []
    for shape in $SHAPES {
        let item = ($per_shape | where {|x| $x.shape == $shape } | get 0)
        let rows = ($physical.rows | where {|r| $r.shape == $shape })
        let tally = ($tallies | where {|x| $x.shape == $shape } | get 0)
        mut first = true
        for row in $rows {
            if not ($row.shape in $SHAPES) or not ($row.layout in $LAYOUTS) { error make {msg: 'unknown case name'} }
            let checked = (case $d $shape $row.layout $row $magic $item.feed.wires $item.facts)
            if not (points-checks $row $tally) { error make {msg: 'transcript charges differ'} }
            $verified_rows += 1
            $total_guards += $checked.guards
            $total_tables += $checked.record_tables
            $total_index_facts += $checked.index_facts
            if $first {
                $body_ids = ($body_ids | append {shape: $shape, id: ($row.files.bodies | to nuon)})
                $logical_ids = ($logical_ids | append {shape: $shape, id: $row.points.logical})
                $history_ids = ($history_ids | append {shape: $shape, id: $row.history.answers, pages: $row.history.pages, examined: $row.history.examined})
                $first = false
            } else {
                let b = ($body_ids | where {|x| $x.shape == $shape } | get 0 | get id)
                let l = ($logical_ids | where {|x| $x.shape == $shape } | get 0 | get id)
                let h = ($history_ids | where {|x| $x.shape == $shape } | get 0)
                if ($row.files.bodies | to nuon) != $b { error make {msg: 'layout changed the sealed bodies'} }
                if $row.points.logical != $l { error make {msg: 'layout changed the logical answers'} }
                if $row.history.answers != $h.id or $row.history.pages != $h.pages or $row.history.examined != $h.examined { error make {msg: 'layout changed the replay answers'} }
            }
        }
    }
    if $verified_rows != 19 { error make {msg: 'physical row count differs'} }

    # Blocked Formula witnesses: arithmetic shortcut disagrees with the fixture.
    let blocked_checks = ($physical.blocked | each {|b|
            let w = (witness $b.shape $b.witness)
            let item = ($per_shape | where {|x| $x.shape == $b.shape } | get 0)
            let slot = (($w.actual_position - 1) mod 9)
            let version = ($item.feed.versions | get (($w.actual_band * 9 + $slot) * 16 + $w.key_index))
            if $b.fallback != 'Switch' or not $w.found or not $w.predicted_matches or not $w.required_matches or not $w.disagrees or $version != $b.witness.version {
                error make {msg: $"blocked witness differs ($b.shape)"}
            }
            {shape: $b.shape, band: $w.actual_band, position: $w.actual_position, predicted: $w.predicted, required: $w.required}
        })
    let frontier = (gaps-frontier)
    if not $frontier.ok { error make {msg: 'Gaps delete frontier differs'} }
    let clock_regular = (regular-violations 'Clock')
    if $clock_regular.total != 0 { error make {msg: 'Clock is not dense regular'} }

    # Install, recovery and repair evidence.
    let install = (install-checks $d $installed $recovery $magic)
    let repair_files = (repair-checks $d $repair $verified $manifest $magic)

    {
        ok: true,
        schema: 'qoredb-select/physical-audit/v1',
        frozen: {
            plan: $plan_sha,
            protocol: $protocol_sha,
            cost: $cost_sha,
            hashes: (($frozen | length) + ($extension | length))
        },
        grid: {
            shapes: ($SHAPES | length),
            layouts: ($LAYOUTS | length),
            cases: $verified_rows,
            blocked: ($blocked_checks | select shape band position predicted required)
        },
        physical: {
            rows: $verified_rows,
            guards: $total_guards,
            tables: $total_tables,
            index_facts: $total_index_facts,
            feed_versions: ($per_shape | each {|x| ($x.feed.versions | length)} | math sum),
            effective_answers: ($tallies.effective | math sum),
            live: ($tallies.live | math sum),
            empty: ($tallies.empty | math sum),
            deleted: ($tallies.deleted | math sum),
            different_axes: ($tallies.different_axes | math sum),
            gaps_frontier: {cut11: $frontier.cut11, cut12: $frontier.cut12, cut13: $frontier.cut13, cut14: $frontier.cut14, cut15: $frontier.cut15}
        },
        install: $install,
        repair: $repair_files,
        checks: {
            manifests: (4 * 19),
            anchors: 19,
            feed_positions: 36,
            exact_pages: 14400,
            transactions: 54,
            record_pages: 25,
            stars: 64,
            plan_premise: $clock_regular,
            bodies_per_shape: ($body_ids | length),
            fenced: ($installed.exposures == 0)
        }
    }
}
