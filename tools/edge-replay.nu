#!/usr/bin/env nu
use std assert

def produce [d:path name:string cmd:list<string> seconds:int] {
    let r = (^timeout -k 10s $"($seconds)s" ...$cmd | complete)
    assert ($r.exit_code == 0) $"($name): ($r.stderr)"
    $r.stdout | save --raw ($d | path join $"($name).out")
}

def main [original:path fresh:path --bins:path = 'target/release'] {
    let d = $fresh | path expand
    let b = $bins | path expand
    assert (not ($d | path exists)) 'fresh replay required'
    mkdir $d
    let inputs = [profile.frozen.json protocol.frozen.md cost.frozen.md admission.nuon first-23.out
        splice.json mix.json ledger.ndjson schedule.out topology.json cost.out chronology.json
        block-sources.nuon guard-sources.nuon frozen.sha256 direct.frozen.md diagnostic.sha256
        hierarchy.sha256 canopy.frozen.md]
    for name in $inputs {cp ($original | path join $name) $d}
    let trial = $b | path join edge-study
    let io = $b | path join edge-repair
    let p = $b | path join splice-cost
    let canopy = $b | path join edge-canopy
    let phys = $d | path join physical
    let repair = $d | path join repair
    let direct = $d | path join direct
    let forest = $d | path join canopy
    produce $d covers [$trial plans ($d | path join plans)] 360
    produce $d physical [$trial build $d $phys] 480
    produce $d verified [$trial verify $d $phys] 480
    produce $d price [$p edge $d] 680
    produce $d repair [$io $d $repair] 1600
    produce $d verified-repair [$io verify $d $repair] 1150
    produce $d direct [$io direct $d $direct] 740
    produce $d audit-direct [$io audit-direct $d $direct] 740
    produce $d direct-price [$p direct $d] 760
    produce $d joint [($b | path join edge-join) $d] 480
    produce $d canopy [$canopy build $d $forest] 640
    produce $d verified-canopy [$canopy verify $d $forest] 640
    produce $d canopy-price [$p canopy $d] 470
    produce $d mutations [nu tools/edge-controls.nu $d ($d | path join scratch) --bins $b] 19600
    produce $d verdict [nu tools/edge-evidence.nu $d ($d | path join verified) --bins $b --recorded] 21800
    let dirs = [plans physical repair direct canopy verified]
    for name in $dirs {
        let result = (^timeout -k 5s 210s diff -qr ($original | path join $name) ($d | path join $name) | complete)
        assert ($result.exit_code == 0) $"($name): ($result.stderr) ($result.stdout)"
    }
    open --raw ($d | path join verdict.out) | from json | merge {matched:$dirs} | to json -r
}
