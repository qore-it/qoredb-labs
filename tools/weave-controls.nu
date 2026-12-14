#!/usr/bin/env nu
use std assert
use weave-bind.nu [bind stage]
use weave-cost.nu sample
use weave-policy.nu decisions
use weave-lines.nu certificates

def changed [bytes:string path:string replacement:any] {
    let key = $path | split row '.' | each {|s|if $s =~ '^\d+$' {$s | into int} else {$s}} | into cell-path
    let doc = $bytes | from json
    assert (($doc | get $key) != $replacement) $"ineffective ($path)"
    $doc | update $key $replacement | to json -r
}

def denied [cmd:list<string> expected:string] {
    let r = ^timeout -k 5s 420s ...$cmd | complete
    assert ($r.exit_code == 1 and not ($r.stderr | str contains 'panicked')) $"unexpected exit ($r.exit_code) ($r.stderr)"
    assert (($r.stdout + $r.stderr) | str contains $expected) $"expected ($expected): ($r.stderr)"
}

def bad-prices [d:path] {
    let focus = (stage $d price).rows | where pb == 2 and slow == 25 and allocation == 512 and replace and not churn and online
    let start = sample $d $focus
    assert ($start.rows == 128)
    let raw = $focus | to json -r
    let tests = [
        [key replacement];
        [0.case190.read 0]
        [1.ceilings.0 198]
        [2.masks.1 11]
        [3.directory.lookup 0]
        [4.directory.resident 0]
        [5.directory.cold_extra 0]
        [6.directory.build_bytes 0]
        [7.directory.replay_bytes 0]
        [8.directory.line_memory 0]
        [9.billing_sha256 'changed']
        [10.miss190.source 0]
    ]
    $tests | par-each --threads 4 --keep-order {|c|
        let altered = changed $raw $c.key $c.replacement | from json
        let accepted = try {sample $d $altered | ignore; true} catch {false}
        assert (not $accepted) $"false price accepted: ($c.key)"
        $c.key
    }
}

def main [data:path scratch:path --bins:path = 'target/release'] {
    let d = $scratch | path expand
    let b = $bins | path expand
    let prod = $b | path join weave-depth
    let model = $b | path join splice-cost
    let trial = $b | path join weave-files
    assert (not ($d | path exists))
    bind $data | ignore
    mkdir $d
    let f = open --raw ($data | path join frozen.sha256) | lines | parse '{hash}  {name}'
    let files = $f.name ++ [diagnostic.sha256 frozen.sha256 lines.sha256 choice.md lines.md lines.out depth.out price.out joint.out physical.out]
    for name in $files {cp ($data | path join $name) $d}
    let paths = [[op name file key replacement reason];
        [bounds predecessor select.json qualification_evidence true 'changed cross-run study']
        [bounds prices compact-price.out rows.0.pb 12 'changed cross-run study']
        [price measurements depth.out rows.0.work 1 'unverified depth transcript']
        [price partial depth.out rows.0.old_pages 9 'unverified depth transcript']
        [price evidence depth.out proofs.0.marks 99 'unverified depth transcript']
        [price cold depth.out rows.1.cold 0 'unverified depth transcript']
        [price timing schedule.out rows.0.id 3 'frozen input changed']
        [price placement weave.json publication_ns 0 'frozen input changed']
        [price incomplete compact.out rows.0.files.index 0 'frozen input changed']
    ]
    let commands = {price:[$model weave $d] bounds:[$prod $d]}
    let inputs = $paths | each {|c|
        let source = $d | path join $c.file
        let raw = open --raw $source
        changed $raw $c.key $c.replacement | save --raw -f $source
        denied ($commands | get $c.op) $c.reason
        $raw | save --raw -f $source
        $c.name
    }
    bind $d | ignore
    let charges = bad-prices $d
    let original = open --raw ($d | path join joint.out)
    let joins = [[key replacement];
        [decisions.0.outcomes.0.masks.6.0 7]
        [decisions.0.outcomes.0.causal.0 'wrong']
        [decisions.0.fixed.0 500]
        [matched.0.counts.1.timed.0 1500]
    ] | each {|c|
        changed $original $c.key $c.replacement | save --raw -f ($d | path join joint.out)
        let accepted = try {decisions $d | ignore; true} catch {false}
        assert (not $accepted) $"unverified mask passed: ($c.key)"
        $c.key
    }
    $original | save --raw -f ($d | path join joint.out)
    let positive = decisions $d
    assert ($positive.ok and $positive.contexts == 22528)
    let raw = open --raw ($d | path join lines.out)
    let line_tests = [[key replacement];
        [rows.0.tests.0.pair.0.nodes.0 1200]
        [rows.1.tests.0.floor 80]
        [rows.2.tests.0.shared 88]
        [rows.3.tests.2.contiguous.request.0 5000]
        [rows.4.allowed 77]
    ] | each {|c|
        changed $raw $c.key $c.replacement | save --raw -f ($d | path join lines.out)
        let accepted = try {certificates $d | ignore; true} catch {false}
        assert (not $accepted) $"bad line certificate accepted: ($c.key)"
        $c.key
    }
    $raw | save --raw -f ($d | path join lines.out)
    assert (certificates $d).ok
    let staged = $d | path join physical
    cp -r ($data | path join physical) $staged
    denied [$trial build $d $staged] 'exist'
    let files = [
        [name file error];
        [missing_row feed/Corrections/run1.bin 'corrupt generation inventory']
        [wrong_record runs/Ties/run0.records.bin 'corrupt generation inventory']
        [root runs/Forward/run1.root 'corrupt generation inventory']
        [map dirs/Weave/Order.bytes 'corrupt generation inventory']
        [address dirs/Weave/Pruned.map 'corrupt generation inventory']
        [stale_seal generations/2.json 'unselected or stale generation']
    ] | each {|c|
        let file = $staged | path join $c.file
        let original = $d | path join original
        mv $file $original
        0x[00 01 02] | save --raw $file
        denied [$trial verify $d $staged] $c.error
        rm $file
        mv $original $file
        $c.name
    }
    {schema:'qoredb-weave/controls/v1' inputs:$inputs prices:$charges joint:$joins lines:$line_tests files:$files
        no_clobber:true rejected:(1 + ($paths | length) + ($charges | length) + ($joins | length) + ($line_tests | length) + ($files | length))} | to json -r
}
