# Independent checks for the Select 024 repair transcript and coded stripe files.
# Symbol files are read only; the returned record carries digests and counts.

use ./select-physical-files.nu [digest]

export def sha [b: binary] { $b | hash sha256 }

export def shape-of [name: string] {
    match $name {
        'data' => {inner: 5056, physical: 5120},
        _ => {inner: 4096, physical: 4160}
    }
}

export def guard [magic: binary, position: int, payload: binary] {
    let head = ([($position | into binary) (($payload | bytes length) | into binary) (0x[00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00])] | bytes collect)
    let tag = (digest $magic 'guard' [$head $payload])
    ([$head ($tag | decode hex)] | bytes collect)
}

export def root-of [label: string, hashes: list<string>] {
    let body = ($hashes | each {|h| ([(64 | into binary) ($h | into binary)] | bytes collect) })
    ([('qoredb-select-024/stripe-root/v1' | into binary) ($label | into binary)] | append $body) | bytes collect | hash sha256
}

export def physical [slot: int] { 400 * ($slot // 20) + ($slot mod 20) }

export def check-symbols [dir: path, manifest: record, report: record, magic: binary] {
    mut installed = 0
    for name in ['aux' 'data'] {
        let shape = (shape-of $name)
        let stamp = ($manifest.stripes | get $name)
        let rows = ($stamp.payload_sha256 | length)
        let cols = ($stamp.payload_sha256 | get 0 | length)
        if $rows != 8 or $cols != 16 { error make {msg: 'manifest stripe shape differs'} }
        mut pay = []
        mut grd = []
        for node in 0..<8 {
            for row in 0..<16 {
                let path = ($dir | path join $name $"zone-($node)" $"symbol-($row)")
                let bytes = (open --raw $path)
                if ($bytes | bytes length) != $shape.physical { error make {msg: $"symbol width differs ($name) ($node)/($row)"} }
                let payload = ($bytes | bytes at 64..<($shape.physical))
                if (sha $payload) != ($stamp.payload_sha256 | get $node | get $row) { error make {msg: $"manifest payload differs ($name) ($node)/($row)"} }
                let want = (guard $magic (($node * 16) + $row) $payload)
                if ($bytes | bytes at 0..<64) != $want { error make {msg: $"symbol guard differs ($name) ($node)/($row)"} }
                if (sha ($bytes | bytes at 0..<64)) != ($stamp.guard_sha256 | get $node | get $row) { error make {msg: $"manifest guard differs ($name) ($node)/($row)"} }
                $pay = ($pay | append (sha $payload))
                $grd = ($grd | append (sha ($bytes | bytes at 0..<64)))
                $installed += 1
            }
        }
        if (root-of 'payload' $pay) != ($report.stripes | get $name | get payload_root_sha256) { error make {msg: $"payload root differs ($name)"} }
        if (root-of 'guard' $grd) != ($report.stripes | get $name | get guard_root_sha256) { error make {msg: $"guard root differs ($name)"} }
    }
    $installed
}

export def manifest-root [manifest: record] {
    let anchor = ($manifest.anchor_sha256 | into binary)
    let head = ([('qoredb-select-024/manifest-root/v1' | into binary) (($anchor | bytes length) | into binary) $anchor] | bytes collect)
    let rest = (['data' 'aux'] | each {|name|
            let s = ($manifest.stripes | get $name)
            let fixed = ([($name | into binary) (($s.inner) | into binary) (($s.origins) | into binary) (($s.padding_slots) | into binary) ($s.padding_sha256 | into binary)] | bytes collect)
            let packets = ($s.payload_sha256 | flatten | each {|h| $h | into binary } | bytes collect)
            [$fixed $packets] | bytes collect
        })
    let all = ([$head] | append $rest | bytes collect)
    (sha $all)
}

export def inputs-checks [d: path, report: record, manifest: record] {
    let src = ($d | path join 'history' 'Corrections-Log')
    let raw = (open --raw ($src | path join 'records.bin'))
    if ($raw | bytes length) != 8192000 { error make {msg: 'repair records size differs'} }
    if (sha $raw) != $report.inputs.records.sha256 { error make {msg: 'repair records digest differs'} }
    if $report.inputs.records.bytes != 8192000 or $report.inputs.records.records != 1600 or $report.inputs.records.verified_guards != 1600 { error make {msg: 'repair record counts differ'} }
    if (sha (open --raw ($src | path join 'index.bin'))) != $report.inputs.index.sha256 { error make {msg: 'repair index digest differs'} }
    if (sha (open --raw ($src | path join 'feed.bin'))) != $report.inputs.feed.sha256 { error make {msg: 'repair feed digest differs'} }
    if (sha (open --raw ($src | path join 'anchor.bin'))) != $report.inputs.anchor.sha256 { error make {msg: 'repair anchor digest differs'} }
    let idx = (open --raw ($src | path join 'index.bin'))
    let fdb = (open --raw ($src | path join 'feed.bin'))
    let ipages = (0..<($report.inputs.index.pages) | each {|p| sha ($idx | bytes at ($p * 4096)..<(($p + 1) * 4096)) })
    let fpages = (0..<($report.inputs.feed.pages) | each {|p| sha ($fdb | bytes at ($p * 4096)..<(($p + 1) * 4096)) })
    if $ipages != $report.inputs.index.page_sha256 or $fpages != $report.inputs.feed.page_sha256 { error make {msg: 'repair page digests differ'} }
    if (($ipages | uniq | length) != ($ipages | length) - $report.inputs.index.duplicate_pages) { error make {msg: 'repair index duplicate count differs'} }
    if (($fpages | uniq | length) != ($fpages | length) - $report.inputs.feed.duplicate_pages) { error make {msg: 'repair feed duplicate count differs'} }
    let selected = (0..79 | each {|slot| physical $slot })
    if $selected != $report.inputs.records.selected { error make {msg: 'repair selected record map differs'} }
    let recs = (0..79 | each {|slot|
            let at = (physical $slot)
            let bytes = ($raw | bytes at ($at * 5120)..<(($at + 1) * 5120))
            {record: (sha $bytes), guard: (sha ($bytes | bytes at 0..<64)), inner: (sha ($bytes | bytes at 64..<5120))}
        })
    if ($recs | get record) != $report.inputs.records.record_sha256 { error make {msg: 'repair selected record digests differ'} }
    if ($recs | get guard) != $report.inputs.records.guard_sha256 { error make {msg: 'repair selected guard digests differ'} }
    if ($recs | get inner) != $report.inputs.records.inner_sha256 { error make {msg: 'repair selected inner digests differ'} }
    if $report.inputs.records.selected_count != 80 or $report.inputs.records.exact_stripes != 20 or $report.inputs.records.stripe_slots != 80 { error make {msg: 'repair stripe geometry differs'} }
    if $report.inputs.plan_records_match != false { error make {msg: 'repair plan record premise differs'} }
    if (sha (open --raw ($d | path join 'canopy/records.bin'))) != $report.inputs.plan_records_sha256 { error make {msg: 'repair plan record digest differs'} }

    # Manifest origins: every coded origin slot is the real record or page.
    let data_origins = ($manifest.stripes.data.origin)
    if ($data_origins | length) != 80 { error make {msg: 'repair data origin count differs'} }
    for o in $data_origins {
        let at = (physical $o.slot)
        if $o.node != ($o.slot // 16) or $o.row != ($o.slot mod 16) or $o.offset != $at * 5120 or $o.source != 'history/Corrections-Log/records.bin' {
            error make {msg: 'repair data origin locator differs'}
        }
        let bytes = ($raw | bytes at ($at * 5120)..<(($at + 1) * 5120))
        if $o.record_sha256 != (sha $bytes) or $o.guard_sha256 != (sha ($bytes | bytes at 0..<64)) or $o.payload_sha256 != (sha ($bytes | bytes at 64..<5120)) {
            error make {msg: 'repair data origin digest differs'}
        }
    }
    let aux_origins = ($manifest.stripes.aux.origin)
    if ($aux_origins | length) != 8 { error make {msg: 'repair auxiliary origin count differs'} }
    for o in $aux_origins {
        let is_index = ($o.slot < 3)
        if $o.node != 0 or $o.row != $o.slot { error make {msg: 'repair auxiliary origin locator differs'} }
        let source = (if $is_index { 'index.bin' } else { 'feed.bin' })
        let offset = (if $is_index { $o.slot * 4096 } else { ($o.slot - 3) * 4096 })
        let page = (if $is_index { $idx | bytes at ($o.slot * 4096)..<(($o.slot + 1) * 4096) } else { $fdb | bytes at (($o.slot - 3) * 4096)..<(($o.slot - 2) * 4096) })
        if $o.source != $source or $o.offset != $offset or $o.payload_sha256 != (sha $page) { error make {msg: 'repair auxiliary origin digest differs'} }
    }
    {records: 1600, selected: 80, index_pages: ($ipages | length), feed_pages: ($fpages | length)}
}

export def rows-checks [report: record] {
    let rows = ($report.rows)
    if ($rows | length) != 56 { error make {msg: 'repair pair matrix is not 56 rows'} }
    let pairs = ($rows | each {|r| $"($r.lost):($r.skip)" } | sort)
    let want = (0..<8 | each {|lost| (0..<8 | each {|skip| if $lost == $skip { null } else { $"($lost):($skip)" } }) } | flatten | where {|x| $x != null } | sort)
    if $pairs != $want { error make {msg: 'repair pair matrix is incomplete'} }
    mut m_direct = 0
    mut m_point = 0
    mut m_node_reads = 0
    mut m_node_recovered = 0
    mut m_fallback_reads = 0
    mut m_fallback_recovered = 0
    mut m_reads = 0
    mut m_bytes = 0
    mut digests = []
    for row in $rows {
        let missing = ([($row.lost < 5) ($row.skip < 5)] | where {|x| $x } | length)
        let degraded = ($missing * 16)
        let direct = (80 - $degraded)
        let reads = ($direct + $degraded * 6 + 96 + 480)
        if $row.reads != 2 * $reads { error make {msg: 'pair read total differs'} }
        if $row.bytes != ($reads * 5120 + $reads * 4160) { error make {msg: 'pair byte total differs'} }
        if $row.direct_symbols != 2 * $direct or $row.degraded_symbols != 2 * $degraded { error make {msg: 'pair symbol split differs'} }
        if $row.degraded_nodes != 2 or $row.symbols_checked != 160 or not $row.absent_zones_refused { error make {msg: 'pair controls differ'} }
        for name in ['aux' 'data'] {
            let s = ($row.stripes | get $name)
            let shape = (shape-of $name)
            if $s.name != $name or $s.inner != $shape.inner or $s.slots != 80 or not $s.verified { error make {msg: 'stripe report shape differs'} }
            if $s.direct_symbols != $direct or $s.point_symbols != $degraded or $s.point_reads != $degraded * 6 { error make {msg: 'stripe point algebra differs'} }
            if $s.node_reads != 96 or $s.node_recovered != 32 or $s.fallback_subsets != 6 or $s.fallback_reads != 480 or $s.fallback_recovered != 96 { error make {msg: 'stripe repair algebra differs'} }
            if $s.reads != $reads or $s.bytes != $reads * $shape.physical { error make {msg: 'stripe read charge differs'} }
            if $s.recovered_sha256 != $s.origin_sha256 { error make {msg: 'stripe recovered bytes differ from the origin'} }
            if $s.origins != (if $name == 'data' { 80 } else { 8 }) { error make {msg: 'stripe origin count differs'} }
        }
        $digests = ($digests | append $row.selection.digest)
        $m_direct += ($row.stripes.data.direct_symbols + $row.stripes.aux.direct_symbols)
        $m_point += ($row.stripes.data.point_symbols + $row.stripes.aux.point_symbols)
        $m_node_reads += ($row.stripes.data.node_reads + $row.stripes.aux.node_reads)
        $m_node_recovered += ($row.stripes.data.node_recovered + $row.stripes.aux.node_recovered)
        $m_fallback_reads += ($row.stripes.data.fallback_reads + $row.stripes.aux.fallback_reads)
        $m_fallback_recovered += ($row.stripes.data.fallback_recovered + $row.stripes.aux.fallback_recovered)
        $m_reads += $row.reads
        $m_bytes += $row.bytes
    }
    if ($digests | uniq | length) != 1 { error make {msg: 'reconstructed selection differs between loss pairs'} }
    let sel = ($rows | get 0 | get selection)
    if $sel.authenticated != 80 or $sel.absent != 118 or $sel.answers != 594 { error make {msg: 'reconstructed selection counts differ'} }
    {
        direct: $m_direct, point: $m_point, node_reads: $m_node_reads, node_recovered: $m_node_recovered,
        fallback_reads: $m_fallback_reads, fallback_recovered: $m_fallback_recovered,
        reads: $m_reads, bytes: $m_bytes, pairs: ($rows | length), selection: $sel
    }
}

export def counts-checks [report: record, sums: record] {
    let stored = (128 * (5120 + 4160))
    let source = (8192000 + 12288 + 20480 + 640)
    let want = {
        pairs: 56,
        expected_pairs: 56,
        symbols_checked: ($sums.pairs * 160),
        direct_symbols: $sums.direct,
        point_symbols: $sums.point,
        point_reads: ($sums.point * 6),
        node_recovered: $sums.node_recovered,
        node_reads: $sums.node_reads,
        fallback_subsets: ($sums.pairs * 2 * 6),
        fallback_recovered: $sums.fallback_recovered,
        fallback_reads: $sums.fallback_reads,
        charged_reads: $sums.reads,
        charged_bytes: $sums.bytes,
        installed_symbols: 256,
        stripe_stored_bytes: $stored,
        install_check_symbols: 256,
        install_check_bytes: $stored,
        source_read_bytes: $source,
        total_read_bytes: ($sums.bytes + $stored + $source),
        data_physical: 5120,
        aux_physical: 4160,
        data_records: 80,
        index_pages: 3,
        feed_pages: 5,
        aux_origins: 8,
        aux_padding_slots: 72,
        data_file_bytes: 8192000,
        index_bytes: 12288,
        feed_bytes: 20480,
        anchor_bytes: 640
    }
    if $report.counts != $want { error make {msg: 'repair counts are not reproduced'} }
    if ($report.equations | get 0 | get failures) != 0 or ($report.equations | get 1 | get failures) != 0 { error make {msg: 'coded equations do not hold'} }
    if ($report.equations | get 0 | get checked) != 3 * 16 * 5056 or ($report.equations | get 1 | get checked) != 3 * 16 * 4096 { error make {msg: 'equation counts differ'} }
    if $report.span.checks != 128 or $report.span.four_helpers_rejected != 128 { error make {msg: 'span floor differs'} }
    if ($report.controls | columns | length) != 23 or ($report.controls | values | any {|v| $v != true }) { error make {msg: 'a repair control is missing or false'} }
    if $report.installed_symbols != 256 { error make {msg: 'installed symbol count differs'} }
    $want
}

export def repair-checks [d: path, report: record, verified: record, manifest: record, magic: binary] {
    let dir = ($d | path join 'coded')
    let entries = ((glob ($dir | path join 'data' '**' 'symbol-*') | length) + (glob ($dir | path join 'aux' '**' 'symbol-*') | length))
    if $entries != 256 { error make {msg: 'coded symbol file count differs'} }
    let installed = (check-symbols $dir $manifest $report $magic)
    if $installed != 256 { error make {msg: 'coded symbol verification is incomplete'} }
    if (manifest-root $manifest) != $manifest.root_sha256 { error make {msg: 'manifest root is not reproduced'} }
    if $report.manifest.root_sha256 != $manifest.root_sha256 { error make {msg: 'report manifest root differs'} }
    let raw = (open --raw ($dir | path join 'manifest.json') | into binary)
    if (sha $raw) != $report.manifest.sha256 or ($raw | bytes length) != $report.manifest.bytes { error make {msg: 'manifest file binding differs'} }
    if $manifest.schema != 'qoredb-select/repair-manifest/v1' { error make {msg: 'manifest schema differs'} }
    if $manifest.anchor_sha256 != $report.inputs.anchor.sha256 { error make {msg: 'manifest anchor differs from the fixture anchor'} }
    for name in ['aux' 'data'] {
        let s = ($manifest.stripes | get $name)
        let shape = (shape-of $name)
        if $s.inner != $shape.inner or $s.physical != $shape.physical or $s.stored_bytes != 128 * $shape.physical { error make {msg: 'manifest stripe width differs'} }
        if $s.origins != (if $name == 'data' { 80 } else { 8 }) or $s.padding_slots != (80 - $s.origins) { error make {msg: 'manifest origin split differs'} }
    }
    let fixture = (inputs-checks $d $report $manifest)
    let sums = (rows-checks $report)
    let counts = (counts-checks $report $sums)
    if $verified.schema != 'qoredb-select/repair/verify/v1' or $verified.ok != true { error make {msg: 'verified-repair header differs'} }
    let want = {
        stripes: 2,
        installed_symbols: 256,
        pairs: 56,
        symbols_checked: $counts.symbols_checked,
        charged_reads: $counts.charged_reads,
        charged_bytes: $counts.charged_bytes,
        stripe_stored_bytes: $counts.stripe_stored_bytes,
        data_records: $counts.data_records,
        aux_origins: $counts.aux_origins,
        index_pages: $counts.index_pages
    }
    if $verified.counts != $want { error make {msg: 'verified-repair counts differ'} }
    {symbols: $installed, rows: $sums.pairs, counts: $counts, selection: $sums.selection, inputs: $fixture, manifest: $manifest.root_sha256}
}
