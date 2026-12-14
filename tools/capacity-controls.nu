#!/usr/bin/env nu
use std assert

export def refuse [command:list<string> why:string] {
    let r = ^timeout -k 10s 240s ...$command | complete
    assert ($r.exit_code == 1 and ($r.stdout | is-empty) and not ($r.stderr | str contains 'panicked')) $r.stderr
    assert ($r.stderr | str contains $why) $"expected ($why), got ($r.stderr)"
}

def main [original:path fresh:path --bins:path = 'target/release'] {
    let dir = $fresh | path expand
    let root = $dir | path join changed
    let exe = $bins | path expand | path join qoredb-reference
    assert (not ($dir | path exists))
    mkdir $root
    let arms = [Control Pack Tail Both] | each {|a|$"($a)-g32-w0-p200000-r0"}
    let files = [start-0 start-32 subscriber.json prefix.json capacity.json] ++ $arms
    let targets = $files | each {|p|$original | path join $p}
    let copied = ^timeout -k 10s 360s cp -r --reflink=auto -- ...$targets $root | complete
    assert ($copied.exit_code == 0) $copied.stderr
    let manifest = $root | path join capacity.json
    let bytes = open --raw $manifest
    let expected = $bytes | hash sha256
    let packet = $bytes | from json
    let verify = [$exe capacity-verify $root]
    refuse ($verify ++ [different $dir]) 'outside the evidence'
    refuse ($verify ++ [different ($dir | path join wrong)]) 'untrusted capacity digest'
    refuse ($verify ++ [$expected ($root | path join nested)]) 'outside the evidence'
    refuse [$exe capacity --generated $root] 'exists'
    refuse [$exe capacity --generated $root '999' '32' '0'] 'period must'
    refuse [$exe capacity --generated $root '80000' '96' '32'] 'period must'
    refuse [$exe capacity $root] 'usage'
    let invalid = [
        ($packet | update qualification_evidence true)
        ($packet | update comparison.design 'other')
        ($packet | update protocol_sha256 'changed')
        ($packet | update rows ($packet.rows | skip 1))
        ($packet | update rows.0.case.arm Both)
    ]
    for bad in $invalid {
        let value = $bad | to json -r
        $value | save -f --raw $manifest
        let why = if ($bad.rows | length) < 100 or $bad.rows.0.case.arm != Control {'incomplete capacity staircase'} else {'wrong benchmark'}
        refuse ($verify ++ [($value | hash sha256) ($dir | path join failed)]) $why
    }
    $bytes | save -f --raw $manifest
    let changes = [
        [id name file field value reason];
        [0 lost_arrival trace offers.1.id 0 'invalid timing']
        [0 missing_useful trace offers.0.bytes 1 'invalid timing']
        [0 retimed trace offers.1.due 0 'invalid timing']
        [0 bad_clock trace offers.2.ack 0 'invalid timing']
        [0 subscriber trace offers.1.trace.positions.1 1 'invalid timing']
        [0 wrong_answers trace offers.2.trace.digest forged 'different clocks']
        [0 unserved trace isolated_refused false 'incomplete timed']
        [0 gap trace transfers.1.window.before 0 'invalid replica']
        [0 audit trace audits.69.progress.audited_through 0 'ledger audit gap']
        [0 vote trace offers.1.foreground.service.0 1 'unreconciled service']
        [0 policy detail controls.old_grant_refused false 'missing membership']
        [0 census detail inventory.versions 1 'different history']
        [0 replay history 11.verdict Committed 'wrong chronology']
        [0 write history 24.receipt.sequence 1 'outcome differs']
        [0 erase history 157.intent.request.id 1 'outcome differs']
        [0 generation seal config.generation 1 'wrong final seal']
        [1 installs trace transfers.5.window.publication.catalog_commits 0 'invalid replica']
        [2 unpaid trace offers.1.flush.end 0 'unpaid installation']
        [2 lag trace offers.4.flush.voters.0.debt 0 'wrong serving frontier']
        [3 mixed trace offers.1.flush.voters.1.through 1 'wrong serving frontier']
    ]
    let tests = $changes | each {|x|
        let cell = $root | path join ($arms | get $x.id)
        let file = $cell | path join $"($x.file).json"
        let receipt = $cell | path join receipt.json
        let raw = open --raw $file
        let old = open --raw $receipt
        let field = $x.field | split row '.' | each {|k|if $k =~ '^\d+$' {$k | into int} else {$k}} | into cell-path
        let parsed = $raw | from json
        assert (($parsed | get $field) != $x.value)
        let new = $parsed | update $field $x.value | to json -r
        $new | save --raw -f $file
        refuse ($verify ++ [$expected ($dir | path join $"fixed-($x.name)")]) $"changed ($x.file)"
        let col = if $x.file == trace {'raw'} else {$x.file}
        let row = $packet.rows | get $x.id | update $col ($new | hash sha256)
        $row | to json -r | save --raw -f $receipt
        let revised = $packet | update rows ($packet.rows | update $x.id $row) | to json -r
        $revised | save --raw -f $manifest
        let why = if $col == history {'load changed logical answers'} else {$x.reason}
        refuse ($verify ++ [($revised | hash sha256) ($dir | path join $"rebound-($x.name)")]) $why
        $bytes | save --raw -f $manifest
        $old | save --raw -f $receipt
        $raw | save --raw -f $file
        $x.name
    }
    let db = $root | path join $arms.0 backup members learner ledger store.qdb
    let moved = $dir | path join archived
    mv $db $moved
    0x[55 aa 11] | save --raw $db
    refuse ($verify ++ [$expected ($dir | path join corrupt)]) 'verify member learner ledger'
    rm $db
    mv $moved $db
    for f in $files {
        let diff = ^timeout -k 5s 60s diff -qr ($original | path join $f) ($root | path join $f) | complete
        assert ($diff.exit_code == 0) $diff.stdout
    }
    {schema:'qoredb-capacity/controls/v1' anchor:$expected tests:$tests fixed:($tests | length)
        rebound:($tests | length) rejected:(13 + 2 * ($tests | length))} | to json -r
}
