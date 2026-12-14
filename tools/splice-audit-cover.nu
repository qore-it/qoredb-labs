# Canonical splice cover, price and field-band arithmetic, mirroring
# crates/goals/src/splice/{cover,plan,fields}.rs without running them.
use std assert

export const LIMIT_NS = 13896
export const BASE = 100000
export const POSTAGE_NS = 160
export const SUMMARY_BYTES = 48
export const HEADER_BYTES = 96

# Shape edits in original base coordinates: at, remove, insert (literal length).
export def edits [shape:string] {
    match $shape {
        Dot => [{at:4097 remove:1 insert:1}]
        Shift => [{at:1 remove:0 insert:1} {at:99999 remove:1 insert:0}]
        Scatter => (0..7 | each {|i| {at:(17 + 12500 * $i) remove:1 insert:1}})
        Block => [{at:4096 remove:4096 insert:4096}]
        Fresh => [{at:0 remove:100000 insert:100000}]
        _ => (error make {msg:$"unknown splice shape ($shape)"})
    }
}

export def leaf-ns [bytes:int] { (($bytes + 1) // 2) + 32 + 128 }

# Exact price of editing `len` bytes at `page` width, as plan.rs prints it.
export def price [len:int page:int edits:list] {
    assert ($page >= 1 and $page <= 16777216 and $len >= 1 and $len <= 16777216) "invalid base or page"
    let inserted = ($edits | each {|e| $e.insert} | math sum)
    let removed = ($edits | each {|e| $e.remove} | math sum)
    let after = $len - $removed + $inserted
    let command = 96 + 12 * ($edits | length) + $inserted
    let leaves = (($len + $page - 1) // $page)
    mut frontier = []
    if ($len - $removed) != 0 {
        mut stack = [{lo:0 hi:$leaves}]
        while ($stack | length) > 0 {
            let node = ($stack | last)
            $stack = ($stack | take (($stack | length) - 1))
            let start = $node.lo * $page
            let stop = ([($node.hi * $page) $len] | math min)
            let size = $stop - $start
            mut i = 0
            mut hit = -1
            while $i < ($edits | length) and $hit < 0 {
                let e = ($edits | get $i)
                if $e.at + $e.remove > $start { $hit = $i } else { $i = $i + 1 }
            }
            if $hit < 0 or ($edits | get $hit).at >= $stop {
                $frontier = ($frontier | append {start:$start len:$size kind:"Keep"})
            } else if ($edits | get $hit).at <= $start and ($edits | get $hit).at + ($edits | get $hit).remove >= $stop {
                $frontier = ($frontier | append {start:$start len:$size kind:"Drop"})
            } else if ($node.hi - $node.lo) >= 2 {
                let left = ($node.hi - $node.lo) // 2
                $stack = ($stack | append {lo:($node.lo + $left) hi:$node.hi} | append {lo:$node.lo hi:($node.lo + $left)})
            } else {
                $frontier = ($frontier | append {start:$start len:$size kind:"Open"})
            }
        }
    }
    mut jobs = []
    for e in $edits {
        $jobs = ($jobs | append {kind:"stop" n:$e.at} | append {kind:"jump" n:($e.at + $e.remove)})
        if $e.insert > 0 { $jobs = ($jobs | append {kind:"lit" n:$e.insert}) }
    }
    $jobs = ($jobs | append {kind:"stop" n:$len})
    mut parts = []
    mut slot = 0
    mut at = 0
    for job in $jobs {
        if $job.kind == "jump" {
            $at = $job.n
        } else if $job.kind == "lit" {
            $parts = ($parts | append {kind:"Literal" len:$job.n})
        } else {
            while $at < $job.n {
                mut pick = -1
                while $pick < 0 and $slot < ($frontier | length) {
                    let c = ($frontier | get $slot)
                    if $c.start + $c.len > $at { $pick = $slot } else { $slot = $slot + 1 }
                }
                assert ($pick >= 0) "short cover"
                let s = ($frontier | get $pick)
                let next = ([$job.n ($s.start + $s.len)] | math min)
                if $s.kind == "Keep" and $s.start == $at and $next == $s.start + $s.len {
                    $parts = ($parts | append {kind:"Reuse" len:($next - $at)})
                } else {
                    assert ($s.kind == "Open" and $s.start <= $at) "retained interval not proven"
                    $parts = ($parts | append {kind:"Slice" len:($next - $at)})
                }
                $at = $next
            }
        }
    }
    mut opened = 0
    mut inherited = 0
    mut proof = 0
    mut open_leaves = 0
    for s in $frontier {
        if $s.kind == "Open" {
            $opened = $opened + $s.len
            $proof = $proof + 4 + $s.len
            $open_leaves = $open_leaves + (($s.len + 1) // 2) + 32 + 128
        } else {
            $proof = $proof + 48
            if $s.kind == "Keep" { $inherited = $inherited + $s.len }
        }
    }
    mut fresh_n = 0
    mut fresh_leaves = 0
    mut fresh_bytes = 0
    for p in $parts {
        if $p.kind != "Reuse" {
            $fresh_n = $fresh_n + 1
            $fresh_leaves = $fresh_leaves + (($p.len + 1) // 2) + 32 + 128
            $fresh_bytes = $fresh_bytes + $p.len
        }
    }
    let old_merges = ([0 (($frontier | length) - 1)] | math max)
    let new_merges = ($parts | length) - 1
    let new_nodes = $new_merges + $fresh_n
    let site = ((($command + 1) // 2) + 32 + 128) + 128 * ($old_merges + $new_merges) + 160 + $open_leaves + $fresh_leaves
    {
        page:$page output_bytes:$after literal_bytes:$inserted opened_bytes:$opened
        inherited_bytes:$inherited proof_bytes:$proof command_bytes:$command
        body_hashed:($opened + $fresh_bytes)
        old_merges:$old_merges new_merges:$new_merges new_nodes:$new_nodes
        base_index_bytes:(64 * (2 * $leaves - 1))
        workspace_bytes:(3 * ($proof + 64 * ($new_nodes + $old_merges)))
        site_ns:$site zero_ns:($site + ([$proof $command] | math max))
    }
}

# Field-space band: n rows, row_bytes, leaf len at local depth d, one flight.
export def band-ns [records:int row_bytes:int len:int depth:int flight:int] {
    let command = $HEADER_BYTES + 13 * $records
    let proof = $records * ($len + 4 + 48 * $depth)
    let merges = 2 * ($records * (1 + $depth) - 1)
    ($flight + ([$proof $command] | math max) + 128 * $merges
        + 2 * $records * (leaf-ns $len) + (leaf-ns $command) + $POSTAGE_NS)
}

# Largest leaf length that fits at local depth d (0 when none does).
export def depth-limit [records:int row_bytes:int depth:int flight:int] {
    mut a = 0
    mut b = $row_bytes + 1
    while $b - $a > 1 {
        let m = ($a + $b) // 2
        if (band-ns $records $row_bytes $m $depth $flight) <= $LIMIT_NS { $a = $m } else { $b = $m }
    }
    $a
}

# Ancestor set size for the distinct cut leaves, as splice-fields.rs derives it.
export def branch-count [page:int edits:list] {
    let leaves = (($BASE + $page - 1) // $page)
    let cuts = ($edits | each {|e| $e.at // $page} | uniq)
    ($cuts | each {|i|
        mut lo = 0
        mut hi = $leaves
        mut seen = []
        while $hi - $lo > 1 {
            $seen = ($seen | append $"($lo)-($hi)")
            let m = ($lo + $hi) // 2
            if $i < $m { $hi = $m } else { $lo = $m }
        }
        $seen
    } | flatten | uniq | length)
}

# Annotate a tree of {at,len,depth} bands with this flight's fee and fit.
export def band-tree [tree:list flight:int] {
    $tree | each {|t|
        let ns = (band-ns 8 12500 $t.len $t.depth $flight)
        {
            at:$t.at len:$t.len depth:$t.depth
            proof_bytes:(8 * ($t.len + 4 + 48 * $t.depth)) ns:$ns fits:($ns <= $LIMIT_NS)
        }
    }
}

# Realizable ordered tree: split while the leaf is too wide, else keep the band.
export def construct [limits:list capacity:list at:int len:int d:int] {
    let cap = ($capacity | get ($d + 1))
    if $len <= ($limits | get $d) or ($d + 1) == ($limits | length) or $cap == 0 {
        [{at:$at len:$len depth:$d}]
    } else {
        let room = $len - 1
        let left = if $cap < $room { $cap } else { $room }
        (construct $limits $capacity $at $left ($d + 1))
            | append (construct $limits $capacity ($at + $left) ($len - $left) ($d + 1))
    }
}

# Exact field-space search: widest leaf per depth, capacity with and without a gap.
export def field-search [records:int row_bytes:int max_depth:int flight:int] {
    let limits = (0..$max_depth | each {|d| depth-limit $records $row_bytes $d $flight })
    mut full = $limits
    mut gap = (0..$max_depth | each {0})
    for i in (0..($max_depth - 1) | each {|k| $max_depth - 1 - $k }) {
        let nf = ($full | get ($i + 1))
        let ng = ($gap | get ($i + 1))
        let wide = ([($limits | get $i) (2 * $nf)] | math max)
        let grown = $nf + $ng
        $full = ($full | update $i (if $wide < $row_bytes { $wide } else { $row_bytes }))
        $gap = ($gap | update $i (if $grown < $row_bytes { $grown } else { $row_bytes }))
    }
    let tree = (band-tree (construct $limits $full 0 $row_bytes 0) $flight)
    let covered = ($tree | where fits | each {|b| $b.len} | append 0 | math sum)
    {
        max_leaf:$limits full_capacity:$full with_gap:$gap tree:$tree
        covered:$covered all:(($full | get 0) == $row_bytes)
        min_trees:(if $covered > 0 { ($row_bytes + $covered - 1) // $covered } else { null })
        prior_index_bytes:(64 * (2 * $records * ($tree | length) - 1))
    }
}

# Give the existing control every uniform width and both reseal arms.
export def scatter-sweep [] {
    let edits = (edits "Scatter")
    let rows = (2..$BASE | each {|page|
        let cuts = ($edits | each {|e| $e.at // $page} | uniq)
        let sizes = ($cuts | each {|i| let rest = $BASE - $i * $page; if $rest < $page { $rest } else { $page } })
        let bytes = ($sizes | math sum)
        let work = ($sizes | each {|s| 2 * (160 + (($s + 1) // 2)) } | math sum)
        let p = (price $BASE $page $edits)
        assert ($p.command_bytes == (96 + 12 * 8 + 8)) "uniform command fee"
        assert ($p.opened_bytes == $bytes and $p.literal_bytes == 8) "uniform opened fee"
        assert ($p.proof_bytes == ($bytes + 4 * ($cuts | length) + 48 * ($p.old_merges + 1 - ($cuts | length)))) "uniform proof fee"
        if $page <= 512 or $page mod 4093 == 0 {
            assert ($p.old_merges == (branch-count $page $edits)) "uniform branch fee"
        }
        {
            page:$page zero_ns:$p.zero_ns
            reseal_ns:(([$p.proof_bytes 200] | math max) + 420 + $work + 256 * $p.old_merges)
        }
    })
    let widths = ($rows | length)
    let best_zero = ($rows | sort-by zero_ns page | first 1 | get 0)
    let best_reseal = ($rows | sort-by reseal_ns page | first 1 | get 0)
    {
        widths:$widths
        arms:["Fragments" "Reseal"]
        fits:[($rows | where zero_ns <= $LIMIT_NS | length) ($rows | where reseal_ns <= $LIMIT_NS | length)]
        minimum_ns_page:[[$best_zero.zero_ns $best_zero.page] [$best_reseal.reseal_ns $best_reseal.page]]
        prices_sha256:(($rows | each {|r| [($r.zero_ns | into binary) ($r.reseal_ns | into binary)] } | flatten | bytes collect | hash sha256))
        branch_checks:18
        min_zero_ns:($rows | get zero_ns | math min)
        min_reseal_ns:($rows | get reseal_ns | math min)
    }
}
