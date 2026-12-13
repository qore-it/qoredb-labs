# Charge the missing-zone rebuild and continued growth on the same clocks.
use std assert

def ceil-div [a:int b:int] { ($a // $b) + (if $a mod $b == 0 {0} else {1}) }

export def charge [row:record pb:int] {
    let w = $row.work
    let c = $row.case
    assert ($pb in [2 10] and $w.useful == 1_000_000)
    assert ($w.useful == $c.small * 500 + $c.bulk * 100_000)
    assert ($w.discarded == $c.small * 250)
    assert ($w.metadata == 128 * ($c.small + $c.bulk) + 32 * ($c.small // 2 + $c.bulk) + (if $c.private {32 * $c.small} else {0}))
    let history = ($w.useful + $w.metadata) * $pb * 1_000_000_000
    let growth = ($w.useful + $w.metadata) * 100
    let audit = (ceil-div (4 * $history) (30 * 86400))
    let relocation = (ceil-div $history 86400000)
    let unit = 500_000_000
    let zone = (ceil-div $history (7 * 86400))
    let rebuild = ([$zone $unit] | math max)
    let first = 64 * 100 * ($c.small + $c.bulk)
    let guarded = if $c.hot {4096 * 100 * ($c.small // 4)} else {0}
    let base = $audit + $relocation + 200_000_000 + $first + $guarded + 6 * $growth
    let read = $base + $rebuild + 200 * ($w.spill + $w.stage)
    let write = 4 * $growth + $relocation + $rebuild + 200 * ($w.spill + $w.discarded)
    let peak = ([$read $write] | math max)
    let local = $peak - $rebuild + $unit
    let primary = $row.merge.step_ns? | default (-1)
    let step = $primary >= 32000
    let fixed = $peak <= 8_000_000_000
    let elastic = $peak <= $pb * 4_000_000_000
    let total = $read + $write
    {
        id:$row.id pb:$pb history_bytes:$history growth:$growth
        audit_bps:$audit move_bps:$relocation catchup_bps:(4 * $growth) repair_bps:$rebuild
        first_bps:$first hot_bps:$guarded reads_bps:$read writes_bps:$write
        read_provision:(ceil-div (5 * $read) 4) write_provision:(ceil-div (5 * $write) 4)
        unit_provision:(ceil-div (5 * $local) 4) shared_provision:(ceil-div (5 * $total) 4)
        stage_provision:(125 * $w.stage)
        critical_provision:(125 * ($w.offered_bytes - $w.stage))
        fixed:$fixed elastic:$elastic unit_fixed:($local <= 8_000_000_000)
        unit_elastic:($local <= $pb * 4_000_000_000)
        probe:$step joint_fixed:($step and $fixed) joint_elastic:($step and $elastic)
        joint_shared:($step and $total <= $pb * 4_000_000_000)
    }
}

export def anchor [path:path profile:record] {
    let data = (open --raw $path)
    let sha = ($data | hash sha256)
    assert ($sha == $profile.roots_sha256 and $sha == (open docs/research/roots-016.json).evidence_sha256)
    let cases = ($data | lines | each {|l| $l | from json} | where {|r| $r.cell? != null and $r.audit? != null})
    assert (($cases|length) == 32)
    let prices = ($cases | each {|r|
        let pub = $r.worker.publication
        let index = $pub.threshold - 1
        let durations = ($pub.waves | each {|w| $w.work | get durable_ns | sort | get $index})
        {arm:$r.cell.mode ns:(($durations | math sum) // ($durations | length)) first:($r.first_us * 1000)}
    })
    assert (($prices | get first | math min) == $profile.first_read_ns)
    {
        sha256:$sha
        ns:($prices | group-by arm | transpose name data | each {|group|
            {arm:$group.name floor_ns:($group.data | get ns | math min)}
        })
    }
}
