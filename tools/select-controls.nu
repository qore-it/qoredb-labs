#!/usr/bin/env nu
use std assert

def expect [cmd:list<string> reason:string] {
    let r = ^timeout -k 5s 320s ...$cmd | complete
    assert ($r.exit_code == 1 and not ($r.stderr | str contains 'panicked')) $"unexpected failure ($r.stderr)"
    let msg = if ($r.stdout | is-empty) {$r.stderr} else {
        let report = $r.stdout | from json
        assert ($report.ok == false)
        $report.error
    }
    assert ($msg | str contains $reason) $"expected ($reason) got ($msg)"
}

def edit [path:path field:string replacement:any] {
    if $field == '-' {return 0x[10 12 14]}
    let k = $field | split row '.' | each {|s|if $s =~ '^\d+$' {$s | into int} else {$s}} | into cell-path
    let v = open --raw $path | from json
    assert (($v | get $k) != $replacement) $"ineffective ($field)"
    $v | update $k $replacement | to json -r
}

def cli [work:path bin:path] {
    let plan = open --raw ($work | path join switches.out) | from json | get rows.0.plan
    let file = $work | path join test.json
    let cases = [[name p code];[fits $plan 0] [tight ($plan | update budget 1) 3]
        [short ($plan | update early []) 1] [wrong ($plan | upsert hint 3) 1]
        [schema ($plan | update schema 'other') 1] [size ($plan | update late (1..4096 | each {|x|$x})) 1]]
    $cases | each {|c|
        let raw = $c.p | to json -r
        $raw | save -f --raw $file
        let result = ^timeout -k 5s 30s ($bin | path join qoredb-goals) select-space --plan $file --json | complete
        assert ($result.exit_code == $c.code) $result.stderr
        if $c.code != 1 {
            let doc = $result.stdout | from json
            assert ($doc.plan_sha256 == ($raw | hash sha256) and not $doc.qualification_evidence)
            assert ($doc.fits == ($c.code == 0) and $doc.segments.through == [9 0])
        }
        $c.name
    }
}

def main [data:path scratch:path --bins:path = 'target/release'] {
    let work = $scratch | path expand
    let b = $bins | path expand
    assert (not ($work | path exists)) 'fresh scratch required'
    mkdir $work
    let names = [history install coded compact switches.out physical.out compact.out audit-compact.out
        verify.out price.out repair.out edge.json mix.json ledger.ndjson canopy-price.out canopy cost.out]
    let copied = ^timeout -k 5s 350s cp -r --reflink=auto -- ...($names | each {|n|$data | path join $n}) $work | complete
    assert ($copied.exit_code == 0) $copied.stderr
    let t = $b | path join select-study
    let r = $b | path join select-repair
    let p = $b | path join splice-cost
    let ops = {
        physical:[$t verify $work ($work | path join history)]
        interruption:[$t audit-install $work ($work | path join install)]
        coded:[$r verify $work ($work | path join coded)]
        compact:[$t audit-compact $work ($work | path join compact)]
        price:[$p select $work] delta:[$p compact $work]
    }
    let trials = [
        [op name file field value reason];
        [physical old_root canopy/catalog.bin '-' null 'wrong predecessor']
        [physical old_bytes canopy/records.bin '-' null 'wrong predecessor']
        [physical body history/Clock-Flat/records.bin '-' null 'records.bin']
        [physical seal history/Clock-Flat/anchor.bin '-' null 'anchor.bin']
        [physical routing history/Clock-Flat/index.bin '-' null 'index.bin']
        [physical log history/Clock-Flat/feed.bin '-' null 'feed.bin']
        [interruption revoked install/current granted true 'current fence']
        [interruption old_epoch install/snapshot epoch 5 'current fence']
        [interruption wrong_generation install/source/anchor.bin '-' null 'wrong installation generation']
        [interruption truncated install/generation/records.bin '-' null 'short prior records']
        [interruption skipped_transaction install/generation/feed.bin '-' null 'incomplete transaction feed']
        [interruption incomplete install/generation/index.bin '-' null 'reconstructed map mismatch']
        [interruption unsealed install/generation/seal '-' null 'reconstructed map mismatch']
        [coded data_symbol coded/data/zone-0/symbol-0 '-' null 'differs from the coded bytes']
        [coded aux_parity coded/aux/zone-7/symbol-15 '-' null 'differs from the coded bytes']
        [coded unbound coded/manifest.json '-' null 'manifest.json']
        [coded altered_read coded/repair.json rows.0.reads 0 'pair 0/1']
        [coded wrong_version coded/repair.json rows.0.selection.digest 'untrusted' 'pair 0/1']
        [coded faulty_count coded/repair.json counts.charged_bytes 0 'counts']
        [coded missing_limit coded/repair.json limits.0 'unqualified' 'limits']
        [coded missing_control coded/repair.json controls.anchor_read false 'control']
        [coded published repair.out counts.direct_symbols 0 'published repair']
        [price missing_proof verify.out ok false 'unverified temporal prices']
        [price missing_query physical.out rows.0.points.effective 1 'unverified temporal prices']
        [price wrong_ledger ledger.ndjson '-' null 'frozen splice inputs']
        [price stale canopy-price.out rows.0.pb 100 'invalid selection price source']
        [price scope edge.json roots.canopy-price 'other' 'unbound price']
        [compact old_price price.out rows.0.all_limit 1 'compact input changed']
        [compact missing_certificate switches.out rows.0.report.fits false 'compact input changed']
        [compact step_table compact/Clock-Ticks-1/index.bin '-' null 'index.bin']
        [delta missing_audit audit-compact.out ok false 'unverified compact inputs']
        [delta hidden_page compact.out rows.0.files.index 0 'unverified compact inputs']
    ]
    let checks = $trials | each {|c|
        let actual = $work | path join $c.file
        let backup = $work | path join backup
        mv $actual $backup
        edit $backup $c.field $c.value | save --raw $actual
        expect ($ops | get $c.op) $c.reason
        rm $actual
        mv $backup $actual
        $c.name
    }
    let history = $work | path join history
    for op in [build interrupt compact guards] {expect [$t $op $work $history] 'File exists'}
    expect [$r $work ($work | path join coded)] 'refusing to reuse'
    let cli = cli $work $b
    let physical = ^timeout -k 5s 210s $t guards $work ($work | path join samples) | complete
    assert ($physical.exit_code == 0) $physical.stderr
    let g = $physical.stdout | from json
    assert ($g.retry_equal and $g.untrusted_position == 9 and $g.admitted_position == 18)
    assert (($g.rejected | uniq | length) == 22)
    {schema:'qoredb-select/controls/v1' files:$checks guards:$g cli:$cli no_clobber:5
        rejected:(($checks | length) + ($g.rejected | length) + 5 + 4)} | to json -r
}
