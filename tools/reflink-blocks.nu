# Replay a closed generated bench-extent trial on fresh copies only.
use std assert
use ./reflink-map.nu *

def bounded [args: list] {
    let p = ^timeout -k 5s 90s ...$args | complete
    assert ($p.exit_code == 0) $"($args.0) failed: ($p.stderr)"
    $p.stdout
}

def digest [file: path] { open --raw $file | hash sha256 }

def mapping [file: path, size: int, log: path] {
    let text = bounded [filefrag -v $file]
    $text | save --raw $log
    block-map $text $size
}

def inventory [tier: path] {
    assert (($tier | path type) == dir and (ls -a $tier | length) == 8) "expected eight real slots"
    0..7 | each {|i|
        let member = $tier | path join $"slot-($i)"
        assert (($member | path type) == dir) "missing or aliased slot"
        ls -a $member | sort-by name | each {|f|
            let name = $f.name | path basename
            assert ($f.type == file and $name =~ '^[0-9a-f]{64}\.qex$' and
                ($f.size | into int) in 1..8388608) "unexpected slot entry"
            {slot: $i name: $name bytes: ($f.size | into int) sha256: (digest $f.name)}
        }
    } | flatten
}

def repair [program: path, catalog: path, tier: path, work: path, files: list, victim: record, fault: record, page: int, clone: bool] {
    let dir = $work | path join (if $clone { "reflink" } else { "whole" })
    let db = $dir | path join db
    let pool = $dir | path join code
    mkdir $db
    let local = $db | path join store.qdb
    bounded [cp -- $catalog $local] | ignore
    assert ((digest $local) == (digest $catalog)) "copied catalog changed"
    bounded [cp -R -- $tier $pool] | ignore
    assert ((inventory $pool) == $files) "copied inventory changed"
    let file = $pool | path join $"slot-($victim.slot)" $victim.name
    let old = $dir | path join held
    let raw = open --raw $file | into binary
    let off = $fault.offset
    let flipped = $raw | bytes at $off..$off | into int | bits xor 1
    let damage = bytes build ($raw | bytes at 0..<$off) $flipped ($raw | bytes at ($off + 1)..)
    $damage | save --raw --force $file
    bounded [cp --reflink=always -- $file $old] | ignore
    let before = mapping $file $victim.bytes ($dir | path join before.txt)
    assert ((mapping $old $victim.bytes ($dir | path join held.txt)) == $before) "snapshot did not share the original blocks"
    let extra = if $clone { [--reflink-repair] } else { [] }
    let report = bounded [$program repair-code $db --tier-code $pool --after $fault.repair.after --ranges $page ...$extra] | from json
    $report | save ($dir | path join repair.json)
    let after = mapping $file $victim.bytes ($dir | path join after.txt)
    assert ((mapping $old $victim.bytes ($dir | path join retained.txt)) == $before and
        (open --raw $old | into binary) == $damage) "held snapshot changed"
    assert ((inventory $pool) == $files) "replacement changed the assigned inventory"
    let patch = $clone and $fault.damaged_piece_bytes < $victim.bytes
    let written = if $patch { $fault.damaged_piece_bytes } else { $victim.bytes }
    let members = $fault.repair.members | enumerate | each {|r|
        if $r.index == $victim.slot { $r.item | update written_bytes $written } else { $r.item }
    }
    let want = $fault.repair | update members $members
    if $clone {
        let k = if $patch { 1 } else { 0 }
        let stats = {cloned_files: $k cloned_bytes: ($k * $victim.bytes) patched_pieces: $k
            patched_bytes: ($k * $written) fallback_files: 0 fallback_bytes: 0}
        assert ($report == ($want | insert reflink $stats)) "reflink charges disagree with the control"
    } else {
        assert ($report == $want) "whole-file charges changed"
    }
    let origin = if $patch { $off } else { 0 }
    compare-maps $before $after $origin $written $victim.bytes | insert written_bytes $written
}

def main [bin: path, trial: path, work: path] {
    $env.LC_ALL = 'C'
    let program = $bin | path expand --strict
    let source = $trial | path expand --strict
    let parent = $work | path dirname | path expand --strict
    let target = $parent | path join ($work | path basename)
    assert (not ($target | path exists) and not ($target | str starts-with $"($source)/")) "work must be fresh and separate"
    let report = $source | path join report.json
    let trial_data = open $report
    assert ($trial_data.schema == 'qoredb-goals/bench-extent/v1' and $trial_data.status == passed) "expected a successful extent trial"
    let catalog = $source | path join grouped store.qdb
    let tier = $source | path join objects grouped
    assert (($catalog | path type) == file and ($catalog | path expand --strict) == $catalog and
        ($tier | path expand --strict) == $tier) "expected self-contained trial"
    let files = inventory $tier
    let grouped = $trial_data.comparison.extents.grouped
    let fault = $grouped.damage
    let size = $fault.written_bytes
    let piece = $fault.damaged_piece_bytes
    assert (($files | length) == $grouped.files and ($files.bytes | math sum) == $grouped.coded_bytes) "inventory mismatch"
    assert ($fault.slot in 0..7 and $size in 1..8388608 and $piece in 1..$size and
        $fault.offset >= 0 and $fault.offset <= $size - $piece and $trial_data.ranges in 1..256) "invalid damage span"
    let matches = $files | where {|f| $f.slot == $fault.slot and $f.bytes == $size}
    assert (($matches | length) == 1) "need a uniquely sized file in the selected slot"
    let binary = digest $program
    let proof = digest $report
    let database = digest $catalog
    bounded [mkdir -m 700 -- $target] | ignore
    let results = [false true] | each {|clone|
        repair $program $catalog $tier $target $files $matches.0 $fault $trial_data.ranges $clone
    }
    assert ((digest $program) == $binary and (digest $report) == $proof and
        (digest $catalog) == $database and (inventory $tier) == $files) "inputs changed"
    let result = {
        schema: "qoredb-goals/reflink-blocks/v1"
        binary_sha256: $binary
        report_sha256: $proof
        catalog_sha256: $database
        manifest_sha256: $trial_data.comparison.manifest_sha256
        file: $matches.0
        offset: $fault.offset
        piece_bytes: $piece
        whole: $results.0
        reflink: $results.1
    }
    $result | save ($target | path join blocks.json)
    $result
}
