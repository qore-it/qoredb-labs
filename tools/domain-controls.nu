#!/usr/bin/env nu
use std assert

def reject-run [cmd:list<string> reason:string] {
    let r = ^timeout -k 8s 240s ...$cmd | complete
    assert ($r.exit_code == 1 and ($r.stdout | is-empty) and not ($r.stderr | str contains 'panicked')) $"unsafe failure ($r.exit_code) ($r.stderr)"
    assert ($r.stderr | str contains $reason) $"expected ($reason), got ($r.stderr)"
}

def main [original:path scratch:path --bins:path = 'target/release'] {
    let b = $bins | path expand | path join qoredb-reference
    let d = $scratch | path expand
    let copy = $d | path join run
    let output = $d | path join verify
    assert (not ($d | path exists)) 'fresh mutation directory required'
    mkdir $d
    let result = ^timeout -k 10s 320s cp -r --reflink=auto -- $original $copy | complete
    assert ($result.exit_code == 0) $result.stderr
    let file = $copy | path join evidence.json
    let raw = open --raw $file
    let anchor = $raw | hash sha256
    reject-run [$b verify $copy 'different' $output] 'changed evidence digest'
    reject-run [$b verify $copy $anchor ($copy | path join nested)] 'outside the evidence'
    reject-run [$b run --generated $copy] 'exists'
    reject-run [$b run $copy] 'usage'
    let trials = [
        [name target field bad error];
        [omitted Native/history.json 0.receipt.events 1 'outcome differs']
        [phantom Renewable/history.json 15.verdict 'Committed' 'outcome differs']
        [lost_erase Learned/history.json 77.intent.request.id 13 'outcome differs']
        [cut Native/mixed.json offers.0.through 18 'invalid mixed schedule']
        [timer Renewable/mixed.json offers.2.ack_ns 0 'invalid mixed schedule']
        [missing_reply Native/mixed.json timely 20 'unreconciled foreground']
        [copy_gap Learned/mixed.json transfers.0.window.before 2 'uncovered transfer']
        [audit Native/mixed.json audit.29.progress.audited_through 0 'audit debt']
        [repair Native/mixed.json repair_bytes 1 'incomplete replacement']
        [old_policy Renewable/arm.json head.policy 0 'inconsistent lineage']
        [lost_ack Native/arm.json losses.1.signal 0 'lost-ACK boundary']
        [learner_vote Renewable/arm.json voters.0.snapshot.member 3 'inconsistent published']
        [read_scope Learned/arm.json published_reads.0.answers 'wrong' 'diverged']
        [ranking Native/exams.json 0.digest 'different' 'inconsistent lineage']
        [actions Learned/arm.json policy.before.attempted 0 'incomplete policy']
        [rollback Learned/arm.json policy.rolled_back false 'learned action']
        [schema model.json schema 'unknown' 'unbound calibration']
    ]
    let tested = $trials | each {|t|
        let src = $copy | path join $t.target
        let old = open --raw $src
        let col = $t.field | split row '.' | each {|s|if $s =~ '^\d+$' {$s | into int} else {$s}} | into cell-path
        let object = $old | from json
        assert (($object | get $col) != $t.bad)
        let altered = $object | update $col $t.bad | to json -r
        $altered | save --raw -f $src
        reject-run [$b verify $copy $anchor $output] 'bound evidence changed'
        let packet = $raw | from json
        let bound = $packet.files | update $t.target ($altered | hash sha256)
        let packet2 = $packet | update files $bound | to json -r
        $packet2 | save --raw -f $file
        reject-run [$b verify $copy ($packet2 | hash sha256) $output] $t.error
        $old | save -f --raw $src
        $raw | save -f --raw $file
        $t.name
    }
    let bad = $copy | path join seed members 0 ledger store.qdb
    let saved = $d | path join saved
    mv $bad $saved
    0x[01 02 03] | save --raw $bad
    reject-run [$b verify $copy $anchor $output] 'verify member 0 ledger'
    rm $bad
    mv $saved $bad
    let original_key = open --raw $file | hash sha256
    assert ($original_key == $anchor)
    let diff = ^timeout -k 5s 150s diff -qr $original $copy | complete
    assert ($diff.exit_code == 0) $diff.stdout
    {schema:'qoredb-domain/negative/v1' anchor:$anchor tests:$tested
        fixed_anchor:($tested | length) rebound:($tested | length) controls:5
        rejected:(5 + 2 * ($tested | length))} | to json -r
}
