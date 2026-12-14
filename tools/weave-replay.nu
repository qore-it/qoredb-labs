#!/usr/bin/env nu
use std assert
use weave-bind.nu [sha stage]

def produce [d:path name:string seconds:int cmd:list<string>] {
    let r = ^timeout -k 15s $"($seconds)s" ...$cmd | complete
    assert ($r.exit_code == 0) $"($name): ($r.stderr)"
    $r.stdout | save --raw ($d | path join $"($name).out")
    $name
}

def main [original:path fresh:path --bins:path = 'target/release'] {
    let d = $fresh | path expand
    let b = $bins | path expand
    assert (not ($d | path exists)) 'fresh replay required'
    assert ((sha $original frozen.sha256) == 'da14d31a77f7c0933f6a720bbdfe20bacc1a442b67eea85c1eeed88b54ff9ac6')
    let inputs = open --raw ($original | path join frozen.sha256) | lines | parse '{hash}  {name}'
    mkdir $d
    for file in ($inputs.name ++ [frozen.sha256 choice.md diagnostic.sha256 lines.md lines.sha256]) {
        cp ($original | path join $file) $d
    }
    let files = $b | path join weave-files
    let physical = $d | path join physical
    let primary = [
        [name budget cmd];
        [cli 850 [nu tools/weave-space-tests.nu ($d | path join cli-tests) --bins $b]]
        [depth 2700 [($b | path join weave-depth) $d]]
        [physical 3900 [$files build $d $physical]]
    ]
    let posted = $primary | par-each --threads 3 --keep-order {|row|produce $d $row.name $row.budget $row.cmd}
    assert ($posted == $primary.name)
    let pricing = [
        [name budget cmd];
        [verify 3900 [$files verify $d $physical]]
        [price 1500 [($b | path join splice-cost) weave $d]]
    ]
    let checked = $pricing | par-each --threads 2 --keep-order {|row|produce $d $row.name $row.budget $row.cmd}
    assert ($checked == $pricing.name)
    produce $d joint 1100 [nu tools/weave-joint.nu $d] | ignore
    produce $d lines 2100 [($b | path join weave-lines) $d] | ignore
    produce $d controls 9200 [nu tools/weave-controls.nu $d ($d | path join tests) --bins $b] | ignore
    produce $d verdict 17500 [nu tools/weave-evidence.nu $d ($d | path join verified) --bins $b --recorded] | ignore
    let folders = [physical verified]
    for dir in $folders {
        let cmp = ^timeout -k 10s 240s diff -qr ($original | path join $dir) ($d | path join $dir) | complete
        assert ($cmp.exit_code == 0) $"($dir): ($cmp.stdout) ($cmp.stderr)"
    }
    stage $d verdict | merge {matched:$folders} | to json -r
}
