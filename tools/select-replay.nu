#!/usr/bin/env nu
use std assert

def produce [dir:path stage:string cmd:list<string> seconds:int] {
    let output = ^timeout -k 15s $"($seconds)s" ...$cmd | complete
    assert ($output.exit_code == 0) $"($stage): ($output.stderr)"
    $output.stdout | save --raw ($dir | path join $"($stage).out")
    $stage
}

def main [original:path fresh:path --bins:path = 'target/release'] {
    let d = $fresh | path expand
    let b = $bins | path expand
    assert (not ($d | path exists)) 'fresh replay required'
    mkdir ($d | path join canopy)
    let inputs = [profile.frozen.json protocol.frozen.md cost.frozen.md compact.frozen.md admission.nuon first-24.out
        edge.json canopy-price.out schedule.out cost.out mix.json ledger.ndjson chronology.json canopy.out
        canopy/records.bin canopy/catalog.bin routing.nuon completeness.nuon frozen.sha256 extension.sha256]
    for n in $inputs {cp ($original | path join $n) ($d | path join $n)}
    let t = $b | path join select-study
    let r = $b | path join select-repair
    let p = $b | path join splice-cost
    let h = $d | path join history
    let i = $d | path join install
    let c = $d | path join coded
    let v = $d | path join compact
    let base = [
        [name cmd seconds];
        [switches [($b | path join select-switch)] 250]
        [physical [$t build $d $h] 2400]
        [switch-tests [nu tools/select-switch-tests.nu ($d | path join switch-tests)] 1200]
    ]
    let initial = $base | par-each --threads 3 --keep-order {|j|produce $d $j.name $j.cmd $j.seconds}
    assert ($initial == $base.name)
    let recover = [
        [name cmd seconds];
        [verify [$t verify $d $h] 2400]
        [installed [$t interrupt $d $i] 720]
        [repair [$r $d $c] 1500]
    ]
    let measured = $recover | par-each --threads 3 --keep-order {|j|produce $d $j.name $j.cmd $j.seconds}
    assert ($measured == $recover.name)
    produce $d recovery [$t audit-install $d $i] 720 | ignore
    produce $d verified-repair [$r verify $d $c] 1500 | ignore
    produce $d price [$p select $d] 900 | ignore
    let diagnostic = [
        [name cmd seconds];
        [compact [$t compact $d $v] 4400]
        [price-tests [nu tools/select-prices-tests.nu $d ($d | path join cost-tests)] 3800]
    ]
    let results = $diagnostic | par-each --threads 2 --keep-order {|j|produce $d $j.name $j.cmd $j.seconds}
    assert ($results == $diagnostic.name)
    produce $d audit-compact [$t audit-compact $d $v] 4400 | ignore
    produce $d compact-price [$p compact $d] 900 | ignore
    produce $d guards [$t guards $d ($d | path join guard-trials)] 240 | ignore
    produce $d joint [nu tools/select-joint.nu $d] 1200 | ignore
    produce $d mutations [nu tools/select-controls.nu $d ($d | path join mutation-trials) --bins $b] 12500 | ignore
    produce $d verdict [nu tools/select-evidence.nu $d ($d | path join verified) --bins $b --recorded] 16400 | ignore
    let checks = [history coded install compact verified]
    for name in $checks {
        let compared = ^timeout -k 5s 250s diff -qr ($original | path join $name) ($d | path join $name) | complete
        assert ($compared.exit_code == 0) $"($name) differs: ($compared.stderr) ($compared.stdout)"
    }
    open --raw ($d | path join verdict.out) | from json | merge {matched:$checks} | to json -r
}
