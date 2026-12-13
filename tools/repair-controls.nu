#!/usr/bin/env nu
use std assert

def refusal [name:string args:list<string> message:string] {
    let r = (^timeout -k 5s 300s ...$args | complete)
    assert ($r.exit_code == 1 and ($r.stderr | str contains $message)) $"($name) unexpected response ($r.exit_code): ($r.stderr)"
    {name:$name code:$r.exit_code}
}

def main [data:path out:path --bins:path = "target/release"] {
    assert (not ($out | path exists)) "use a fresh output directory"
    let files = $data | path join physical files.json
    let original = open --raw $files
    let p = $original | from json
    assert (($p | to json -r) == $original) "cannot construct exact mutations"
    mkdir $out
    let binary = $bins | path join repair-study
    let file = $out | path join changed.json
    let bad = "case 0: evidence mismatch"
    let tests = [
        [name where change failure];
        [promote qualification_evidence true 'invalid controls']
        [missing cases.0 null 'case 0: evidence mismatch']
        [lost cases.0.cell.lost 3 $bad]
        [outsider cases.0.manifest_sha256 "wrong" $bad]
        [no-restart cases.0.signal 0 $bad]
        [waive-check cases.0.counts.resume_read 0 $bad]
        [false-sync cases.0.counts.repair_syncs 0 $bad]
        [stale cases.0.work.0.digest "other" $bad]
        [link cases.0.work.0.remote.1 0 $bad]
        [selection cases.0.work.0.masks.1 0 $bad]
        [spare cases.1.work.0.local 0 'case 1: evidence mismatch']
        [feed cases.0.service.5 null $bad]
        [policy cases.0.finished null $bad]
        [rank codes.0.report.any_two false 'wrong generator']
        [frontier codes.0.report.losses.0.frontier.0.counts.1 99 'wrong generator']
        [coverage checks null 'invalid controls']
    ]
    let rejected = ($tests | each {|t|
        let key = $t.where | split row '.' | each {|s| if $s =~ '^\d+$' {$s | into int} else {$s}} | into cell-path
        assert (($p | get $key) != $t.change)
        $p | update $key $t.change | to json -r | save --raw -f $file
        let scratch = $out | path join $t.name
        refusal $t.name [$binary review $file $scratch] $t.failure
    })
    let empty = $out | path join wrong-mix.json
    '{}' | save --raw $empty
    let prior = [
        (refusal 'cost' [($bins | path join repair-cost) $empty] 'Mix input digest mismatch')
        (refusal 'cut' [($bins | path join repair-cut) $empty] 'wrong Mix packet')
        (refusal 'clobber' [$binary $out] 'AlreadyExists')
        (refusal 'packet-clobber' [nu tools/repair-evidence.nu $data $out --bins $bins] 'use a fresh output directory')
    ]
    assert ((open --raw $files) == $original)
    {physical:$rejected prior:$prior} | to json -r
}
