#!/usr/bin/env nu
use std assert

def prior [file:path] {
    let note = (open docs/research/closure-014.json)
    let raw = (open --raw $file)
    assert (($raw | hash sha256) == $note.evidence_sha256)
    let rows = ($raw | lines | each {|l| $l | from json})
    assert (($rows | length) == 16)
    let vote = ($rows | each {|r|
        assert (($r.calls | length) == 16 and ($r.traffic.voting | length) == 3)
        $r.traffic.voting | math max
    } | math min)
    {sha256:$note.evidence_sha256 vote_total_us:$vote groups:16 whole_us:(($vote + 15) // 16)}
}

def scale [layout, useful, pb] {
    # Hypothetical bytes, not a measurement of a retained store.
    let positions = $pb * 1_000_000_000_000_000 // $useful
    let groups = ($positions + $layout.guaranteed - 1) // $layout.guaranteed
    let history = $positions * ($useful + 64 + 8)
    let marks = $groups * $layout.marks * 64
    let physical = 4 * $history + $marks
    let audit = $physical / (30 * 86400)
    let growth = 100_000_000 * ($useful + 72) / $useful
    let copy = 450_000_000_000 / 900
    let other = $history / (1000 * 86400) + 200_000_000 + 4 * $growth + $copy
    {
        pb:$pb history_bytes:$history witness_bytes:$marks physical_bytes:$physical
        audit_gbs:($audit / 1e9) read_gbs:(($audit + $other) / 1e9)
        fixed_fit:(($audit + $other) <= 8e9) elastic_fit:(($audit + $other) <= $pb * 4e9)
    }
}

def price [layout, useful, cycles] {
    let step = 0.8 * 1e6 * $useful / 100_000_000
    let width = $layout.guaranteed
    let available = $step * $width
    let waves = 100_000_000 / ($useful * $width)
    let prep = 3 * ($useful + 72) * $width
    let thresholds = ($cycles | each {|us|
        let need = ($us / $step | math ceil | into int)
        {
            us:$us need:$need before_loss:($layout.healthy >= $need)
            after_loss:($width >= $need) count_only:($layout.count_guaranteed >= $need)
            twice:(2 * $us <= $available) no_prebuilt:($need <= 8 and $width >= $need)
        }
    })
    let slack = $available - 200
    {
        name:$layout.name useful:$useful intervals:$thresholds max_cycle_us:$available
        extra_us:$slack witness_marks_s:($waves * $layout.marks)
        witness_bytes_s:($waves * $layout.marks * 64)
        ready_bytes_s:($prep * $waves) ready_wave_bytes:$prep
        serial_prep_min_gbs:(if $slack > 0 {$prep / $slack / 1000} else {null})
        scale:([2 10] | each {|pb| scale $layout $useful $pb})
    }
}

def main [plan:path, report:path, previous:path] {
    let p = (open $plan)
    let r = (open --raw $report | from json)
    assert ($r.plan_sha256 == (open --raw $plan | hash sha256))
    assert (not $r.qualification_evidence)
    assert ($p.payload_bytes_per_second == 100_000_000 and $p.useful_bytes_per_position == 1000)
    assert ($p.reserve_percent == 20 and $p.recovery_positions == 8 and $p.cycle_us == 200)
    let old = (prior $previous)
    let cycles = [32 64 128 200 256 500 $old.whole_us]
    let costs = ([1000 500] | each {|size|
        $r.layouts | each {|l| price $l $size $cycles}
    } | flatten)
    let opportunity = ($r.layouts | each {|l|
        # Losing the first member of a shortest chain leaves a certificate
        # of the ceiling for *any* policy under this fault profile.
        let ceiling = (($l.chain | length) - 1) * $p.recovery_positions
        let achieved = ($l.losses | each {|m| $l.release | get ((($l.release | length) - 1) bit-xor $m)} | math min)
        assert ($ceiling == $achieved and $achieved == $l.guaranteed)
        {name:$l.name over_count:($ceiling - $l.count_guaranteed) over_exact:($ceiling - $achieved)}
    })
    print ({
        schema:"qoredb-origin/planning/v1" qualification_evidence:false
        plan_sha256:$r.plan_sha256 previous:$old oracle:$opportunity rows:$costs
    } | to json -r)
}
