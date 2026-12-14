#!/usr/bin/env nu
use std assert

def check [cmd:list<string> code:int] {
    let result = ^timeout -k 10s 180s ...$cmd | complete
    assert ($result.exit_code == $code and not ($result.stderr | str contains 'panicked')) $"exit ($result.exit_code): ($result.stderr)"
    $result.stdout
}

def altered [raw:list t:record] {
    let row = $raw | get $t.row | from json
    let key = $t.field | split row '.' | each {|v|if $v =~ '^\d+$' {$v | into int} else {$v}} | into cell-path
    assert (($row | get $key) != $t.bad)
    let value = $row | update $key $t.bad | to json -r
    $raw | update $t.row $value | str join (char newline)
}

def main [data:path fresh:path --bins:path = 'target/release'] {
    let d = $data | path expand
    let dest = $fresh | path expand
    let b = $bins | path expand
    assert (not ($dest | path exists))
    mkdir $dest
    let plan = $d | path join frontier-plan.json
    let costs = $d | path join resources.jsonl
    let timing = $d | path join clocks.out
    let raw = open --raw $costs | lines
    let trial = $dest | path join changed.jsonl
    let tests = [
        [label row field bad];
        [unit 0 card.flow.positions 52966]
        [trusted_copy 0 raw_floor 0]
        [forgotten_replay 1 bill.shared_read 0]
        [free_terms 1 card.indexed 0]
        [fallback 1 cold.4.search 0]
        [credit 1 cached.1.min_ppm 0]
        [subscription 2 bill.pool 1]
        [calendar 2 scenario.pb 100]
        [cached_map 3 card.misses 0]
        [invented_headroom 4 cold.2.max_qps 1]
        [rotation 5 card.rotate_read 1]
        [lost_site 6 bill.ingress 1]
        [unpaid_replica 7 card.share_bytes 0]
        [surprise 7 cold.2.covered 56]
        [hidden_link 8 limits.slow 1]
        [lost_writes 42 bill.target 1]
    ]
    let audit = [($b | path join frontier-audit) $plan $trial]
    for t in $tests {
        altered $raw $t | save --raw -f $trial
        let result = check $audit 3 | from json
        assert (not $result.ok and ($result.issues | length) > 0)
    }
    let join = [($b | path join frontier-join) $plan $costs]
    let cases = [
        [label row field bad];
        [wrong_cap 0 result.fixed.0 1000]
        [choice 1 result.best 51]
        [mask 2 result.by_design.3 'ffffffffffffffff']
        [wrong_hardware 3 result.hardware.4.1 90]
        [gate 4 result.ceilings.0.0 987654]
        [double_count 5 result.free.1 200]
    ]
    let all = open --raw ($d | path join combinations.jsonl) | lines
    for t in $cases {
        altered $all $t | save --raw -f $trial
        check [($b | path join frontier-intersection) $plan $costs $timing $trial] 1 | ignore
    }
    let clocks = open --raw $timing | from json
    let bad = $dest | path join claims.json
    for mutated in [
        ($clocks | update qualification_evidence true)
        ($clocks | update plan_sha256 wrong)
        ($clocks | update rows.0.id 6)
        ($clocks | update rows.0.private true)
        ($clocks | update rows.0.probe false)
    ] {
        $mutated | to json -r | save --raw -f $bad
        check ($join ++ [$bad ($dest | path join rejected)]) 1 | ignore
    }
    let goals = $b | path join qoredb-goals
    check [$goals frontier-space --plan $plan --out $trial --json] 1 | ignore
    let profile = open $plan
    for invalid in [
        ($profile | update width 9)
        ($profile | update qualification_evidence true)
        ($profile | update reserve_pct 0)
        ($profile | update sizes_pb [2 2])
        ($profile | update workload.bytes 0)
        ($profile | insert shared_grant true)
    ] {
        $invalid | to json -r | save --raw -f $bad
        check [$goals frontier-space --plan $bad --json] 1 | ignore
    }
    {schema:'qoredb-frontier/controls/v1' charges:$tests.label joint:$cases.label
        schedule:5 profile:6 reused_output:1 rejected:(12 + ($cases | length) + ($tests | length))} | to json -r
}
