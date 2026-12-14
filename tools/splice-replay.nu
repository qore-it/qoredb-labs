#!/usr/bin/env nu
use std assert

def produce [data:path name:string command:list<string>] {
    let seconds = match $name {
        mutations => 12000
        verdict => 26200
        schedule => 4100
        recovery => 1300
        _ => 900
    }
    let r = (^timeout -k 10s $"($seconds)s" ...$command | complete)
    assert ($r.exit_code == 0) $"($name): ($r.stderr)"
    $r.stdout | save --raw ($data | path join $"($name).out")
}

def main [original:path out:path --bins:path = 'target/release'] {
    let d = $out | path expand
    let b = $bins | path expand
    assert (not ($d | path exists)) 'fresh output required'
    mkdir $d
    for name in [
        profile.frozen.json protocol.frozen.md admission.nuon first-22.out ingress.json
        mix.json ledger.ndjson boundaries.out prices.out probe.out topology.json calendars
        frozen.sha256 field-inputs.sha256 cost-inputs.sha256 sources.sha256 fields.frozen.md
        range-sources.nuon lifetime-sources.nuon rejected-cost.nuon cost.frozen.md
        chronology.json machine.nuon measured.out
    ] {
        cp -r ($original | path join $name) $d
    }
    let probe = $b | path join splice-probe
    let history = $b | path join splice-recovery
    produce $d model [$probe model]
    produce $d verified [$probe verify ($d | path join chronology.json)]
    produce $d schedule [($b | path join prefix-audit) splice $d]
    produce $d fields [($b | path join splice-fields) $d]
    produce $d cost [($b | path join splice-cost) $d]
    produce $d recovery [$history ($d | path join recovery)]
    produce $d io-verified [$history verify ($d | path join recovery)]
    produce $d mutations [nu tools/splice-controls.nu $d ($d | path join challenges) --bins $b]
    produce $d verdict [nu tools/splice-evidence.nu $d ($d | path join verified) --bins $b --recorded]
    let outputs = [model.out verified.out schedule.out fields.out cost.out recovery.out io-verified.out mutations.out recovery verified]
    for file in $outputs {
        let diff = (^timeout -k 5s 120s diff -qr ($original | path join $file) ($d | path join $file) | complete)
        assert ($diff.exit_code == 0) $"($file): ($diff.stdout) ($diff.stderr)"
    }
    open --raw ($d | path join verdict.out) | from json | merge {matched:$outputs} | to json -r
}
