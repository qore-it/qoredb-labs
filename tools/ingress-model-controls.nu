#!/usr/bin/env nu
# Negative controls for the Ingress 021 model: every mutation must be rejected
# by a release checker (or make its join diverge), on a fresh scratch copy.
use std assert
use ingress-model-core.nu [sha-file]

def cell [field:string] {
    $field | split row '.' | each {|s| if $s =~ '^\d+$' { $s | into int } else { $s }} | into cell-path
}

def fresh [data:path] {
    let tmp = (^timeout 15s mktemp -d /tmp/opencode/ingress-model-control.XXXXXX | complete)
    assert ($tmp.exit_code == 0) $tmp.stderr
    let target = $tmp.stdout | str trim
    assert ($target =~ '^/tmp/opencode/ingress-model-control\.[A-Za-z0-9]{6}$')
    let files = [graph.out boundaries.out paths calendars mix.json ledger.ndjson topology.json prefix.json] |
        each {|name| $data | path join $name}
    let copy = (^timeout -k 5s 120s cp -r --reflink=auto ...$files $target | complete)
    assert ($copy.exit_code == 0) $"copy failed: ($copy.stderr)"
    $target
}

def mutate [file:path field:string value] {
    let old = (open --raw $file | from json | get (cell $field))
    assert ($old != $value) $"ineffective change to ($field)"
    open --raw $file | from json | update (cell $field) $value | to json -r | save --raw -f $file
}

def put [file:path field:string value] {
    open --raw $file | from json | update (cell $field) $value | to json -r | save --raw -f $file
}

def rebind-graph [data:path] {
    let graph = $data | path join graph.out
    let boundaries = $data | path join boundaries.out
    put $boundaries graph_sha256 (sha-file $graph)
}

def deny [name:string cmd:list needle:string] {
    let run = (^timeout -k 5s 120s ...$cmd | complete)
    assert ($run.exit_code == 1 and not ($run.stderr | str contains 'panicked')) $"($name): ($run.exit_code) ($run.stderr)"
    assert (($run.stderr | str contains $needle)) $"($name) failed differently: ($run.stderr)"
    $name
}

def add [held:list item:string] { $held | append $item }

export def model-controls [data:path bin:path] {
    assert ($data | path exists) $"missing data directory"
    let ledger = ($bin | path join ingress-ledger)
    let grade = ($bin | path join prefix-audit)
    assert (($ledger | path exists) and ($grade | path exists)) "missing release checker"
    mut held = []

    # Bypass: re-bind a proof whose witness no longer names a mandatory gate.
    let s1 = (fresh $data)
    let proof = $s1 | path join paths 0.json
    mutate $proof "2.omitted" 0
    put ($s1 | path join graph.out) "rows.0.proof_sha256" (sha-file $proof)
    rebind-graph $s1
    $held = (add $held (deny "bypass" [$ledger $s1 ($s1 | path join graph.out) ($s1 | path join paths)] "bad bypass challenge"))

    # Missing proof file.
    let s2 = (fresh $data)
    rm ($s2 | path join paths 42.json)
    $held = (add $held (deny "missing-proof" [$ledger $s2 ($s2 | path join graph.out) ($s2 | path join paths)] "incomplete graphs"))

    # Substituted proof: one receipt reused for a different graph.
    let s3 = (fresh $data)
    cp ($s3 | path join paths 0.json) ($s3 | path join paths 1.json)
    $held = (add $held (deny "substituted-proof" [$ledger $s3 ($s3 | path join graph.out) ($s3 | path join paths)] "invalid receipt or verdict"))

    # Missing timing calendar.
    let s4 = (fresh $data)
    rm ($s4 | path join calendars 7.json)
    $held = (add $held (deny "missing-calendar" [$grade ingress ($s4 | path join mix.json) ($s4 | path join graph.out) ($s4 | path join boundaries.out) ($s4 | path join calendars)] "incomplete calendars"))

    # Timing boundary raised by one nanosecond; reverse feasibility must object.
    let s5 = (fresh $data)
    let bound = (open --raw ($s5 | path join boundaries.out) | from json).rows.0.widths.0.limit.0
    mutate ($s5 | path join boundaries.out) "rows.0.widths.0.limit.0" ($bound + 1)
    $held = (add $held (deny "timing-boundary" [$grade ingress ($s5 | path join mix.json) ($s5 | path join graph.out) ($s5 | path join boundaries.out) ($s5 | path join calendars)] "optimistic worker price"))

    # Reverse absence: a schedule appears where the boundary says impossible.
    let s6 = (fresh $data)
    let calendar = $s6 | path join calendars 20.json
    let parsed = (open --raw $calendar | from json)
    let borrowed = $parsed.1.0.0
    put $calendar "1.0.2" $borrowed
    put ($s6 | path join boundaries.out) "rows.20.proof_sha256" (sha-file $calendar)
    $held = (add $held (deny "reverse-absence" [$grade ingress ($s6 | path join mix.json) ($s6 | path join graph.out) ($s6 | path join boundaries.out) ($s6 | path join calendars)] "invalid maximum"))

    # Forward witness tamper with the receipt hash re-bound.
    let s7 = (fresh $data)
    let calendar = $s7 | path join calendars 0.json
    let end = (open --raw $calendar | from json).1.0.0.end_ns
    mutate $calendar "1.0.0.end_ns" ($end + 1)
    put ($s7 | path join boundaries.out) "rows.0.proof_sha256" (sha-file $calendar)
    $held = (add $held (deny "witness-tamper" [$grade ingress ($s7 | path join mix.json) ($s7 | path join graph.out) ($s7 | path join boundaries.out) ($s7 | path join calendars)] "wrong witness totals"))

    # Causal Fill digest changed inside the boundary evidence.
    let s8 = (fresh $data)
    mutate ($s8 | path join boundaries.out) "rows.0.widths.0.fill.0.1" "0000000000000000000000000000000000000000000000000000000000000000"
    $held = (add $held (deny "causal-fill" [$grade ingress ($s8 | path join mix.json) ($s8 | path join graph.out) ($s8 | path join boundaries.out) ($s8 | path join calendars)] "changed causal schedule"))

    # Storage join validity: a boundary cut below the online Fill turns the join invalid.
    let s9 = (fresh $data)
    mutate ($s9 | path join boundaries.out) "rows.0.widths.0.limit.0" 0
    $held = (add $held (deny "join-bound" [$ledger $s9 ($s9 | path join graph.out) ($s9 | path join paths)] "invalid time bound"))

    # Storage source: one Array8/Uniform read figure changed in the ledger.
    let s10 = (fresh $data)
    let file = $s10 | path join ledger.ndjson
    let lines = (open --raw $file | lines)
    let target = ($lines | enumerate | where {|e|
        ($e.item | str contains '"Array8"') and ($e.item | str contains '"Uniform"')
    } | each {|e|
        let row = ($e.item | from json)
        if ($row.id == 2 and $row.pb == 2 and $row.slow == 100) { {index: $e.index row: $row} }
    } | compact | get 0)
    let changed = ($target.row | update (cell "samples.0.read") (($target.row.samples.0.read) + 1) | to json -r)
    let rebuilt = (($lines | enumerate | each {|e| if $e.index == $target.index { $changed } else { $e.item }} | str join "\n") + "\n")
    $rebuilt | save --raw -f $file
    $held = (add $held (deny "storage-ledger" [$ledger $s10 ($s10 | path join graph.out) ($s10 | path join paths)] "changed historical observation"))

    # Storage work source: the bulk count that prices the extra summary traffic.
    let s11 = (fresh $data)
    mutate ($s11 | path join mix.json) "primary.timing.rows.2.case.bulk" 8
    $held = (add $held (deny "storage-source" [$ledger $s11 ($s11 | path join graph.out) ($s11 | path join paths)] "changed historical observation"))

    # Service formula: a graph price changed with its manifest re-bound.
    let s12 = (fresh $data)
    let time = (open --raw ($s12 | path join graph.out) | from json).rows.0.times.0
    mutate ($s12 | path join graph.out) "rows.0.times.0" ($time + 1)
    rebind-graph $s12
    $held = (add $held (deny "service-formula" [$ledger $s12 ($s12 | path join graph.out) ($s12 | path join paths)] "price mismatch graph 0"))

    # Prior material changed: the predecessor bound must notice.
    let s13 = (fresh $data)
    mutate ($s13 | path join prefix.json) "critical.bulk_limit_ns" 13895
    $held = (add $held (deny "prior-binding" [$ledger $s13 ($s13 | path join graph.out) ($s13 | path join paths)] "changed historical observation"))

    [$s1 $s2 $s3 $s4 $s5 $s6 $s7 $s8 $s9 $s10 $s11 $s12 $s13]
    | each {|d| rm -r $d}
    $held
}
