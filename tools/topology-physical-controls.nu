#!/usr/bin/env nu
use std assert
use topology-packing.nu verify-pages
use topology-recovery.nu verify-recovery

def trials [item:record attacks:table check:closure] {
    do $check $item | ignore
    $attacks | each {|a|
        let path = $a.field | split row '.' | each {|s| if $s =~ '^\d+$' {$s | into int} else {$s}} | into cell-path
        assert (($item | get $path) != $a.rewrite) $"unchanged ($a.name)"
        let result = try {
            do $check ($item | update $path $a.rewrite) | ignore
            true
        } catch {false}
        assert (not $result) $"accepted ($a.name)"
        $a.name
    }
}

def main [data:path] {
    let spec = open docs/research/topology-plan.json
    let placement = open --raw ($data | path join files.out) | from json
    let packed = open --raw ($data | path join pages.out) | from json
    let failures = [
        [name field rewrite];
        [phantom-source rows.0.removal false]
        [stale-manifest rows.0.manifest_sha256 'stale']
        [corrupt-point rows.0.point_answers_sha256 'different']
        [waived-read rows.0.point_packets 0]
        [unchecked-pending rows.0.interruption.rejected_pending false]
        [skipped-restart rows.0.interruption.done.reads_per_phase.1 0]
        [counterexample groups.ambiguity.0.kernel_dim 0]
        [incomplete-copy groups.triple4.0.reads_total 16]
        [wrong-lane groups.pair4.0.bytes 131072]
        [bad-basis five_node_sets.0.digests.2 'other']
        [missing-coverage equation_checks.0.checks.equations_checked 3]
        [wrong-bit rows.56.scheme.rows.0.0 15]
    ]
    let storage = [
        [name field rewrite];
        [guard rows.0.guard_bytes 0]
        [swapped-directory rows.0.locators_file_sha256 'other']
        [spill rows.2.tail_waste_bytes 1]
        [zero-length rows.2.lengths.0 0]
        [undercharged-group rows.3.reads 1024]
        [wrong-cohort rows.6.cohort_packets.0 0]
        [accepted-corruption controls.0.rejected false]
    ]
    let first = trials $placement $failures {|r|verify-recovery $r}
    let second = trials $packed $storage {|r|verify-pages $r $spec ($data | path join stored)}
    {recovery:$first compression:$second} | to json -r
}
