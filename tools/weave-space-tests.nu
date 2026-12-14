#!/usr/bin/env nu
use std assert

def invoke [bin:path dir:path request:record code:int] {
    let file = $dir | path join plan.json
    let raw = $request | to json -r
    $raw | save --raw -f $file
    let v = ^timeout -k 5s 25s $bin weave-space --plan $file --json | complete
    assert ($v.exit_code == $code and not ($v.stderr | str contains 'panicked')) $v.stderr
    if $code == 1 {return true}
    let out = $v.stdout | from json
    assert ($out.task == $request.task and $out.plan_sha256 == ($raw | hash sha256))
    assert ($out.schema == 'qoredb-goals/weave-space-report/v1' and not $out.qualification_evidence)
    assert ($out.fits == ($code == 0) and $out.positions == ($out.marks.position | sort))
    $out
}

def main [scratch:path --bins:path = 'target/release'] {
    assert (not ($scratch | path exists))
    mkdir $scratch
    let bin = $bins | path expand | path join qoredb-goals
    let text = open --raw docs/research/weave-space.md
    let input = $text | split row '```' | get 1 | str replace 'json' '' | from json
    let demo = invoke $bin $scratch $input 0
    assert ($demo.marks.position == [1 3 2 4] and $demo.marks.introduced_at == [1 3 3 4] and $demo.restored == 1)
    let low = invoke $bin $scratch ($input | update budget 3) 3
    assert ($low.marks == $demo.marks)
    let pair = [20 30] | each {|s|
        let before = invoke $bin $scratch ($input | update clocks [10 $s]) 0
        let after = invoke $bin $scratch ($input | update clocks [10 $s 15]) 0
        {before:$before.marks after:$after.marks}
    }
    assert ($pair.0.before == $pair.1.before and $pair.0.after.2.time == 20 and $pair.1.after.2.time == 30)
    let good = [
        [name clocks band marks restored];
        [single [9] 1 1 0]
        [constant [9 9 9 9 9 9 9 9 9] 4 3 0]
        [ascending [0 1 2 3 4 5] 2 3 0]
        [descending [6 5 4 3 2 1] 2 6 0]
        [interleaved [1 4 2 5 3 6] 2 6 1]
        [extremes [-9223372036854775808 9223372036854775807 0] 2 3 1]
    ]
    for g in $good {
        let plan = $input | update clocks $g.clocks | update band $g.band | update budget $g.marks
        let got = invoke $bin $scratch $plan 0
        assert (($got.positions | length) == $g.marks and $got.restored == $g.restored) $g.name
    }
    let wrong = [
        ($input | update clocks [])
        ($input | update band 0)
        ($input | update band 65536)
        ($input | update clocks (1..65536 | each {|x|$x}))
        ($input | update task.task '')
        ($input | update task.failure_family '../')
        ($input | update schema 'other')
        ($input | insert answer 2)
        ($input | update budget (-1))
    ]
    for req in $wrong {invoke $bin $scratch $req 1 | ignore}
    {schema:'qoredb-weave/cli/v1' valid:($good.name | append [example budget]) rejected:($wrong | length)
        demo:$demo.marks successor:$pair ok:true} | to json -r
}
