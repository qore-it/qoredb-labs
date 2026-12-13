#!/usr/bin/env nu
use std assert

def refused [name:string args:list<string>] {
    let r = (^timeout -k 5s 300s ...$args | complete)
    assert ($r.exit_code == 1 and ($r.stderr | str length) > 0 and not ($r.stderr | str contains 'panicked')) $"unexpected response on ($name): ($r.exit_code) ($r.stderr)"
    {name:$name code:$r.exit_code}
}

def main [data:path scratch:path --bins:path = 'target/release'] {
    assert (not ($scratch | path exists)) "fresh scratch required"
    mkdir $scratch
    let mix = $data | path join mix.json
    let prior = $data | path join repair.json
    let pages = $data | path join pages.out
    let ledger = $data | path join ledger.ndjson
    let cost = $data | path join cost.out
    let wrong = $scratch | path join false.json
    let fake = $scratch | path join altered.ndjson
    let runner = $bins | path join topology-audit
    let manifest = open --raw $cost | from json
    let content = open --raw $ledger
    let original = $content | split row --number 2 (char newline)
    let first = $original.0 | from json
    assert ($first == ($first | to json -r | from json))
    let change = [
        [case path to];
        [claim timing (not $first.timing)]
        [lost-charge samples.0.read ($first.samples.0.read - 1)]
        [repair-link samples.0.link.0 0]
        [hot-write samples.0.target 0]
        [guard samples.0.query 200000000]
        [waive-reserve samples.0.blockers 0]
        [calendar samples.0.credit.0 0]
        [price samples.0.body 900000]
        [boundary limit 1]
        [one-more next null]
        [substitute layout 'Scalar8']
    ]
    let arithmetic = $change | each {|c|
        let k = $c.path | split row '.' | each {|s| if $s =~ '^\d+$' {$s | into int} else {$s}} | into cell-path
        assert (($first | get $k) != $c.to) $"mutation ($c.case) changed nothing"
        let line = $first | update $k $c.to | to json -r
        let raw = $line + (char newline) + $original.1
        $raw | save -f --raw $fake
        $manifest | update ledger_sha256 ($raw | hash sha256) | to json -r | save -f --raw $wrong
        refused $c.case [$runner $mix $prior $pages $fake $wrong]
    }
    $manifest | update oracle.0.limit 0 | to json -r | save -f --raw $wrong
    let other = [
        (refused 'bound' [$runner $mix $prior $pages $ledger $wrong])
        (refused 'prior' [$runner $mix $wrong $pages $ledger $cost])
        (refused 'mixed' [$runner $wrong $prior $pages $ledger $cost])
        (refused 'sizes' [$runner $mix $prior $wrong $ledger $cost])
        (refused 'clobber' [($bins | path join topology-cost) $mix $prior $pages $ledger])
        (refused 'proof-clobber' [($bins | path join topology-access) $scratch])
        (refused 'evidence-clobber' [nu tools/topology-evidence.nu $data $scratch --bins $bins])
    ]
    assert ((open --raw $ledger) == $content)
    {arithmetic:$arithmetic other:$other} | to json -r
}
