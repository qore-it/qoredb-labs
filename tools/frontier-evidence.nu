#!/usr/bin/env nu
use std assert
use frontier-proof.nu [schedule-proof local-proof search-proof]
use frontier-scope.nu scope

def sha [p:path] {open --raw $p | hash sha256}
def stage [d:path name:string] {open --raw ($d | path join $"($name).out") | from json}

def binding [d:path] {
    let pin = sha ($d | path join recheck.sha256)
    assert ($pin == '3c774ada10b324b02e1e2b6f4cd6aa32fbab584b3a6f5f7e86f68d5ee5c90763')
    for file in [recheck.sha256 scope.sha256 frozen.sha256] {
        let hashes = open --raw ($d | path join $file) | lines | parse '{sha}  {path}'
        for row in $hashes {
            assert ((sha ($d | path join $row.path)) == $row.sha) $"changed input: ($row.path)"
        }
    }
    let docs = [frontier-plan.json frontier-protocol.md frontier-ledger.md frontier-scope.md frontier-recheck.md
        mix-plan.json prefix-plan.json topology-plan.json capacity-prices.nuon] | each {|file|
        let h = sha ($d | path join $file)
        assert ($h == (sha (['docs/research' $file] | path join)))
        {name:$file digest:$h}
    } | transpose -ird
    let plan = open ($d | path join frontier-plan.json)
    let previous = stage $d first-29
    let admission = open ($d | path join admission.nuon)
    let span = open ($d | path join span.json)
    assert (($previous | length) == 29 and $previous.28.note == (open docs/research/span-028.json))
    assert ($previous.28.run_id == $admission.previous and $admission.verified == 3426)
    assert ($plan.previous_sha256 == $previous.28.note.evidence_sha256 and not $plan.qualification_evidence)
    assert ($plan.previous_sha256 == (sha ($d | path join span.json)) and (sha ($d | path join service.tsv)) == $span.service_sha256)
    let receipt = open ($d | path join receipt.json)
    assert ($receipt.history == (sha ($d | path join history.json)) and $receipt.raw == (sha ($d | path join trace.json)))
    assert ($receipt.history == ($span.logical | where groups == 96 | get 0.history))
    let prior = open ($d | path join service.tsv)
    assert (($prior.release_min | math min) == $span.totals.shortest_ns and ($prior.voter_min | math min) == $span.totals.fastest_voter_ns)
    {freeze:$pin docs:$docs prior:$admission.previous profile:$plan prior_release:$span.totals.shortest_ns
        prior_voter:$span.totals.fastest_voter_ns}
}

def storage [d:path name:string audit:string plan:string] {
    let data = stage $d $name
    let proof = stage $d $audit
    let hash = sha ($d | path join $plan)
    assert ($data.plan_sha256 == $hash and $proof.plan_sha256 == $hash)
    assert ($proof.ok and $proof.rows_sha256 == (sha ($d | path join $"($name).jsonl")))
    assert ($proof.rows == 13230 and $proof.checked_fits == 132300 and $proof.checked_qps == 132300 and $proof.checked_ppm == 132300)
    assert (not $data.qualification_evidence and not $proof.qualification_evidence and $data.single_lane_ns == 120832)
    assert ($data.cold_fits == $proof.cold_fits and $data.cached_fits == $proof.cached_fits)
    assert ($data.hardware | all {|r|$r.edge_ns == $r.seal_ns + $r.flight_ns and $r.two_round_ns == 2 * $r.seal_ns + 4 * $r.flight_ns + 2000})
    assert (($data.hardware | length) == 63 and not $data.paired_eight.eligible)
    {profile:$hash ledger:$proof.rows_sha256 checked:$proof.checked_fits designs:$data.designs
        cold:$data.cold_fits cached:$data.cached_fits best_cold:$data.any_design_cold best_cached:$data.any_design_cached}
}

def placement [d:path] {
    let check = stage $d access
    let a = $check.rows | where layout == Array8 | get 0
    let file = $d | path join access Array8.report.json
    assert ($a.report == (sha $file) and $a.plan == (sha ($d | path join access Array8.json)))
    let code = open $file
    assert ($code.bases == 56 and $code.required == 5 and not $code.qualification_evidence)
    let ambiguous = $code.losses | where ambiguity != null
    assert ($ambiguous.missing == [15 51 60 195 204 240])
    for loss in $ambiguous {
        let nonzero = $loss.ambiguity | enumerate | where item > 0
        assert (not ($nonzero | is-empty))
        assert ($nonzero | all {|v|($loss.missing bit-and (1 bit-shl ($v.index // 16))) > 0})
    }
    $a | reject counts
}

def crossover [d:path] {
    let file = $d | path join resources.jsonl
    let sample = open --raw $file | lines | where {|line|
        ($line | str contains '"small":200,"private":false,"pb":2,"placement":"Array8","helper_pct":25')
    } | each {|line|$line | from json} | where design.architecture == Side and design.terms == Borrow and design.indexed == 8
    assert (($sample | length) == 1)
    let r = $sample.0
    let q = $r.cached.0
    let pool = $r.limits.pool - $q.pool
    let source = ($r.limits.source - $r.bill.source) * 6 - $r.bill.shared_read - ($q.pool - $r.bill.pool)
    let page = 4160 * 9 // 4
    let left = [$pool $source] | math min
    let n = $left // (100 * $page)
    assert ($q.failed == 0 and $n * 100 * $page <= $left and ($n + 1) * 100 * $page > $left)
    {pool:$pool source:$source extra_pages_per_query:$n one_more_per_run_bps:(128 * 100 * $page) extra_run_fits:($n >= 128)}
}

def economics [d:path] {
    let sheet = open ($d | path join capacity-prices.nuon)
    let vendor = $sheet.sources | where title == 'Google Cloud Storage pricing' | get 0
    assert ($vendor.verified and $vendor.values.standard_usd_per_gib_month == 0.02)
    open --raw ($d | path join resources.jsonl) | lines |
        where {|x|$x | str contains '"small":0,'} | each {|x|$x | from json} |
        where scenario.placement == Array8 and scenario.helper_pct == 25 |
        where {|x|$x.design.terms != Literal and $x.design.indexed in [0 8]} | each {|x|
        let c = $x.card
        let gib = (2 * $c.stored + 1073741823) // 1073741824
        {pb:$x.scenario.pb architecture:$x.design.architecture live:$c.stored provisioned:$c.space
            monthly_usd_cents:($gib * 2) repair:$c.repair audit:$c.audit map:$c.map_bytes
            qps:$x.cold.0.max_qps ppm:$x.cold.0.min_ppm cached_ppm:$x.cached.0.min_ppm}
    }
}

def main [data:path fresh:path --recorded] {
    let d = $data | path expand
    let out = $fresh | path expand
    assert (not ($out | path exists))
    let frozen = binding $d
    let plan = $frozen.docs."frontier-plan.json"
    let ancestry = placement $d
    let resources = storage $d resources audit frontier-plan.json
    let scoped = storage $d scoped audit-scoped scoped.json
    let timing = stage $d clocks
    let sync = stage $d sync
    let terms = stage $d candidates
    let joint = stage $d join
    let proof = stage $d intersection
    for record in [$timing $sync $terms $joint $proof] {
        assert ($record.plan_sha256 == $plan and not $record.qualification_evidence)
    }
    assert ($proof.ok and $proof.contexts == 3240 and $proof.decisions == 8890560 and $proof.hardware == 408240)
    assert ($joint.joint_sha256 == $proof.joint_sha256 and $joint.joint_sha256 == (sha ($d | path join combinations.jsonl)))
    assert ($joint.clocks_sha256 == (sha ($d | path join clocks.out)) and $joint.resource_sha256 == $resources.ledger)
    assert ($timing.mix_sha256 == $frozen.docs."mix-plan.json" and $timing.control.primary.probe == 48)
    let tests = stage $d controls
    assert ($tests.rejected == 34 and ($tests.charges ++ $tests.joint | uniq | length) == 22)
    let clocks = schedule-proof $d $timing
    let marker = local-proof $d $sync
    let queries = search-proof $d $terms
    let page = crossover $d
    let cost = economics $d
    assert (($cost | length) == 12)
    mkdir $out
    let scope = scope $d $out
    assert ($scope == (stage $d scope))
    let raw = open --raw ($d | path join combinations.jsonl) | lines | each {|s|$s | from json}
    let grid = $raw | each {|r|
        let best = $joint.designs | get $r.result.best
        {family:$r.family mode:$r.mode bulk:$r.bulk_ns pb:$r.pb tier:$r.placement helper:$r.helper
            cached:$r.cached coverage:$r.coverage physical:$r.result.free.0 free_step:$r.result.zero_step
            fixed:$r.result.fixed.1 any:$r.result.free.1 greedy:$r.result.free.2 fill:$r.result.free.3
            step:$r.result.tightest scale:$r.result.worst_ppm architect:$best.architecture terms:$best.terms k:$best.indexed}
    }
    let summary = $grid | to tsv
    let record = {schema:'qoredb-frontier/joint/v1' qualification_evidence:false inputs:$frozen
        protection:$ancestry resources:$resources scoped:$scoped clocks:$clocks probe:$marker queries:$queries
        cost:$cost switch:$scope crossover:$page controls:$tests crosscheck:$proof
        timing_sha256:$joint.clocks_sha256 combined_sha256:(sha ($d | path join join.out))
        table_sha256:($summary | hash sha256) terms_sha256:(sha ($d | path join candidates.out))}
    let payload = $record | to json -r
    let digest = $payload | hash sha256
    if $recorded {
        let note = open docs/research/frontier-029.json
        assert ($note.evidence_sha256 == $digest and $note.change.plan_sha256 == $frozen.docs."frontier-protocol.md")
        assert ($note.task == $frozen.profile.task)
    }
    $payload | save --raw ($out | path join packet.json)
    $summary | save --raw ($out | path join outcomes.tsv)
    {sha256:$digest qualification_evidence:false pricing:$resources.checked timing:$clocks.rows
        contexts:$proof.contexts intersections:$proof.decisions queries:$queries.queries controls:$tests.rejected} | to json -r
}
