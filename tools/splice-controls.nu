#!/usr/bin/env nu
use std assert

def mutate [doc field:string value] {
    let key = $field | split row '.' | each {|s|if $s =~ '^\d+$' {$s | into int} else {$s}} | into cell-path
    assert (($doc | get $key) != $value) $"ineffective mutation ($field)"
    $doc | update $key $value | to json -r
}

def reject-case [cmd:list<string> needle:string] {
    let r = (^timeout -k 5s 200s ...$cmd | complete)
    assert ($r.exit_code == 1 and not ($r.stderr | str contains 'panicked')) $"bad rejection ($r.exit_code) ($r.stderr)"
    let error = if ($r.stdout | is-empty) {$r.stderr} else {
        let v = $r.stdout | from json
        assert ($v.ok == false)
        $v.error
    }
    assert ($error | str contains $needle) $"expected ($needle), got ($error)"
}

def clocks [dir:path tmp:path bin:path] {
    let source = open ($dir | path join chronology.json)
    let write = $tmp | path join bad.json
    let cases = [
        [name field value needle];
        [order rows.20.generation 0 'sequence']
        [hidden rows.22.warmup true 'warmup']
        [shape rows.21.shape 'Dot' 'sequence']
        [preparation rows.20.build_ns.0 0 'chronology']
        [site rows.20.sites_ns.1 0 'chronology']
        [elapsed rows.20.elapsed_ns 1 'chronology']
        [wire rows.20.debit_ns 0 'service debit']
        [receipt rows.20.receipt 'other' 'projection']
        [owner rows.20.roots.2 'other' 'projection']
        [request rows.21.request 'different' 'projection']
        [posting rows.23.count 123456 'projection']
        [qualify qualification_evidence true 'header']
    ]
    $cases | each {|c|
        mutate $source $c.field $c.value | save -f --raw $write
        reject-case [($bin | path join splice-probe) verify $write] $c.needle
        $c.name
    }
}

def takeover [dir:path tmp:path exe:path] {
    let source = $dir | path join recovery cases case-011
    let original = $tmp | path join single
    mkdir ($original | path join vD)
    cp -r ($source | path join C) $original
    for name in [accept_fresh.json refence.json withdrawal.json] {rm ($original | path join C target $name)}
    let replay = $tmp | path join replay
    cp -r $original $replay
    let ok = (^timeout -k 5s 200s $exe recover $replay 2 | complete)
    assert ($ok.exit_code == 0) $ok.stderr
    assert ((open --raw ($replay | path join recovery2.json)) == (open --raw ($source | path join recovery2.json)))
    let cases = [
        [name file field value needle];
        [unfenced case.json current.retired true 'current fence']
        [epoch case.json current.epoch 40 'current fence']
        [tenant case.json current.tenant 4 'current fence']
        [private protected.json authorized true 'protected evidence changed']
        [missing_vote protected.json target.votes 0 'protected evidence changed']
        [retry target/accept1.json request.retry 'other' 'receipt for site']
        [projection target/seal.json count 0 'protected seal']
        [segment target/descriptor.json segments.2.base_start 2 'unbound direct descriptor']
        [sibling target/proof.json 1.Closed.count 60000 'opening or summary']
        [fork prior/fork.json fork 5 'private fork']
        [prior prior/receipt.json site 1 'receipt for site']
        [reply target/reply.json seal.count 0 'protected evidence changed']
        [body prior/base.bin '-' null 'No such file']
        [withdrawn target/stale_backup.json epoch 999 'stale backup']
    ]
    $cases | each {|c|
        let copy = $tmp | path join $'restart-($c.name)'
        cp -r $original $copy
        let input = $copy | path join C $c.file
        if $c.field == '-' {rm $input} else {
            mutate (open $input) $c.field $c.value | save --raw -f $input
        }
        reject-case [$exe recover $copy 2] $c.needle
        assert (not ($copy | path join recovery2.json | path exists))
        assert (not ($copy | path join vD target accept_fresh.json | path exists))
        $c.name
    }
}

def disk [dir:path tmp:path exe:path] {
    let copy = $tmp | path join cases
    cp -r ($dir | path join recovery) $copy
    let cases = [
        [name file field value needle];
        [total report.json counts.syncs 0 'rebuilt matrix']
        [verdict report.json rows.0.recovery2.verdict 'Decided' 'case-000']
        [manifest report.json rows.2.live_sha256 'changed' 'case-002']
        [prior cases/case-000/vD/prior/base.bin '-' null 'case-000']
        [ordered cases/case-001/recovery2.json feed.0.request_sha256 'wrong' 'case-001']
        [missing cases/case-002/C/target/proof.json '-' null 'case-002']
        [grant cases/case-003/C/target/withdrawal.json retired false 'case-003']
        [receipt cases/case-009/vD/target/accept_fresh.json site 0 'case-009']
        [archive cases/case-010/snapshot/C/target/reply.json seal.count 0 'case-010']
        [image cases/case-017/C/target/image.bin '-' null 'case-017']
        [exposure retired/case-019/issuer/target/reply.json seal.count 0 'case-019']
    ]
    let results = $cases | each {|c|
        let file = $copy | path join $c.file
        let bytes = open --raw $file
        if $c.field == '-' {rm $file} else {
            mutate ($bytes | from json) $c.field $c.value | save --raw -f $file
        }
        reject-case [$exe verify $copy] $c.needle
        $bytes | save --raw -f $file
        $c.name
    }
    let final = (^timeout -k 5s 240s $exe verify $copy | complete)
    assert ($final.exit_code == 0 and ($final.stdout | from json).ok)
    reject-case [$exe $copy] 'refusing to reuse'
    $results | append reuse
}

def costs [dir:path tmp:path bin:path] {
    let scratch = $tmp | path join model
    mkdir $scratch
    for name in [mix.json ledger.ndjson boundaries.out verified.out chronology.json model.out schedule.out calendars] {
        cp -r ($dir | path join $name) $scratch
    }
    let test = $bin | path join prefix-audit
    let cases = [
        [name file field value executable reason];
        [small calendars/47.json '0.lanes.0.0.serial_ns' 1 prefix 'incorrect State proof']
        [release calendars/0.json '0.lanes.0.0.by_ns' 500 prefix 'incorrect State proof']
        [bulk boundaries.out rows.47.widths.1.limit.0 14000 prefix 'changed boundaries']
        [rate mix.json costs.0.growth 1 splice-cost 'frozen splice inputs']
        [clock chronology.json rows.20.debit_ns 0 prefix 'unverified']
        [estimate model.out rows.0.price.zero_ns 100 splice-fields 'unbound diagnostic']
        [result schedule.out rows.0.variants.0.limit.0 0 splice-fields 'unbound diagnostic']
    ]
    $cases | each {|c|
        let file = $scratch | path join $c.file
        let bytes = open --raw $file
        mutate ($bytes | from json) $c.field $c.value | save --raw -f $file
        let cmd = if $c.executable == prefix {[$test splice $scratch]} else {[($bin | path join $c.executable) $scratch]}
        reject-case $cmd $c.reason
        $bytes | save --raw -f $file
        $c.name
    }
}

def main [data:path work:path --bins:path = 'target/release'] {
    assert (not ($work | path exists)) 'fresh scratch required'
    mkdir $work
    let exe = $bins | path join splice-recovery
    let a = clocks $data $work $bins
    let b = takeover $data $work $exe
    let c = disk $data $work $exe
    let d = costs $data $work $bins
    {clock:$a takeover:$b disk:$c costs:$d rejected:([$a $b $c $d] | flatten | length)} | to json -r
}
