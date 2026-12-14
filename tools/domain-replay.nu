#!/usr/bin/env nu
use std assert

def main [data:path fresh:path --bins:path = 'target/release'] {
    let d = $data | path expand
    let out = $fresh | path expand
    let b = $bins | path expand
    assert (not ($out | path exists)) 'fresh replay directory required'
    mkdir $out
    let controls = ^timeout -k 15s 10600s nu tools/domain-controls.nu ($d | path join integrated) ($out | path join negative) --bins $b | complete
    assert ($controls.exit_code == 0) $controls.stderr
    assert ($controls.stdout == (open --raw ($d | path join controls.out)))
    let rerun = ^timeout -k 20s 25400s nu tools/domain-evidence.nu $d ($out | path join verified) --bins $b --restore --recorded | complete
    assert ($rerun.exit_code == 0) $rerun.stderr
    for name in [packet.json costs.tsv] {
        let source = open --raw ($d | path join verified $name)
        let result = open --raw ($out | path join verified $name)
        assert ($source == $result) $"reconciliation changed: ($name)"
    }
    $rerun.stdout | from json | merge {backups:9 controls:($controls.stdout | from json | get rejected)} | to json -r
}
