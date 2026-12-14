# Tests for the independent Splice 022 audit.
# Run from the repository root: nu tools/splice-audit-tests.nu [--data DIR]
use std assert
use ./splice-audit-cover.nu *
use ./splice-audit.nu [hot fields]

# Leaf-level cover: same canonical rules, no path skipping, fully enumerated.
def naive-prune [edits:list lo:int hi:int len:int page:int] {
    let start = $lo * $page
    let stop = ([($hi * $page) $len] | math min)
    let size = $stop - $start
    let hits = ($edits | where {|e| $e.at + $e.remove > $start and $e.at < $stop })
    if ($hits | length) == 0 {
        [{start:$start len:$size kind:"Keep"}]
    } else if ($hits | where {|e| $e.at <= $start and $e.at + $e.remove >= $stop } | length) > 0 {
        [{start:$start len:$size kind:"Drop"}]
    } else if ($hi - $lo) >= 2 {
        let left = ($hi - $lo) // 2
        (naive-prune $edits $lo ($lo + $left) $len $page) | append (naive-prune $edits ($lo + $left) $hi $len $page)
    } else {
        [{start:$start len:$size kind:"Open"}]
    }
}

def naive-price [len:int page:int edits:list] {
    let leaves = (($len + $page - 1) // $page)
    let retained = $len - ($edits | each {|e| $e.remove } | math sum)
    let frontier = if $retained == 0 { [] } else { naive-prune $edits 0 $leaves $len $page }
    let inserted = ($edits | each {|e| $e.insert } | math sum)
    let command = 96 + 12 * ($edits | length) + $inserted
    mut at = 0
    mut slot = 0
    mut kinds = []
    for e in $edits {
        while $at < $e.at {
            let s = ($frontier | get $slot)
            if $s.start + $s.len <= $at { $slot = $slot + 1 } else {
                let next = ([$e.at ($s.start + $s.len)] | math min)
                $kinds = ($kinds | append (if $s.kind == "Keep" and $s.start == $at { "Reuse" } else { "Slice" }))
                $at = $next
            }
        }
        if $e.insert > 0 { $kinds = ($kinds | append "Literal") }
        $at = $e.at + $e.remove
    }
    while $at < $len {
        let s = ($frontier | get $slot)
        if $s.start + $s.len <= $at { $slot = $slot + 1 } else {
            let next = ([$len ($s.start + $s.len)] | math min)
            $kinds = ($kinds | append (if $s.kind == "Keep" and $s.start == $at { "Reuse" } else { "Slice" }))
            $at = $next
        }
    }
    {
        opened:($frontier | where kind == Open | each {|s| $s.len } | append 0 | math sum)
        kept:($frontier | where kind == Keep | each {|s| $s.len } | append 0 | math sum)
        dropped:($frontier | where kind == Drop | each {|s| $s.len } | append 0 | math sum)
        proof:(($frontier | where kind == Open | each {|s| 4 + $s.len } | append 0 | math sum)
            + 48 * ($frontier | where kind != Open | length))
        old_merges:([0 (($frontier | length) - 1)] | math max)
        new_merges:(($kinds | length) - 1)
        new_nodes:(($kinds | length) - 1 + ($kinds | where $it != "Reuse" | length))
        command:$command
    }
}

def small-edits [] {
    [
        [{at:0 remove:1 insert:1}]
        [{at:1 remove:0 insert:2}]
        [{at:2 remove:3 insert:1}]
        [{at:0 remove:1 insert:1} {at:4 remove:2 insert:3}]
        [{at:1 remove:0 insert:1} {at:3 remove:1 insert:1} {at:6 remove:0 insert:1}]
        [{at:0 remove:8 insert:9}]
    ]
}

def cover-tests [] {
    mut checked = 0
    for len in [3 4 7 8 9 16 17 32 33 64] {
        for page in [1 2 3 4 5 7 8 16 32 64] {
            if $page > $len { continue }
            for edits in (small-edits) {
                if ($edits | where {|e| $e.at + $e.remove > $len } | length) > 0 { continue }
                let p = (price $len $page $edits)
                let n = (naive-price $len $page $edits)
                for f in [opened_bytes kept proof_bytes old_merges new_merges new_nodes command_bytes] {
                    let mine = match $f {
                        opened_bytes => $p.opened_bytes
                        kept => $p.inherited_bytes
                        proof_bytes => $p.proof_bytes
                        old_merges => $p.old_merges
                        new_merges => $p.new_merges
                        new_nodes => $p.new_nodes
                        command_bytes => $p.command_bytes
                    }
                    let theirs = match $f {
                        opened_bytes => $n.opened
                        kept => $n.kept
                        proof_bytes => $n.proof
                        old_merges => $n.old_merges
                        new_merges => $n.new_merges
                        new_nodes => $n.new_nodes
                        command_bytes => $n.command
                    }
                    assert ($mine == $theirs) $"($f) at len ($len) page ($page)"
                }
                if ($len - ($edits | each {|e| $e.remove } | math sum)) > 0 {
                    assert ($n.opened + $n.kept + $n.dropped == $len) "every byte is opened, kept or dropped"
                }
                assert ($n.kept <= ($len - ($edits | each {|e| $e.remove } | math sum))) "kept bytes are retained"
                assert ($p.body_hashed >= $p.opened_bytes) "old and new folds"
                assert ($p.site_ns > 0 and $p.zero_ns >= $p.site_ns) "positive work"
                assert ($p.workspace_bytes == (3 * ($p.proof_bytes + 64 * ($p.new_nodes + $p.old_merges)))) "workspace"
                assert ($p.zero_ns == ($p.site_ns + ([$p.proof_bytes $p.command_bytes] | math max))) "binding and wire clock"
                $checked = $checked + 1
            }
        }
    }
    $checked
}

# Every depth-bounded tree shape, as the Rust field test enumerates them.
def shapes [d:int] {
    let direct = [[$d]]
    if $d >= 4 { return $direct }
    let children = (shapes ($d + 1))
    let n = ($children | length)
    let combos = (0..($n * $n - 1) | each {|k|
        let a = ($children | get ($k // $n))
        let b = ($children | get ($k mod $n))
        ([$a $b] | flatten)
    })
    ([$direct $combos] | flatten)
}

def cap [records:int row_bytes:int depth:int flight:int] {
    (1..$row_bytes | where {|b| (band-ns $records $row_bytes $b $depth $flight) <= $LIMIT_NS } | length)
}

def field-tests [] {
    mut checked = 0
    for row_bytes in [1 7 16 63 127 390 904 1056 12500] {
        for flight in [0 250 1000 5000 12000] {
            let search = (field-search 8 $row_bytes 4 $flight)
            let caps = (0..4 | each {|d| cap 8 $row_bytes $d $flight })
            let forms = (shapes 0)
            let oracle = ($forms | where {|v| ($v | length) <= $row_bytes }
                | each {|v|
                    let widths = ($v | each {|d| $caps | get $d })
                    let sum = ($widths | math sum)
                    let misses = ($widths | where $it == 0 | length)
                    if $misses > 0 { ([($sum) ($row_bytes - $misses)] | math min) } else if $sum >= $row_bytes { $row_bytes } else { $sum - ($widths | math min) }
                } | math max)
            assert ($search.covered == $oracle) $"tree oracle at ($row_bytes) ($flight)"
            assert (($search.tree | each {|b| $b.len } | math sum) == $row_bytes) "tree covers the record"
            $checked = $checked + 1
        }
    }
    for n in 1..13 {
        for records in [1 3 8] {
            for flight in [0 1000 5000] {
                let search = (field-search $records $n 4 $flight)
                assert ($search.covered == (brute $records $n 4 $flight 0 $n)) $"exhaustive split at ($n) ($records) ($flight)"
                $checked = $checked + 1
            }
        }
    }
    $checked
}

def brute [records:int n:int maxd:int flight:int d:int len:int] {
    if (band-ns $records $n $len $d $flight) <= $LIMIT_NS { return $len }
    if $d == $maxd { return 0 }
    mut best = 0
    for i in 1..($len - 1) {
        let total = (brute $records $n $maxd $flight ($d + 1) $i) + (brute $records $n $maxd $flight ($d + 1) ($len - $i))
        if $total > $best { $best = $total }
    }
    $best
}

def main [--data:path] {
    let covers = (cover-tests)
    let fields_n = (field-tests)
    mut record = {schema:"qoredb-splice/audit/tests/v1" cover_cases:$covers field_cases:$fields_n}
    if $data != null {
        let h = (hot $data)
        assert (($h.partitions | length) == 2) "two partitions"
        assert (($h.variants | length) == 20) "twenty variants"
        assert (($h.checks.fill_subset_offline) == 8960) "every Fill mask is a subset"
        let total_model = ($h.partitions | each {|p| $p.arms.Pipeline.model + $p.arms.Mixed.model + $p.arms.Turn.model + $p.arms.Fill.model } | math sum)
        assert ($total_model > 0) "contract fits present"
        let f = (fields $data)
        assert (($f.rows | length) == 4 and $f.exercise_checks > 0) "field rows"
        assert ($f.uniform.widths == 99999 and $f.uniform.fits == [0 0]) "uniform sweep"
        $record = ($record | merge {hot_partitions:($h.partitions | length) fields_rows:($f.rows | length) exercise_checks:$f.exercise_checks uniform_widths:$f.uniform.widths})
    }
    $record
}
