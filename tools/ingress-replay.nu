#!/usr/bin/env nu
use std assert

def stage [d:path name:string cmd:list<string>] {
    let r = (^timeout -k 10s 1800s ...$cmd | complete)
    assert ($r.exit_code == 0) $"($name): ($r.stderr)"
    $r.stdout | save --raw ($d | path join $"($name).out")
}

def main [original:path out:path --bins:path = 'target/release'] {
    assert (not ($out | path exists)) 'fresh output required'
    let d = $out | path expand
    let b = $bins | path expand
    mkdir $d
    for file in [
        profile.frozen.json protocol.frozen.md advance.frozen.md frozen.sha256 extension.sha256
        basis.nuon owner-sources.nuon stream-sources.nuon first-21.json cpu.nuon probe.out
        prefix.json mix.json topology.json ledger.ndjson gate.out timing.out stripe-audit.out tie-audit.out
    ] {
        cp ($original | path join $file) $d
    }
    let mix = $d | path join mix.json
    let graph = $d | path join graph.out
    let paths = $d | path join paths
    let cal = $d | path join calendars
    let recovery = $d | path join recovery
    let audit = $b | path join prefix-audit
    let disk = $b | path join ingress-recovery
    stage $d graph [($b | path join ingress-paths) $paths]
    stage $d boundaries [($b | path join ingress-study) $mix $graph $cal]
    stage $d reverse [$audit ingress $mix $graph ($d | path join boundaries.out) $cal]
    stage $d prices [($b | path join ingress-ledger) $d $graph $paths]
    stage $d verified-probe [($b | path join ingress-probe) verify ($d | path join probe.out)]
    stage $d advance [$audit advance $d]
    stage $d recovery [$disk $recovery]
    stage $d verified-recovery [$disk verify $recovery]
    stage $d verdict [nu tools/ingress-evidence.nu $d ($d | path join verified) --bins $b --recorded]
    for sub in [paths calendars recovery verified] {
        let r = (^timeout -k 5s 180s diff -qr ($original | path join $sub) ($d | path join $sub) | complete)
        assert ($r.exit_code == 0) $"($sub): ($r.stderr) ($r.stdout)"
    }
    open --raw ($d | path join verdict.out) | from json | merge {matched:[paths calendars recovery verified]} | to json -r
}
