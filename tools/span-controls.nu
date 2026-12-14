#!/usr/bin/env nu
use std assert
use capacity-controls.nu refuse
use capacity-study.nu name
use span-oracle.nu rehearse

def main [data:path fresh:path --bins:path = 'target/release'] {
    let d = $data | path expand
    let out = $fresh | path expand
    let exe = $bins | path expand | path join qoredb-reference
    let root = $out | path join subject
    assert (not ($out | path exists))
    mkdir $root
    let timed = $d | path join timed
    let original = open --raw ($timed | path join capacity.json)
    let packet = $original | from json
    let pin = $original | hash sha256
    let arms = $packet.rows | first 4 | each {|r|name $r.case}
    let files = [capacity.json prefix.json start-0 subscriber.json] ++ $arms
    let src = $files | each {|f|$timed | path join $f}
    let cp = ^timeout -k 10s 220s cp -r --reflink=auto -- ...$src $root | complete
    assert ($cp.exit_code == 0) $cp.stderr
    let verify = [$exe capacity-verify $root]
    let output = $out | path join stage
    refuse ($verify ++ [wrong $output]) 'untrusted capacity digest'
    refuse ($verify ++ [$pin ($root | path join nested)]) 'outside the evidence'
    refuse [$exe span --generated $root] 'exists'
    refuse [$exe span $root] 'usage'
    refuse [$exe span-fault-verify ($d | path join faults) wrong $output] 'changed failure record'
    let file = $root | path join capacity.json
    let cases = [
        [row label key value why];
        [0 skipped offers.1.id 2 'invalid timing']
        [0 release offers.1.due 0 'invalid timing']
        [0 first_reply offers.0.pair.first_ack 0 'invalid pair accounting']
        [0 early_charge offers.0.pair.early_flush.voters.1.debt 0 'wrong serving frontier']
        [1 half_read offers.3.pair.intermediate.through 0 'invalid pair accounting']
        [1 wrong_debt offers.1.flush.voters.0.debt 4 'wrong serving frontier']
        [1 missing_calls offers.2.pair.decision.calls 0 'invalid pair accounting']
        [1 feed offers.4.trace.positions.1 3 'invalid timing']
        [1 audit audits.37.progress.audited_through 0 'ledger audit gap']
        [1 learner transfers.7.window.before 0 'invalid replica transfer']
        [1 altered_copy transfers.7.window.through.digest bad 'learner copied a different history']
        [2 secret_index offers.0.pair.deposits.0.image 1 'incomplete protected span']
        [2 vote_before_prepare offers.3.pair.build 1 'invalid pair accounting']
        [2 changed_token offers.2.pair.identity 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' 'different prepared identity']
        [3 no_index offers.1.pair.deposits.1.image 0 'incomplete protected span']
        [3 ninth offers.5.pair.deposits.0.verified 9 'incomplete protected span']
        [3 one_owner offers.6.pair.deposits.1.owners.0 0 'incomplete protected span']
        [3 wrong_order offers.2.pair.intermediate.digest bad 'different clocks or bill']
    ]
    for t in $cases {
        let path = $root | path join ($arms | get $t.row)
        let trace = $path | path join trace.json
        let receipt = $path | path join receipt.json
        let old = open --raw $trace
        let row = open --raw $receipt
        let field = $t.key | split row '.' | each {|x|if $x =~ '^\d+$' {$x | into int} else {$x}} | into cell-path
        let data = $old | from json
        assert (($data | get $field) != $t.value)
        let changed = $data | update $field $t.value | to json -r
        $changed | save --raw -f $trace
        refuse ($verify ++ [$pin ($out | path join $"fixed-($t.label)")]) 'changed trace'
        let new = $row | from json | update raw ($changed | hash sha256)
        $new | to json -r | save --raw -f $receipt
        let manifest = $packet | update rows ($packet.rows | update $t.row $new) | to json -r
        $manifest | save --raw -f $file
        refuse ($verify ++ [($manifest | hash sha256) ($out | path join $"rebound-($t.label)")]) $t.why
        $original | save --raw -f $file
        $row | save --raw -f $receipt
        $old | save --raw -f $trace
    }
    let bad = $root | path join $arms.0 backup members learner ledger store.qdb
    let saved = $out | path join saved
    mv $bad $saved
    0x[11 55 aa] | save --raw $bad
    refuse ($verify ++ [$pin $output]) 'verify member learner ledger'
    rm $bad
    mv $saved $bad
    for file in $files {
        let diff = ^timeout -k 5s 90s diff -qr ($root | path join $file) ($timed | path join $file) | complete
        assert ($diff.exit_code == 0) $diff.stdout
    }
    let probes = rehearse $d
    assert ($probes.ok and $probes.negative_checks == 38)
    {schema:'qoredb-span/controls/v1' tests:$cases.label fixed:($cases | length) rebound:($cases | length)
        other:6 logical:$probes.negative_checks rejected:(6 + 2 * ($cases | length) + $probes.negative_checks)
        anchor:$pin} | to json -r
}
