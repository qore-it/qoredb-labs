#!/usr/bin/env nu
use std assert
use prefix-history.nu verify-history

def deny [name:string cmd:list<string> needle:string] {
    let x = (^timeout -k 5s 440s ...$cmd | complete)
    assert ($x.exit_code == 1 and ($x.stderr | str contains $needle) and not ($x.stderr | str contains 'panicked')) $"($name): ($x.exit_code) ($x.stderr)"
    {name:$name exit:$x.exit_code}
}

def mutate [item field value] {
    let key = $field | split row '.' | each {|s|if $s =~ '^\d+$' {$s | into int} else {$s}} | into cell-path
    assert (($item | get $key) != $value) $"ineffective change to ($field)"
    $item | update $key $value | to json -r
}

def probe-history [data:path work:path] {
    let h = open --raw ($data | path join durable.out) | from json
    let copies = $work | path join cases
    cp -r ($data | path join cases) $copies
    verify-history $work $h | ignore
    let cases = [
        [name file field rewrite];
        [voter Solo-Left-Prepared/voters/v1/decisions/01-001.json frame.generation 8]
        [vote Image-Program-Chosen/quarantine/recovery-1.json adoption.positions 0]
        [child Log-Left-Prepared/recovery.json scan.prefix_feed 'other']
        [reply Solo-Program-Reply/quarantine/coordinator-1/reply.json detail 'other']
        [policy Log-Right-Installed/installed/state.json withdrawn []]
        [clock Log-Left-Minority/quarantine/recovery-1.json missing_voter 2]
        [choice Solo-Left-Reply/case.json external false]
    ]
    let trials = ($cases | each {|c|
        let f = $copies | path join $c.file
        let bytes = open --raw $f
        mutate ($bytes | from json) $c.field $c.rewrite | save --raw -f $f
        let passed = try {verify-history $work $h | ignore; true} catch {false}
        $bytes | save --raw -f $f
        assert (not $passed) $"accepted history change ($c.name)"
        $c.name
    })
    verify-history $work $h | ignore
    $trials
}

def main [data:path work:path --bins:path = 'target/release'] {
    assert (not ($work | path exists)) "use fresh scratch"
    mkdir $work
    let audit = $bins | path join prefix-audit
    let original = $data | path join proofs
    let changed = $work | path join proofs
    let mix = $data | path join mix.json
    let timing = $data | path join timing.out
    let raw = open --raw $timing | from json
    let claims = $work | path join wrong.json
    let copy = (^timeout -k 5s 180s cp -r --reflink=auto $original $changed | complete)
    assert ($copy.exit_code == 0) $copy.stderr
    let target = $changed | path join primary 0.json
    let proof = open $target
    let errors = [
        [name field value];
        [delay '0.lanes.0.0.ready_ns' 0]
        [price '0.lanes.0.0.serial_ns' 159]
        [release '0.lanes.0.0.hot' true]
        [barrier '0.lanes.0.0.after_other' 1]
        [reserve '0.reserve_percent' 0]
        [cap '0.width' 9]
        [false-miss '1.4.1' null]
        [bad-proof '1.4.1.step_ns' 280000]
        [unpaid '1.4.2.work_ns' 0]
        [partial '1.4.2.waves.0.order' 's']
        [early-reply '1.4.2.waves.0.end_ns' 450200]
        [ninth '1.4.2.waves.0.order' 'sssssssss']
        [hidden-debt '1.4.2.peak_bytes' 1]
        [preparation '1.4.2.waves.0.prepared_ns' 0]
        [overlap '1.4.2.overlap_ns' 0]
        [clairvoyance '1.4.3.0.waves.0.order' 's']
        [false-timer-miss '1.4.3.0' null]
    ]
    let clocks = ($errors | each {|c|
        let bad = mutate $proof $c.field $c.value
        $bad | save --raw -f $target
        $raw | update primary.0.proof_sha256 ($bad | hash sha256) | to json -r | save --raw -f $claims
        deny $c.name [$audit $mix $claims $changed] 'primary 0:'
    })
    let cpu = open --raw ($data | path join gate.out) | from json
    let gate = ([
        [name field value];
        [issuer rows.0.expectations_sha256 'other']
        [stale rows.0.generation 2]
        [short rows.0.stripe_len 99999]
        [warmup rows.4.warmup true]
        [body rows.2.body_sha256 'wrong']
        [dispatch rows.5.dispatch_ns 0]
        [sum rows.4.worker_sum_ns 1]
        [owner rows.3.owners_ns.2 0]
        [receipt rows.3.receipts_sha256 'wrong']
    ] | each {|t|
        mutate $cpu $t.field $t.value | save --raw -f $claims
        deny $t.name [($bins | path join prefix-gate) verify $claims] 'row '
    })
    let tie = open --raw ($data | path join tie.out) | from json
    mutate $tie 'control.1.2.waves.0.end_ns' 1 | save --raw -f $claims
    let probes = [
        (deny 'tie' [$audit tie $mix $original ($data | path join stripe-audit.out) $claims ($data | path join tie-proofs)] 'wrong causal choice')
        (deny 'mix' [($bins | path join prefix-study) $claims $work] 'frozen input mismatch')
        (deny 'wrong-history' [($bins | path join prefix-joint) $mix $timing $claims ($data | path join ledger.ndjson)] 'binding mismatch')
        (deny 'clobber' [($bins | path join prefix-history) $work] 'refusing to reuse')
        (deny 'packet' [nu tools/prefix-evidence.nu $data $work --bins $bins] 'fresh output required')
    ]
    let history = probe-history $data $work
    {clocks:$clocks cpu:$gate other:$probes history:$history} | to json -r
}
