use std assert

def hash [x] {$x | to json -r | hash sha256}

def check-groups [groups:record] {
    let ordered = (0..3 | each {|lost| 0..3 | where {|i| $i != $lost} | each {|skip| $lost * 4 + $skip} } | flatten)
    for name in [pair4 triple4] {
        let rows = $groups | get $name
        let k = if $name == pair4 {40} else {30}
        assert (($rows | each {|r| $r.lost * 4 + $r.skip}) == $ordered)
        for r in $rows {
            assert ($r.restored and $r.lanes == 2 and $r.bytes == 2 * $k * 4096)
            assert (($r.reads | sort) == [0 0 $k $k] and ($r.reads | get $r.lost) == 0 and ($r.reads | get $r.skip) == 0)
            if $name == pair4 {
                assert ($r.data_zones and $r.equations_checked == 327680 and ($r.packet_sha256 | length) == 40)
            } else {
                assert ($r.stored_packets == 240 and $r.reads_total == 60)
            }
        }
        for g in ($rows | group-by lost --to-table) {
            assert (($g.items | get sha256 | uniq | length) == 1)
        }
    }
    assert (($groups.ambiguity | length) == 24)
    for layout in [Scalar8 Array8] {
        let rows = $groups.ambiguity | where layout == $layout
        assert (($rows | each {|r| $r.lost_group * 4 + $r.skip_group}) == $ordered)
        for r in $rows {
            let lo = $r.lost_group * 2
            let hi = $r.skip_group * 2
            assert ($r.nodes == [$lo ($lo + 1) $hi ($hi + 1)])
            assert ($r.rank == 48 and $r.kernel_dim == 16 and $r.witness_weight > 0)
            assert ($r.witness_weight == $r.differing_lost_packets and $r.canonical_sha256 != $r.second_sha256)
            assert ($r.second_is_codeword and $r.surviving_bytes_equal and $r.codeword_spot_checks == 96)
        }
    }
}

def check-interruption [r:record expected:list<string>] {
    let i = $r.interruption
    if $r.lost != 0 or $r.skip != 1 {assert ($i == null); return}
    assert ([$i.first_signal $i.second_signal $i.prefix_after_first $i.prefix_after_second] == [9 15 5 7])
    assert ($i.restored and $i.rejected_pending and $i.rejected_installed)
    assert ($i.installed_digests == $expected and $i.install_sha256 == (hash $expected))
    assert ($i.done.packets == $expected and $i.done.rows == 16)
    let n = $r.repair_packets
    assert ($i.done.reads_per_phase == [$n $n $n])
}

export def verify-recovery [f:record] {
    assert ($f.controls.clobber_refused and $f.layouts == [Scalar8 Array8])
    let total = $f.counts
    assert ($total.pair_rows == 112 and $total.point_requests == 8960 and $total.raw_reads == 26208)
    assert ($total.raw_bytes == $total.raw_reads * 4096 and $total.setup_packets == 112 * 128)
    assert ($total.five_node_sets == 112 and ($f.five_node_sets | length) == 112)
    assert ($total.group_pairs == 12 and $total.interrupted_cases == 2)
    let c = $f.canonical.packet_sha256
    assert (($c.Array8 | slice 0..4) == ($c.Scalar8 | slice 0..4))
    assert (($f.equation_checks | get layout) == $f.layouts)
    for e in $f.equation_checks {
        let name = $e.layout
        assert ($e.checks.offsets == 4096 and $e.checks.equations_checked == 196608 and $e.checks.failures == 0)
        assert (not $e.helper_floor.four_zones_determine and $e.helper_floor.five_zones_determine)
        let digests = $c | get $name
        assert (($digests | length) == 8 and ($digests | all {|v| ($v | length) == 16}))
        let manifest = hash {layout:$name digests:$digests}
        let points = $digests | slice 0..4 | flatten | str join | hash sha256
        let bases = $f.five_node_sets | where layout == $name
        let keep = ($bases | each {|b|
            assert (($b.keep | length) == 5 and ($b.missing | length) == 3)
            assert (($b.keep | append $b.missing | sort) == (0..7 | each {|i|$i}))
            assert ($b.reads == 80 and $b.packets == 48)
            assert ($b.digests == ($b.missing | each {|i| $digests | get $i} | flatten))
            $b.keep | sort | str join ","
        })
        assert (($keep | uniq | length) == 56)
        let rows = $f.rows | where layout == $name
        for r in $rows {
            let lost = $digests | get $r.lost
            assert ($r.manifest_sha256 == $manifest and $r.lost_packet_sha256 == $lost.0)
            assert ($r.repair_sha256 == ($f.canonical | get $name | get $r.lost))
            assert ($r.point_answers_sha256 == $points and $r.points_sha256 == (hash $r.points))
            assert ($r.removal and $r.withholding and $r.restored and $r.setup_packets == 128)
            assert ($r.controls == {corrupt_rejected:true manifest_rejected:true misplaced_rejected:true missing_rejected:true})
            assert ($r.five_zone_below_scheme == 0 and $r.five_zone_floor >= ($r.points | math max))
            assert ($r.point_packets == ($r.points | math sum) and $r.repair_packets == ($r.reads | math sum))
            assert ($r.point_bytes == 4096 * $r.point_packets and $r.repair_bytes == 4096 * $r.repair_packets)
            assert ($r.total_bytes == $r.point_bytes + $r.repair_bytes and $r.total_packets * 4096 == $r.total_bytes)
            let h = $r.scheme.helpers
            assert (($h | uniq | length) == ($h | length) and ($h | length) == ($r.scheme.rows | length))
            let need = (0..15 | where {|p| $name == Scalar8 or (($p bit-shr ($r.lost // 2)) bit-and 1) == ($r.lost mod 2)})
            assert ($r.scheme.rows | all {|rows| $rows == $need})
            assert (($r.reads | enumerate | where item > 0 | get index) == $h)
            check-interruption $r $lost
        }
    }
    assert ($f.interruptions == ($f.rows | where interruption != null | get interruption))
    check-groups $f.groups
    $total
}
