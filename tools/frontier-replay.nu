#!/usr/bin/env nu
use std assert

def replay [cmd:list<string> expected:path] {
    let r = ^timeout -k 15s 4900s ...$cmd | complete
    assert ($r.exit_code == 0) $r.stderr
    assert ($r.stdout == (open --raw $expected)) $"changed result ($expected)"
}

def digest [file:path] {open --raw $file | hash sha256}

def main [data:path fresh:path --bins:path = 'target/release'] {
    let d = $data | path expand
    let out = $fresh | path expand
    let b = $bins | path expand
    assert (not ($out | path exists))
    mkdir $out
    let plan = $d | path join frontier-plan.json
    for item in [[name input proof];[resources frontier-plan.json audit] [scoped scoped.json audit-scoped]] {
        let spec = $d | path join $item.input
        let rows = $out | path join $"($item.name).jsonl"
        replay [($b | path join qoredb-goals) frontier-space --plan $spec --out $rows --json] ($d | path join $"($item.name).out")
        assert ((digest $rows) == (digest ($d | path join $"($item.name).jsonl")))
        replay [($b | path join frontier-audit) $spec $rows] ($d | path join $"($item.proof).out")
    }
    let clocks = $out | path join clock-proof
    replay [($b | path join frontier-clocks) $plan $clocks] ($d | path join clocks.out)
    let diff = ^timeout -k 10s 450s diff -qr ($d | path join clock-proof) $clocks | complete
    assert ($diff.exit_code == 0) $diff.stdout
    replay [($b | path join topology-access) ($out | path join access)] ($d | path join access.out)
    let access = ^timeout -k 10s 180s diff -qr ($d | path join access) ($out | path join access) | complete
    assert ($access.exit_code == 0) $access.stdout
    let inputs = [$plan ($out | path join resources.jsonl) ($d | path join clocks.out) ($out | path join combinations.jsonl)]
    replay [($b | path join frontier-join) ...$inputs] ($d | path join join.out)
    replay [($b | path join frontier-intersection) ...$inputs] ($d | path join intersection.out)
    replay [($b | path join frontier-terms) $plan ($d | path join history.json)] ($d | path join candidates.out)
    let tests = ^timeout -k 15s 6850s nu tools/frontier-controls.nu $d ($out | path join negative) --bins $b | complete
    assert ($tests.exit_code == 0 and $tests.stdout == (open --raw ($d | path join controls.out))) $tests.stderr
    let verified = $out | path join verified
    let r = ^timeout -k 15s 4600s nu tools/frontier-evidence.nu $d $verified --recorded | complete
    assert ($r.exit_code == 0 and $r.stdout == (open --raw ($d | path join evidence.out))) $r.stderr
    for file in [packet.json outcomes.tsv rules.tsv notice.tsv scope-changes.json] {
        assert ((digest ($verified | path join $file)) == (digest ($d | path join verified $file))) $"changed ($file)"
    }
    $r.stdout | from json | merge {replayed:true} | to json -r
}
