#!/usr/bin/env nu
use std assert

def main [data:path fresh:path --bins:path = 'target/release'] {
    let d = $data | path expand
    let out = $fresh | path expand
    let b = $bins | path expand
    assert (not ($out | path exists)) 'a fresh replay destination is required'
    mkdir $out
    let cases = ^timeout -k 20s 14900s nu tools/capacity-controls.nu ($d | path join crossed) ($out | path join negative) --bins $b | complete
    assert ($cases.exit_code == 0) $cases.stderr
    assert ($cases.stdout == (open --raw ($d | path join controls.out)))
    let prices = ^timeout -k 10s 600s nu tools/capacity-fleet-tests.nu $d | complete
    assert ($prices.exit_code == 0) $prices.stderr
    assert ($prices.stdout == (open --raw ($d | path join fleet-example-test.out)))
    let rerun = ^timeout -k 30s 32000s nu tools/capacity-evidence.nu $d ($out | path join verified) --bins $b --restore --recorded | complete
    assert ($rerun.exit_code == 0) $rerun.stderr
    for name in [packet.json costs.tsv] {
        let original = open --raw ($d | path join verified $name)
        let reproduced = open --raw ($out | path join verified $name)
        assert ($original == $reproduced) $"changed reconciliation: ($name)"
    }
    assert ($rerun.stdout == (open --raw ($d | path join evidence.out)))
    $rerun.stdout | from json | merge {backups:150 replayed:true} | to json -r
}
