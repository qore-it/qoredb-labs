#!/usr/bin/env nu
use std assert

def main [data:path fresh:path --bins:path = 'target/release'] {
    let d = $data | path expand
    let out = $fresh | path expand
    let b = $bins | path expand
    assert (not ($out | path exists))
    mkdir $out
    let bound = ^timeout -k 10s 300s ($b | path join qoredb-goals) release-space --plan ($d | path join span-bound.json) --json | complete
    assert ($bound.exit_code == 3 and $bound.stdout == (open --raw ($d | path join bound.out)))
    let plans = [
        [name cmd dir log];
        [checked capacity-verify timed identities]
        [losses span-fault-verify faults recovered]
    ]
    for item in $plans {
        let expected = open --raw ($d | path join $"($item.log).out")
        let hash = open --raw ($d | path join $"($item.dir).out") | from json | get sha256
        let rerun = ^timeout -k 15s 7600s ($b | path join qoredb-reference) $item.cmd ($d | path join $item.dir) $hash ($out | path join $item.name) | complete
        assert ($rerun.exit_code == 0 and $rerun.stdout == $expected) $rerun.stderr
    }
    let negative = ^timeout -k 20s 12400s nu tools/span-controls.nu $d ($out | path join negative) --bins $b | complete
    assert ($negative.exit_code == 0 and $negative.stdout == (open --raw ($d | path join controls.out))) $negative.stderr
    let study = ^timeout -k 10s 2200s nu tools/span-evidence.nu $d ($out | path join verified) --recorded | complete
    assert ($study.exit_code == 0 and $study.stdout == (open --raw ($d | path join evidence.out))) $study.stderr
    for name in [packet.json service.tsv survival.tsv fleet.json] {
        assert ((open --raw ($out | path join verified $name)) == (open --raw ($d | path join verified $name))) $"changed ($name)"
    }
    $study.stdout | from json | merge {replayed:true} | to json -r
}
