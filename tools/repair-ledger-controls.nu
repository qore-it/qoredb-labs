#!/usr/bin/env nu
use std assert
use repair-rates.nu verify-rates
use repair-bound.nu verify-bound

def refuses [name:string expected:string run:closure] {
    let why = try {do $run | ignore; ""} catch {|e| $e.msg}
    assert ($why | str contains $expected) $"($name): expected ($expected), got ($why)"
    {name:$name reason:$expected}
}

def main [data:path scratch:path] {
    assert (not ($scratch | path exists))
    mkdir $scratch
    let mix = $data | path join mix.json
    let rates = $data | path join rates.out
    let cut = $data | path join cut.out
    let bad = $scratch | path join changed.json
    let table = open --raw $rates | from json
    let cases = [
        [name why change];
        [read 'independent arithmetic' {|r| $r | update rows.0.read ($r.rows.0.read + 1)}]
        [audit 'independent arithmetic' {|r| $r | update rows.0.audit_overlap.0 ($r.rows.0.audit_overlap.0 + 1)}]
        [timing 'independent arithmetic' {|r| $r | update rows.0.timing (not $r.rows.0.timing)}]
        [screen 'independent arithmetic' {|r| $r | update rows.0.shared (not $r.rows.0.shared)}]
        [missing 'row count' {|r| $r | update rows ($r.rows | drop 1)}]
        [duplicate 'duplicate resources' {|r| $r | update rows.1 $r.rows.0}]
        [reorder 'repair-cost order' {|r| $r | update rows ($r.rows | reverse)}]
        [mix 'rates Mix digest' {|r| $r | update mix_sha256 "other"}]
        [protocol 'rates plan digest' {|r| $r | update plan_sha256 "other"}]
        [schema 'rates schema' {|r| $r | update schema "other"}]
    ]
    let results = $cases | each {|c|
        do $c.change $table | to json -r | save --raw -f $bad
        refuses $c.name $c.why {verify-rates $mix $bad}
    }
    ((open --raw $mix) + (char newline)) | save --raw -f $bad
    let changed = refuses "mix-byte" "Mix digest does not match" {verify-rates $bad $rates}
    let claims = open --raw $cut | from json
    let bounds = [min_bps sixths grid_bps] | each {|field|
        let path = [rows 0 $field] | into cell-path
        $claims | update $path 0 | to json -r | save --raw -f $bad
        let outcome = try {verify-bound $mix $rates $bad | ignore; true} catch {false}
        assert (not $outcome) $"accepted false ($field)"
        $field
    }
    {rates:($results | append $changed) bounds:$bounds} | to json -r
}
