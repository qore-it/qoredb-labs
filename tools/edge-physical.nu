use std assert

def stage [dir:path name:string] {open --raw ($dir | path join $"($name).out") | from json}

def proof [dir:path r:record] {
    assert ($r.reads == 450 and $r.data_read_bytes == 450 * $r.width and $r.data_bytes == $r.records * $r.width)
    assert ($r.catalog_bytes == 576 and ($r.views | length) == 9)
    let path = $dir | path join physical $r.name
    for item in ($r.manifest | transpose file hash) {
        let p = $path | path join $item.file
        assert ((open --raw $p | hash sha256) == $item.hash)
    }
    let cold = $r.views | enumerate | each {|e|
        let v = $e.item
        assert ($v.view == $e.index and ($v.page_counts | length) == 25)
        assert (($v.page_counts | math sum) + $v.cross == $v.all_matches)
        let count = (($v.index_start mod 4096) + $v.index_len + 4095) // 4096
        assert ($count == $v.cold_records)
        if $r.family == 'Private' and $v.view > 0 and $v.cohort != ($r.views | get ($e.index - 1)).cohort {
            assert ($v.index_start mod 4096 == 0)
        }
        $count
    }
    assert (($cold | math sum) * 25 == $r.cold_route_reads and $r.cold_route_bytes == 4160 * $r.cold_route_reads)
    assert ($r.empty_pages == ($r.views.page_counts | flatten | where {|n|$n == 0} | length))
    assert (($r.views.cross | math sum) == $r.crossings)
    let child = $r.views | skip 1
    {family:$r.family kind:$r.kind width:$r.width records:$r.records directory:$r.locator_records
        ticket_bytes:($r.views.index_len | math sum) child_locator_reads:($child.cold_records | math sum)
        pages:$r.reads negative:$r.empty_pages crossings:$r.crossings}
}

def pairs [r:record] {
    assert ($r.controls | values | all {|v|$v == true})
    assert (($r.rows | length) == 56 and ($r.rows | select lost skip | uniq | length) == 56)
    for pair in $r.rows {
        assert ($pair.lost != $pair.skip and $pair.restored and $pair.served_sha256 == $r.pages.stream_sha256)
        let missing = 16 * ([$pair.lost $pair.skip] | where {|n|$n < 5} | length)
        let reads = 80 + 5 * $missing + 48 + 6 * 80
        assert ($pair.reads == 2 * $reads and $pair.bytes == $reads * (4608 + 4160))
        for stripe in [$pair.stripes.bundle $pair.stripes.directory] {
            assert ($stripe.direct_reads == 80 - $missing and $stripe.point_reads == 6 * $missing)
            assert ($stripe.repair_reads == 48 and $stripe.fallback_reads == 480 and $stripe.reads == $reads)
            assert ($stripe.bytes == $reads * (64 + $stripe.inner))
            for node in [$pair.lost $pair.skip] {assert ($stripe.helper_rows | get $node | is-empty)}
        }
    }
    assert ($r.counts.charged_reads == ($r.rows.reads | math sum) and $r.counts.charged_bytes == ($r.rows.bytes | math sum))
    assert ($r.counts.degraded_page_answers == 56 * 225 and $r.pages.authorized_ok == 225)
    assert ($r.pages.wrong_page_refused == 5400 and $r.pages.revoked_calls == 5625)
    assert ($r.span_floor.four_helpers_rejected == 128 and ($r.ambiguity | length) == 12)
    for w in $r.ambiguity {
        assert ($w.second_is_codeword and $w.surviving_bytes_equal and $w.kernel_dim == 16)
        assert ($w.second_sha256 != $w.canonical_sha256 and $w.differing_lost_packets > 0)
    }
    let i = $r.interruption
    assert ($i.first_signal == 9 and $i.boundary.installed_rows == 5 and $i.restored)
    assert ($i.incomplete_install_rejected and $i.wrong_generation_rejected and $i.corrupt_pending_rejected)
    assert ($i.fence.current_denied and $i.fence.snapshot_expired and $i.fence.blocked == 144)
    assert ($i.fence.installed_exposures == 0 and $i.decode_reads == 96 and $i.decode_bytes == 96 * 4608)
    {counts:$r.counts controls:$r.controls interruption:($i | reject digests) pages:$r.pages
        paired:($r.ambiguity | length) equations:$r.equations}
}

export def records [data:path] {
    let io = stage $data physical
    let repair = stage $data repair
    let d = stage $data direct
    let height = stage $data canopy
    assert (($io.rows | length) == 72 and ($io.rows.name | uniq | length) == 72)
    let details = $io.rows | each {|r|proof $data $r}
    for f in ($io.rows | group-by family --to-table) {
        assert (($f.items | length) == 12)
        for r in $f.items {
            assert ($r.views.body_sha256 == $f.items.0.views.body_sha256)
            assert ($r.views.page_counts == $f.items.0.views.page_counts)
        }
    }
    assert (($d.rows | length) == 48 and ($d.rows.placement | uniq | length) == 48)
    for r in $d.rows {
        let original = $io.rows | where name == $r.placement | get 0
        assert ($r.results == $original.views.body_sha256 and $r.queries == 225 and $r.changed_grant == 900 and $r.corrupt == 1350)
        assert ($r.record_bytes == 225 * $original.width and $r.catalog_bytes == 225 * 4096)
        let bytes = open --raw ($data | path join direct $"($r.placement).bin") | into binary
        if $original.family == 'Private' {
            assert (($bytes | bytes length) == 8192)
            let empty = 0..4095 | each {0x[00]} | bytes collect
            assert (($bytes | bytes at 320..<4096) == ($empty | bytes at 320..<4096))
            assert (($bytes | bytes at 4096..<4416) == ($empty | bytes at 0..<320))
        } else {assert (($bytes | bytes length) == 4096)}
    }
    assert (($d.pairs | length) == 56 and ($d.pairs | select lost skip | uniq | length) == 56)
    for p in $d.pairs {
        let n = [$p.lost $p.skip]
        let lost = (if 0 in $n {16} else {0}) + (if 1 in $n {9} else {0})
        assert ($p.answers == 225 and $p.data_reads == 25 + 5 * $lost)
        assert ($p.index_reads == (if 0 in $n {6} else {1}))
        assert ($p.bytes == 4608 * $p.data_reads + 4160 * $p.index_reads)
    }
    assert ($height.stars == 64 and $height.queries == 14400 and $height.file_bytes == 64 * 25 * 5120)
    assert ($height.read_bytes == $height.queries * 5120 and $height.catalog_bytes == 64 and $height.rejected == 43202)
    {physical:($io.rows | select reads cold_route_reads data_read_bytes cold_route_bytes | math sum)
        cases:$details controls:$io.controls repair:(pairs $repair) canopy:$height
        direct:{rows:($d.rows | length) queries:($d.rows.queries | math sum)
            bytes:($d.rows.record_bytes | math sum) cold:($d.rows.catalog_bytes | math sum)
            grants:($d.rows.changed_grant | math sum) corrupt:($d.rows.corrupt | math sum)
            pairs:($d.pairs | select answers data_reads index_reads bytes | math sum)}}
}
