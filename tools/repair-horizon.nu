#!/usr/bin/env nu
# Planning only: what would additional independent failure domains have to buy?
use std assert

def ceil-div [v:int d:int] { ($v + $d - 1) // $d }

def main [mix:path] {
    let raw = open --raw $mix
    assert (($raw | hash sha256) == (open docs/research/repair-plan.json).mix_sha256)
    let costs = $raw | from json | get costs
    let cases = ([2 10] | each {|pb|
        let prior = $costs | where pb == $pb
        4..12 | each {|n|
            let d = $n - 2
            2..$d | each {|k|
                let paths = $prior | each {|p|
                    let hot = $p.growth * 86400
                    let cold = $p.history_bytes - $hot
                    let share = ceil-div $cold $k
                    let tail = $p.reads_bps + $p.writes_bps - $p.audit_bps - 2 * $p.repair_bps + $p.growth
                    let archive = $n * (ceil-div $p.growth $k)
                    let audit = ceil-div (4 * $hot + $n * $share) 2592000
                    let target = ceil-div ($hot + $share) 604800
                    let helper = ceil-div $cold (604800 * $k * ($d - $k + 1))
                    let traffic = $d * $helper + (ceil-div $hot 604800)
                    {id:$p.id bps:($tail + $archive + $audit + $target + $traffic) helper:$helper target:$target}
                }
                let worst = $paths | sort-by bps --reverse | get 0
                {
                    pb:$pb n:$n k:$k helpers:$d max_bps:$worst.bps worst_id:$worst.id
                    max_cold_link:$worst.helper min_target:($paths | get target | math min)
                    not_excluded:($paths | where {|x| $x.bps <= $pb * 4000000000 and $x.target >= 500000000} | length)
                }
            }
        } | flatten
    } | flatten)
    assert (($cases | length) == 90)
    {planning_only:true qualification_evidence:false mix_sha256:($raw | hash sha256) cases:$cases} | to json -r
}
