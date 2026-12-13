#!/usr/bin/env nu
# Independent pricing and replay of the release certificates.
use std assert
use ingress-model-core.nu *

const HERE = (path self | path dirname)
const ROOT = ($HERE | path dirname)
const PLAN_SHA256 = "666964a7bbf268fde6b016e266f910a2766c4d3571483c26651d6d6bd1901fe2"

def invoke [cmd:list] {
    let result = (^timeout -k 5s 300s ...$cmd | complete)
    assert ($result.exit_code == 0) $"($cmd | first | path basename) rejected: ($result.stderr)"
    assert (($result.stderr | is-empty)) $"($cmd | first | path basename) wrote to stderr: ($result.stderr)"
    $result.stdout
}

def same [text:string file:path label:string] {
    assert (($text | hash sha256) == (sha-file $file)) $"regenerated ($label) differs"
}

export def model [data:path bin:path] {
    assert ($data | path exists) $"missing data directory"
    assert (($bin | path join ingress-ledger | path exists)
        and ($bin | path join prefix-audit | path exists)) "missing release checker"
    let plan = (open --raw ($ROOT | path join docs research ingress-plan.json) | from json)
    assert ((sha-file ($ROOT | path join docs research ingress-plan.json)) == $PLAN_SHA256) "changed frozen plan"
    assert (($plan.schema == "qoredb-ingress/study/v1") and ($plan.arms == $ARMS)
        and ($plan.widths == $SIZES) and ($plan.pieces == $PARTS)
        and ($plan.flights_ns == $FLIGHTS) and ($plan.skew_ns == [0 1000])
        and ($plan.body_bytes == 100000) and ($plan.summary_bytes == 64)
        and ($plan.metadata_ns == 160) and ($plan.update_ns == 32)
        and ($plan.finish_ns == 128) and ($plan.reduce_ns == 128)
        and ($plan.bulk_limit_ns == $LIMIT_NS) and ($plan.positions == 8)
        and ($plan.probe_ns == 32000) and ($plan.reply_ns == 8000) and ($plan.turn_ns == 16000)
        and ($plan.sizes_pb == [2 10]) and ($plan.owners == 2) and ($plan.needle == "aba")
        and ($plan.recovery_arms == ["Joined" "Local" "Resident"])
        and ($plan.cuts == ["Assembly" "Ready" "One" "Both" "Reply"])) "plan contract"
    let mix_file = $data | path join mix.json
    let ledger_file = $data | path join ledger.ndjson
    let topology_file = $data | path join topology.json
    let prefix_file = $data | path join prefix.json
    let graph_file = $data | path join graph.out
    let boundary_file = $data | path join boundaries.out
    let price_file = $data | path join prices.out
    let reverse_file = $data | path join reverse.out
    let anchors = {
        plan: $PLAN_SHA256
        mix: (sha-file $mix_file)
        topology: (sha-file $topology_file)
        ledger: (sha-file $ledger_file)
        prefix: (sha-file $prefix_file)
        graph: (sha-file $graph_file)
        boundary: (sha-file $boundary_file)
        prices: (sha-file $price_file)
        reverse: (sha-file $reverse_file)
    }
    assert ($anchors.mix == $plan.mix_sha256) "mix is not the frozen input"
    assert ($anchors.topology == $plan.topology_sha256) "topology is not the frozen input"
    assert ($anchors.ledger == $plan.ledger_sha256) "ledger is not the frozen input"
    assert ($anchors.prefix == $plan.prefix_sha256) "prefix is not the frozen input"
    let mix = (open --raw $mix_file | from json)
    assert (($mix.schema == "qoredb-mix/evidence/v1") and ($mix.qualification_evidence == false)
        and ($mix.profile.schema == "qoredb-mix/study/v1")
        and ($mix.profile.frame_ns == 10000000) and ($mix.profile.hold_bytes == 1000000)
        and ($mix.profile.positions == 8) and ($mix.profile.probe_ns == 32000)
        and ($mix.profile.reserve_percent == 20) and ($mix.profile.first_read_ns == 8000)
        and ($mix.profile.mixes == [[200 9] [1000 5] [1800 1]])
        and ($mix.profile.retained_pb == [2 10])
        and ($mix.profile.critical_bytes_per_second == 1000000000)
        and ($mix.primary.timing.rows | length) == 192
        and ($mix.fresh.timing.rows | length) == 256) "prior mix profile"
    let topology = (open --raw $topology_file | from json)
    let ledger_lines = (open --raw $ledger_file | lines | length)
    assert (($topology.schema == "qoredb-topology/evidence/v1")
        and ($topology.qualification_evidence == false)
        and ($topology.profile.mix_sha256 == $anchors.mix)
        and ($topology.audit.qualification_evidence == false)
        and ($topology.audit.mix_sha256 == $anchors.mix)
        and ($topology.audit.ledger_sha256 == $anchors.ledger)
        and ($topology.audit.rows == $ledger_lines)
        and ($topology.audit.calendars == 384)) "prior topology"
    let prefix = (open --raw $prefix_file | from json)
    assert (($prefix.schema == "qoredb-prefix/evidence/v1")
        and ($prefix.qualification_evidence == false)
        and ($prefix.profile.topology_sha256 == $anchors.topology)
        and ($prefix.critical.bulk_limit_ns == $LIMIT_NS)) "prior prefix"
    let graph = (open --raw $graph_file | from json)
    let boundaries = (open --raw $boundary_file | from json)
    let prices = (open --raw $price_file | from json)
    let reverse = (open --raw $reverse_file | from json)
    assert (($graph.schema == "qoredb-ingress/paths/v1") and ($graph.plan_sha256 == $PLAN_SHA256)
        and ($graph.qualification_evidence == false)) "graph manifest"
    assert (($boundaries.schema == "qoredb-ingress/boundary/v1")
        and ($boundaries.plan_sha256 == $PLAN_SHA256)
        and ($boundaries.graph_sha256 == $anchors.graph)
        and ($boundaries.qualification_evidence == false)) "boundary manifest"
    assert (($prices.plan_sha256 == $PLAN_SHA256)
        and ($prices.graph_sha256 == $anchors.graph)
        and ($prices.boundary_sha256 == $anchors.boundary)
        and ($prices.qualification_evidence == false)) "price manifest"
    let graphs = (graph-checks $graph.rows ($data | path join paths))
    let timing = (boundary-checks $boundaries $graph $mix ($data | path join calendars))
    let supplies = (supply-rows $ledger_file $mix)
    let joins = (join-checks $boundaries $graph $prices $supplies)
    assert (($prices.actions == $graphs.nodes) and ($prices.graphs == $graphs.rows)) "ledger actions"
    assert ($joins.storage_rows == $topology.audit.calendars) "storage screen size"
    assert (($reverse.schema == "qoredb-ingress/reverse/v1")
        and ($reverse.plan_sha256 == $PLAN_SHA256)
        and ($reverse.boundary_sha256 == $anchors.boundary)
        and ($reverse.qualification_evidence == false)
        and ($reverse.boundary_checks == $timing.boundary_checks)
        and ($reverse.reverse_calls == $timing.reverse_calls)
        and ($reverse.causal_checks == $timing.causal_checks)) "reverse header"

    let direct_prices = (invoke [($bin | path join ingress-ledger) $data $graph_file ($data | path join paths)])
    same $direct_prices $price_file "prices"
    let direct_reverse = (invoke [
        ($bin | path join prefix-audit) ingress $mix_file $graph_file $boundary_file
        ($data | path join calendars)
    ])
    same $direct_reverse $reverse_file "reverse"

    {
        schema: "qoredb-ingress/model/v1"
        qualification_evidence: false
        plan_sha256: $PLAN_SHA256
        anchors: $anchors
        graphs: {
            rows: $graphs.rows nodes: $graphs.nodes
            witness_checks: $graphs.witnesses bypass_checks: $graphs.bypasses
            actions: $prices.actions
        }
        timing: {
            calendars: $timing.rows widths: $timing.widths modes: $timing.modes
            limits: $timing.limits impossible: $timing.zeros feasible: $timing.positive_limits
            fill_points: $timing.fill_points fill_hits: $timing.fill_hits
            max_limit_ns: $timing.max_limit
            boundary_checks: $timing.boundary_checks reverse_calls: $timing.reverse_calls
            causal_checks: $timing.causal_checks
        }
        ledger: {
            rows: $joins.rows storage_rows: $joins.storage_rows storage_groups: $joins.storage_groups
            primary_fits: $joins.primary fresh_fits: $joins.fresh
            prior_frame_max_ns: $joins.prior_frame_max cache_bytes: $joins.cache_bytes
            storage_n: $joins.storage_n
        }
        memory: {
            scratch_bytes: $joins.scratch_bytes summary_bytes: $joins.summary_bytes
            held_extra: 192 wire_body_bytes: 200000
            storage_extra: (0..3 | each {|i| $supplies | get extra | each {|x| $x | get $i} | math max})
        }
        storage: {
            rows: ($supplies | length) groups: 8
            allowed: (0..3 | each {|i| $supplies | each {|s| if ($s.allowed | get $i) {1} else {0}} | math sum})
            raw: ($supplies | where shape == "Raw" | length)
            blend: ($supplies | where shape == "Blend" | length)
            pb2: ($supplies | where pb == 2 | length)
            pb10: ($supplies | where pb == 10 | length)
        }
        verified: {
            graph_proofs: true paths: true boundaries: true calendars: true
            prices: true reverse: true storage: true joins: true
        }
    }
}
