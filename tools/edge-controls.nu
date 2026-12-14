#!/usr/bin/env nu
use std assert

def change [bytes field:string value] {
    if $field == '-' {return 0x[10 11 12]}
    let key = $field | split row '.' | each {|s| if $s =~ '^\d+$' {$s | into int} else {$s}} | into cell-path
    let v = $bytes | from json
    assert (($v | get $key) != $value) $"ineffective ($field)"
    $v | update $key $value | to json -r
}

def denied [cmd:list<string> expected:string] {
    let r = (^timeout -k 5s 320s ...$cmd | complete)
    assert ($r.exit_code == 1 and not ($r.stderr | str contains 'panicked')) $"unexpected result ($r.exit_code) ($r.stderr)"
    let msg = if ($r.stdout | is-empty) {$r.stderr} else {
        let v = $r.stdout | from json
        assert ($v.ok == false)
        $v.error
    }
    assert ($msg | str contains $expected) $"expected ($expected), got ($msg)"
}

def main [data:path tmp:path --bins:path = 'target/release'] {
    let bin = $bins | path expand
    let work = $tmp | path expand
    assert (not ($work | path exists)) 'fresh scratch required'
    mkdir $work
    let names = [profile.frozen.json protocol.frozen.md cost.frozen.md frozen.sha256 splice.json
        physical repair direct canopy plans covers.out physical.out repair.out price.out verified.out
        direct-price.out direct.out audit-direct.out canopy.out joint.out mix.json cost.out ledger.ndjson
        schedule.out chronology.json]
    let copy = (^timeout -k 5s 360s cp -r --reflink=auto -- ...($names | each {|n|$data | path join $n}) $work | complete)
    assert ($copy.exit_code == 0) $copy.stderr
    let repair = $work | path join repair
    let physical = $work | path join physical
    let direct = $work | path join direct
    let canopy = $work | path join canopy
    let trial = $bin | path join edge-study
    let io = $bin | path join edge-repair
    let cost = $bin | path join splice-cost
    let cmds = {
        placement:[$trial verify $work $physical]
        repair:[$io verify $work $repair]
        direct:[$io audit-direct $work $direct]
        canopy:[($bin | path join edge-canopy) verify $work $canopy]
        old:[$cost edge $work]
        fused:[$cost direct $work]
        run:[$cost canopy $work]
        price:[($bin | path join edge-join) $work]
    }
    let verify = [
        [cmd name file field replacement expected];
        [placement offset plans/One.json views.1.windows.1.0.start 4096 'changed page provenance']
        [placement cohorts plans/Private.json views.8.cohort 0 'changed page provenance']
        [placement partition covers.out rows.0.report.best.peak_bytes 0 'changed cover proof']
        [placement wrong_body physical/One-4608/bundle.bin '-' null 'changed bundle.bin']
        [placement address physical/One-Route/catalog.bin '-' null 'changed catalog.bin']
        [placement locator physical/One-Aligned/routes.bin '-' null 'changed routes.bin']
        [placement coverage physical.out rows.0.empty_pages 0 'physical transcript changed']
        [repair locator_guard repair/directory/zone-0/symbol-0 '-' null 'differs from the coded bytes']
        [repair parity repair/bundle/zone-7/symbol-15 '-' null 'differs from the coded bytes']
        [repair manifest repair/manifest.json protocol_sha256 'other' 'manifest.json']
        [repair false_read repair/repair.json rows.0.stripes.bundle.point_reads 0 'pair 0/1']
        [repair false_rebuild repair/repair.json rows.2.restored false 'pair 0/3']
        [repair four_zones repair/repair.json ambiguity.0.kernel_dim 0 'ambiguity']
        [repair generation repair/interrupt/case.json first 6 'install case']
        [repair stale repair/interrupt/snapshot.json epoch 5 'mismatched policy']
        [repair revoked repair/interrupt/current.json retired false 'mismatched policy']
        [repair interrupted repair/repair.json interruption.first_signal 0 'interrupted-install']
        [repair missed_byte repair/repair.json counts.charged_bytes 0 'counts']
        [direct crossed direct/Private-4608.bin '-' null 'corrupt direct catalog']
        [direct coded direct/directory/zone-3/symbol-8 '-' null 'corrupt direct catalog']
        [direct transcript direct.out rows.0.queries 1 'direct readings']
        [canopy stored canopy/records.bin '-' null 'changed canopy']
        [canopy root canopy/catalog.bin '-' null 'changed canopy']
        [canopy missing canopy.out stars 0 'canopy transcript']
        [old prior cost.out prior_bills 0 'old star or rate']
        [old bogus_read verified.out ok false 'unverified page reads']
        [fused projection audit-direct.out ok false 'unbound direct comparison']
        [run height canopy.out queries 9 'unbound run or price']
        [price release schedule.out rows.0.variants.6.limit.0 1 'wrong clock binding']
        [price stale_anchor chronology.json rows.0.generation 1 'wrong clock binding']
        [price mask direct-price.out rows.0.masks.0 123 'malformed price masks']
        [price memory direct-price.out rows.0.pack.memory_bps 0 'unpaid direct material']
        [price free_cold direct-price.out rows.0.case190_miss.query 1 'marginal direct service']
    ]
    let names = $verify | each {|c|
        let file = $work | path join $c.file
        let bytes = open --raw $file
        let temp = $work | path join unchanged
        mv $file $temp
        change $bytes $c.field $c.replacement | save --raw $file
        denied ($cmds | get $c.cmd) $c.expected
        rm $file
        mv $temp $file
        $c.name
    }
    denied [$trial build $work $physical] 'File exists'
    denied [$io $work $repair] 'refusing to reuse'
    denied [$io direct $work $direct] 'refusing to reuse'
    denied [($bin | path join edge-canopy) build $work $canopy] 'File exists'
    for name in ($cmds | columns) {
        let r = (^timeout -k 5s 450s ...($cmds | get $name) | complete)
        assert ($r.exit_code == 0) $"positive control ($name) failed: ($r.stderr)"
    }
    let structural = (^timeout -k 10s 1800s nu tools/edge-cover-tests.nu --data $data | complete)
    assert ($structural.exit_code == 0) $structural.stderr
    let cover = $structural.stdout | from json
    assert ($cover.ok and $cover.tampered == 16 and $cover.data.partitions == 21147)
    {schema:'qoredb-edge/mutations/v1' checks:$names no_clobber:4 structural:$cover.cases
        rejected:(($names | length) + 4 + $cover.tampered)} | to json -r
}
