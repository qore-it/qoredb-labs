#!/usr/bin/env nu
# Independent replay and price check for the Branches 008 trace.
# Usage: nu tools/branches-evidence.nu <cargo-stdout-log> <fresh-directory>
use std assert

const footer = "branches-complete: 3 histories, 24 cells"
const gate_us = 250000
const gate_frames = 4194304
const history_plans = [Delta Roots Adaptive]
const recovery_fields = [
    catalog_bytes closes copied_bytes decoded fences
    fetched_bytes gets lookups object_bytes puts
]

def expected-cells [] {
    mut cells = []
    mut shift = 0
    for children in [2 6] {
        for keys in [1 6] {
            for reads in [1 6] {
                for j in 0..2 {
                    let plan = ($history_plans | get (($shift + $j) mod 3))
                    $cells = ($cells | append {plan:$plan, children:$children, keys:$keys, reads:$reads})
                }
                $shift += 1
            }
        }
    }
    $cells
}

def trace-lines [text: string] {
    let lines = ($text | ansi strip | lines)
    let failed = ($lines | where {|l|
        [
            ($l =~ 'test result: FAILED')
            ($l =~ '^failures:$')
            ($l | str starts-with 'error: test failed')
        ] | any {|x| $x}
    })
    assert (($failed | length) == 0) $"log reports a failed suite: ($failed | to nuon)"
    $lines
}

def kind-rows [lines: list<string>, prefix: string] {
    $lines | enumerate | where {|e| $e.item | str starts-with $prefix} | each {|e|
        assert ($e.item | str starts-with $"($prefix) ") $"truncated ($prefix) record"
        let raw = ($e.item | str replace --regex $"^($prefix) " '' | str trim)
        {index: $e.index, raw: $raw, row: ($raw | from json)}
    }
}

def parse-trace [text: string] {
    let lines = (trace-lines $text)
    let histories = (kind-rows $lines "branch-history")
    let cells = (kind-rows $lines "branch-cell")
    let feet = ($lines | enumerate | where {|e| $e.item | str starts-with 'branches-complete:'})
    assert (($histories | length) == 3) $"expected 3 histories, got ($histories | length)"
    assert (($cells | length) == 24) $"expected 24 cells, got ($cells | length)"
    assert (($feet | length) == 1) $"expected exactly one completion footer, got ($feet | length)"
    assert ($feet.0.item == $footer)
    assert ($histories.2.index < $cells.0.index and $cells.23.index < $feet.0.index) "interleaved or incomplete comparison"
    assert (($histories | each {|h| $h.row.plan}) == $history_plans) "history plan order"
    {histories: $histories, cells: $cells}
}

# Reconstruct the postings without using the emitted row or byte counters.
def block-size [children:int, keys:int, step:int, writing:list] {
    mut docs = {}
    mut terms = {}
    mut postings = []
    for key in $writing {
        let changed = if $keys == 1 {
            if $key == 0 { $step } else { -1 }
        } else if $key <= $step { $key } else { -1 }
        let at = $children + 2 + $changed
        let info = if $changed < 0 {
            {id:{transaction:1,ordinal:$key},previous:null,time:10,length:3}
        } else {
            let previous = if $keys == 1 and $changed > 0 {
                {transaction:($at - 1),ordinal:0}
            } else { {transaction:1,ordinal:$key} }
            {id:{transaction:$at,ordinal:0},previous:$previous,time:(100 + $changed),length:3}
        }
        let term = if $changed < 0 { $"seed($key)" } else { $"now($changed)" }
        $docs = ($docs | merge {($key | into string):$info})
        $terms = ($terms | insert $term [[$key 1]])
        $postings = ($postings | append [[$key 1]])
    }
    let n = ($writing | length)
    let index = ($terms | merge {red:$postings,blue:$postings})
    {tile:0,docs:$docs,terms:$index,live:$n,length:(3 * $n)} | to json -r | str length -b
}

def reconstruct [plan: string, children: int, keys: int, reads: int] {
    mut delta: list<int> = []
    mut out = []
    for i in 0..5 {
        let key = ($i mod $keys)
        let probes = 1 + (if ($delta | length) > 0 { 1 } else { 0 })
        let over = (($delta | append $key) | uniq)
        let extra = 6 - ($over | length)
        let heat = if $i == 0 { 0 } else { $reads }
        let full = ($extra == 0) or ($plan == "Roots") or (($plan == "Adaptive") and ($heat > $extra))
        let rows = if $full { 6 } else { ($over | length) }
        let bytes = (block-size $children $keys $i (if $full { [0 1 2 3 4 5] } else { $over }))
        let changed = ((0..$i) | each {|j| $j mod $keys} | uniq)
        let seeded = ([0 1 2 3 4 5] | any {|s| $s not-in $changed})
        let groups = ($changed | length) + (if $seeded { 1 } else { 0 })
        let read_probes = if $full { 1 } else { 2 }
        $out = ($out | append {
            position: ($children + $i + 2), key: $key, probes: $probes,
            base_writes: (if $full { 1 } else { 0 }),
            delta_writes: (if $full { 0 } else { 1 }),
            rows: $rows, postings: (3 * $rows), bytes:$bytes
            search_probes: ($reads * $read_probes),
            candidates: (6 * $reads),
            groups: ($reads * $groups),
            fragments: (2 * $reads * $groups)
        })
        $delta = if $full { [] } else { $over }
    }
    $out
}

def check-history [h: record] {
    assert ($h.plan in $history_plans) "history plan"
    assert ($h.through == 14) "history logical position"
    assert ($h.original == [[1 20 31] [2 40 69]]) "history initial rank"
    assert ($h.reversed == [[2 152 207] [1 76 104]]) "history reversed rank"
    assert (($h.order | length) == 2 and ($h.order | sort) == [6 7]) "concurrent order is not a permutation"
    let k = $h.checks
    assert ($k.views == 14 and $k.points == 350 and $k.pages == 390) "selection checks"
    assert ($k.hits == 286 and $k.feed_pages == 112 and $k.events == 34) "page and feed checks"
    assert ($k.empty_continuations == 70) "empty continuations"
    assert (($h.recovery | length) == 4) "four bounded recoveries"
    for w in $h.recovery {
        for field in $recovery_fields { assert (($w | get $field | describe) == "int") $"recovery field ($field)" }
        assert ($w.decoded >= 0 and $w.decoded <= 8) "recovery decoded bound"
        assert ($w.lookups >= 0 and $w.lookups <= 4) "recovery lookup bound"
        assert ($w.gets >= 0 and $w.gets <= 2) "recovery fetch bound"
        assert ($w.closes >= 0 and $w.closes <= 1) "recovery close bound"
        assert ($w.catalog_bytes >= 0 and $w.catalog_bytes <= 4 * 1024 * 1024) "recovery catalog bound"
        assert ($w.fetched_bytes >= 0 and $w.fetched_bytes <= 4 * 1024 * 1024) "recovery fetch bytes bound"
        for field in [copied_bytes fences object_bytes puts] {
            assert (($w | get $field) == 0) $"recovery must not ($field)"
        }
    }
    assert (($h.recovery | get decoded) == [1 1 1 1] and ($h.recovery | get closes) == [0 1 0 0])
    assert (($h.recovery | get gets) == [1 2 2 1] and ($h.recovery | get lookups) == [4 4 4 4])
    assert ($h.rebuild.rebuild_groups == 2 and $h.rebuild.fetched_groups == 2) "one latest group per changed key"
    let full = ($h.plan == "Roots")
    assert ($h.rebuild.blocks == 2 and $h.rebuild.rows == (if $full {3} else {2})) "rebuild work"
    assert ($h.rebuild.probes == 1 and $h.rebuild.candidates == 0)
    assert ($h.rebuild.postings == (if $full {4} else {3}))
    assert ($h.rebuild_service_us > 0) "rebuild service time"
}

def check-cell [c: record, want: record] {
    assert (($c.plan == $want.plan) and ($c.children == $want.children) and ($c.keys == $want.keys) and ($c.reads == $want.reads)) "cell identity"
    assert ($c.children in [2 6] and $c.keys in [1 6] and $c.reads in [1 6]) "frozen profile"
    assert ($c.fork_blocks == 0) "materialised a block at fork"
    assert ($c.fork_frames > 0 and $c.setup_frames > 0)
    assert (($c.fork_us | length) == $c.children) "fork timing count"
    assert ($c.fork_us | all {|t| $t > 0}) "fork timing"
    assert ($c.setup_us > 0) "setup timing"
    assert (($c.before | length) == 3 and ($c.after | length) == 3) "three stores"
    assert (($c.before | get store_id | uniq | length) == 3) "distinct store identities"
    assert (($c.before | get head) == [(3 + $c.children) 2 (2 + $c.children)])
    assert (($c.before | get events) == [(18 + 5 * $c.children) 2 (2 + $c.children)])
    for i in 0..2 {
        let b = ($c.before | get $i)
        let a = ($c.after | get $i)
        assert ($a.recovery_mode == "allocator_snapshot" and $b.recovery_mode == $a.recovery_mode)
        assert ($a.store_id == $b.store_id) "store identity changed"
        assert ($a.head >= $b.head and $a.events >= $b.events) "store counters regressed"
        assert ($a.logical_payload_bytes >= $b.logical_payload_bytes) "logical payload regressed"
        assert ($a.stored_frame_bytes >= $b.stored_frame_bytes) "stored frames regressed"
    }
    let frames = ([0 1 2] | each {|i|
        ($c.after | get $i).stored_frame_bytes - ($c.before | get $i).stored_frame_bytes
    } | math sum)
    assert ($c.frames == $frames) "reported frame growth"
    assert ((($c.after | get 0).head - ($c.before | get 0).head) == 6) "publisher head growth"
    assert ((($c.after | get 0).events - ($c.before | get 0).events) == 42) "publisher event growth"
    for i in [1 2] {
        assert ((($c.after | get $i).head - ($c.before | get $i).head) == 6) "sibling owner head growth"
        assert ((($c.after | get $i).events - ($c.before | get $i).events) == 6) "sibling owner event growth"
    }
    let steps = $c.steps
    assert (($steps | length) == 6) "six hot updates"
    let owners = (1..2 | each {|i|
        ($c.after | get $i).logical_payload_bytes - ($c.before | get $i).logical_payload_bytes
    } | math sum)
    assert ($owners == ($steps | get publisher.object_bytes | math sum)) "owner payload bytes"
    let expect = (reconstruct $c.plan $c.children $c.keys $c.reads)
    for e in ($steps | enumerate) {
        let s = $e.item
        let w = ($expect | get $e.index)
        assert ($s.key == $w.key and $s.position == $w.position) "step identity"
        assert ($s.position == (($steps | get 0).position + $e.index)) "step positions"
        assert ($s.ack_us > 0) "ack timing"
        assert (($s.search_us | length) == $c.reads) "search timing count"
        assert ($s.search_us | all {|t| $t > 0}) "search timing"
        assert ($s.write.probes == $w.probes) "write probes including prior delta"
        assert ($s.write.base_writes == $w.base_writes) "base route"
        assert ($s.write.delta_writes == $w.delta_writes) "delta route"
        assert (($s.write.base_writes + $s.write.delta_writes) == 1) "one route per block"
        assert ($s.write.blocks == 1) "one changed block per hot write"
        assert ($s.write.rows == $w.rows) "indexed rows"
        assert ($s.write.postings == $w.postings and $s.write.postings == 3 * $s.write.rows) "postings"
        assert ($s.write.candidates == 0 and $s.write.fetched_groups == 0 and $s.write.rebuild_groups == 0) "write-only index work"
        assert ($s.write.block_bytes == $w.bytes) $"block bytes ($s.write.block_bytes) vs ($w.bytes)"
        assert ($s.publisher.closes == 1 and $s.publisher.puts == 2 and $s.publisher.gets == 0)
        assert ($s.publisher.catalog_bytes > $s.write.block_bytes and $s.publisher.object_bytes > 0)
        assert ($s.publisher.lookups == 6 + $w.probes)
        assert ($s.search_candidates == $w.candidates) "six candidates per read"
        assert ($s.search_probes == $w.search_probes and $s.search_probes <= 2 * $c.reads) "search probes"
        assert ($s.fetched_groups == $w.groups) "owner group fetches"
        assert ($s.fetched_fragments == $w.fragments and $s.fetched_fragments == 2 * $s.fetched_groups) "two fragments per group"
    }
    let max_ack = ($steps | get ack_us | math max)
    let max_query = ($steps | each {|s| $s.search_us} | flatten | math max)
    assert ($c.max_ack == $max_ack and $c.max_query == $max_query) "reported maxima"
    let pass = ($frames <= $gate_frames) and ($max_ack <= $gate_us) and ($max_query <= $gate_us)
    assert ($c.pass == $pass) "reported gate result"
}

def cost-row [c: record] {
    let rows = ($c.steps | get write.rows | math sum)
    let postings = ($c.steps | get write.postings | math sum)
    let bytes = ($c.steps | get write.block_bytes | math sum)
    let writes = ($c.steps | get write.probes | math sum)
    let searches = ($c.steps | get search_probes | math sum)
    let gets = ($c.steps | get fetched_fragments | math sum)
    let extra_write = $writes - 6
    let extra_search = $searches - 6 * $c.reads
    assert ($extra_write >= 0 and $extra_search >= 0) "probe subtraction"
    {
        plan: $c.plan, children: $c.children, keys: $c.keys, reads: $c.reads,
        rows: $rows, sum_postings: $postings, block_bytes: $bytes,
        write_probes: $writes, search_probes: $searches, owner_gets: $gets,
        score1: ($rows + $extra_write + $extra_search),
        score4: ($rows + 4 * ($extra_write + $extra_search)),
        max_ack_us: $c.max_ack, max_query_us: $c.max_query,
        frames: $c.frames, pass: $c.pass,
    }
}

def profile-summary [costs: list<record>] {
    $costs | group-by {|c| $"($c.children)/($c.keys)/($c.reads)"} | items {|key, rows|
        let d = ($rows | where {|x| $x.plan == "Delta"} | get 0)
        let r = ($rows | where {|x| $x.plan == "Roots"} | get 0)
        let a = ($rows | where {|x| $x.plan == "Adaptive"} | get 0)
        let cheap1 = ([[plan score]; [Delta $d.score1] [Roots $r.score1] [Adaptive $a.score1]] | where {|x| $x.score == ([$d.score1 $r.score1 $a.score1] | math min)} | get plan | str join "+")
        let cheap4 = ([[plan score]; [Delta $d.score4] [Roots $r.score4] [Adaptive $a.score4]] | where {|x| $x.score == ([$d.score4 $r.score4 $a.score4] | math min)} | get plan | str join "+")
        {
            children: $d.children, keys: $d.keys, reads: $d.reads,
            delta1: $d.score1, roots1: $r.score1, adaptive1: $a.score1, cheap1: $cheap1,
            delta4: $d.score4, roots4: $r.score4, adaptive4: $a.score4, cheap4: $cheap4,
        }
    } | sort-by children keys reads
}

# Post-run ceiling only. Enumerate six physical choices; charge the next
# writer for a retained delta as well as each of this step's searches.
def bounds [profiles:list] {
    $profiles | each {|row|
        [1 4] | each {|price|
            let paths = (0..63 | each {|bits|
                mut cost = 0
                mut since_base = 0
                for i in 0..5 {
                    if $since_base != 0 { $cost += $price }
                    let d = if $row.keys == 1 { 1 } else { $since_base + 1 }
                    if $d == 6 or ($bits | bits and (1 | bits shl $i)) != 0 {
                        $cost += 6
                        $since_base = 0
                    } else {
                        $cost += $d + $price * $row.reads
                        $since_base += 1
                    }
                }
                {cost:$cost, including_next:($cost + (if $since_base == 0 {0} else {$price}))}
            })
            let delta = ($row | get $"delta($price)")
            let roots = ($row | get $"roots($price)")
            assert ($paths.0.cost == $delta and $paths.63.cost == $roots)
            let adaptive = if $row.reads == 1 { $paths.0.cost } else { $paths.62.cost }
            assert ($adaptive == ($row | get $"adaptive($price)"))
            {
                children:$row.children, keys:$row.keys, reads:$row.reads, price:$price
                fixed:([$delta $roots] | math min), adaptive:$adaptive
                best:($paths | get cost | math min), including_next:($paths | get including_next | math min)
            }
        }
    } | flatten
}

def main [log: path, output: path, --recorded] {
    assert (not ($output | path exists)) "use a fresh output directory"
    let parsed = (parse-trace (open --raw $log))
    for h in $parsed.histories { check-history $h.row }
    let expected = (expected-cells)
    for e in ($parsed.cells | enumerate) { check-cell $e.item.row ($expected | get $e.index) }
    let costs = ($parsed.cells | each {|c| cost-row $c.row})
    let raw = (($parsed.histories | each {|h| $h.raw}) | append ($parsed.cells | each {|c| $c.raw}))
    let cases = (($raw | str join (char newline)) + (char newline))
    if $recorded {
        let note = (open docs/research/branches-008.json)
        assert ((open --raw docs/research/branches-protocol.md | hash sha256) == $note.change.plan_sha256)
        assert (($cases | hash sha256) == $note.evidence_sha256) "changed recorded evidence"
    }
    let profiles = (profile-summary $costs)
    let hindsight = (bounds $profiles)
    mkdir $output
    $cases | save ($output | path join "cases.ndjson")
    $costs | to tsv | save ($output | path join "costs.tsv")
    $hindsight | to tsv | save ($output | path join "bounds.tsv")

    let misses = ($costs | where {|c| not $c.pass})
    let delta1 = ($profiles | where {|p| $p.cheap1 | str contains "Delta"} | length)
    let roots1 = ($profiles | where {|p| $p.cheap1 | str contains "Roots"} | length)
    let roots4 = ($profiles | where {|p| $p.cheap4 | str contains "Roots"} | length)
    let adapt_win = ($profiles | where {|p|
        [
            ($p.adaptive1 < ([$p.delta1 $p.roots1] | math min))
            ($p.adaptive4 < ([$p.delta4 $p.roots4] | math min))
        ] | any {|x| $x}
    } | length)
    print $"histories=3 cells=24 checked pass=($costs | where {|c| $c.pass} | length) stated_misses=($misses | length)"
    print $"max_ack_us=($costs | get max_ack_us | math max) max_query_us=($costs | get max_query_us | math max) max_frames=($costs | get frames | math max)"
    print $"max_rebuild_us=($parsed.histories | get row.rebuild_service_us | math max) cases_sha256=($cases | hash sha256)"
    print "cheapest arm per profile at p=1:"
    print ($profiles | select children keys reads delta1 roots1 adaptive1 cheap1 | table)
    print "cheapest arm per profile at p=4:"
    print ($profiles | select children keys reads delta4 roots4 adaptive4 cheap4 | table)
    print $"p=1 Delta cheapest in ($delta1)/8 profiles, Roots cheapest in ($roots1)/8; p=4 Roots cheapest in ($roots4)/8."
    print $"Adaptive strictly cheaper than both fixed controls at either price: ($adapt_win)/8."
    if (($misses | length) > 0) {
        print "stored timing/growth misses (not rejected):"
        print ($misses | select plan children keys reads max_ack_us max_query_us frames | table)
    }
    print $"wrote ($output | path join "cases.ndjson") and ($output | path join "costs.tsv")"
}
