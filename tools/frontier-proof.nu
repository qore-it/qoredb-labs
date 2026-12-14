use std assert
use domain-oracle.nu [effects visible results]

export def search-proof [data:path response:record] {
    let history = open ($data | path join history.json)
    let previous = open --raw ($data | path join terms-initial.json) | from json
    let r = $response
    assert (($r | reject transcripts candidate_union coverage_failures) == $previous)
    assert ($r.history_sha256 == ($history | to json -r | hash sha256))
    let updates = effects $history --last-mixed 408 --stride 8
    let labels = $r.transcripts
    assert (($labels | to json -r | hash sha256) == $r.queries.outcome_digest)
    let views = $r.views | each {|v|
        let available = visible $updates $v.branch $v.recorded_through 0
        assert (not ($v.policy == 411 and $v.branch == 1))
        let authorized = $available.changes | flatten | where {|doc|
            $doc.key != 31 and not ($doc.key == 9 and $v.policy in [410 411 412])
        } | group-by key
        assert ($v.event_bound == null or $v.event_bound == 20)
        let selector = if $v.event_bound == null {'latest'} else {'time'}
        let docs = results $authorized $selector 0 255 []
        let tokens = $docs.doc | each {|doc|$doc.edit | values | get 0 | split row ' ' | where $it != '' | length} | math sum
        assert ($v.n == ($docs | length) and $tokens == $v.total_tokens)
        let queries = $labels | where {|q|$q.0 == $v.name}
        let checks = $queries | each {|q|
            let ranked = results $authorized $selector 0 255 $q.1
            let ids = $ranked | each {|hit|
                let key = $hit.doc.id
                let owner = if $key.transaction <= 2 {0} else {$v.branch}
                $"($owner).($key.transaction).($key.ordinal)"
            }
            assert ($q.2 == $ids and $q.3 == $ids and $q.4 == $ids) $"rank mismatch for ($v.name)"
            {hits:($ids | length) lookups:($q.1 | length) queries:1}
        }
        $checks | math sum
    }
    let result = $views | math sum
    assert ($result.queries == $r.queries.checked and $result.hits == $r.queries.oracle_hits and $result.lookups == $r.queries.term_queries)
    assert ($r.queries.literal_mismatches == 0 and $r.queries.borrow_mismatches == 0 and $r.checks.all_queries_agree)
    assert ($r.coverage_failures.branch == [0 1 2] and ($r.coverage_failures | all {|x|$x.refused and $x.root != $x.rehashed and $x.recovered_hits > 0}))
    let a = $r.candidate_union
    assert ($a.fallbacks == $r.queries.borrow_fallbacks and $a.confirmed_nonempty == $r.queries.false_absences_prevented_by_fallback)
    assert ($a.verification_pages == $r.bills.verification_pages and $a.scan_bytes == $r.bills.fallback_guarded_bytes)
    assert ($a.candidate_bytes == $a.postings * 12 + $a.candidates * 4160 and $a.choice_bytes <= $a.candidate_bytes)
    assert ($a.lookups == $result.lookups and $a.untrusted_scans == 0)
    assert ($r.witnesses.kind == [fingerprint_collision cross_branch_mixing grant_revocation grant_toggle branch_block erasure_invalidation withdrawn_representative stale_corpus_statistics nonmatching_update_changes_score recorded_effective_cut_split no_fallback_false_absence statistics_reversal])
    $result | merge {coverage:$r.coverage_failures queries_sha256:$r.queries.outcome_digest
        representations:$r.representations checks:$r.checks summary:$r.queries bills:$r.bills
        paths:$a shortcuts:($r.witnesses | to json -r | hash sha256)}
}

export def local-proof [data:path control:record] {
    let trials = $control.trials
    assert ($control.block_bytes == 4096 and ($trials | length) == 128)
    mut generation = 0
    mut members = [0 0]
    let order = [[1 1] [2 1] [2 2] [1 2]]
    for task in ($trials | enumerate) {
        let s = $task.item
        let i = $task.index
        assert ($s.sample == $i // 4 and [$s.workers $s.rounds] == ($order | get (($i + $s.sample) mod 4)))
        assert (($s.devices | length) == $s.workers * $s.rounds and $s.verify_ns > 0)
        mut minimum = 0
        for step in ($s.devices | chunks $s.workers) {
            $generation += 1
            for marker in ($step | enumerate) {
                let m = $marker.item
                assert ($m.member == $marker.index and $m.generation == $generation)
                assert ($m.service_ns >= $m.write_ns and $m.write_ns > 0)
                $members = $members | update $marker.index $generation
            }
            $minimum += ($step.service_ns | math max)
        }
        assert ($minimum <= $s.elapsed_ns)
    }
    let stamps = $members | enumerate | each {|m|
        let file = $data | path join markers $"member-($m.index)"
        let words = 0..511 | each {|i|
            ($m.item * 16777216 + $m.index * 65536 + $i) | into binary --endian little
        } | bytes collect
        assert (($words | bytes length) == 4096)
        let stored = open --raw $file
        assert (($stored | hash sha256) == ($words | hash sha256))
        $words | hash sha256
    }
    let groups = $trials | where sample > 0 | group-by workers rounds --to-table | each {|g|
        let v = $g.items.elapsed_ns | sort
        assert (($v | length) == 31)
        {workers:$g.workers rounds:$g.rounds min:$v.0 p50:$v.15 p95:$v.29 max:$v.30
            busy_min:($g.items | each {|r|$r.devices.service_ns | math max} | math min)
            span:($v | where $it <= 120832 | length) mix:($v | where $it <= 32000 | length)}
    } | sort-by workers rounds
    {samples:124 warmups:4 results:$groups final:$stamps}
}

export def schedule-proof [d:path clocks:record] {
    let grouped = $clocks.rows | group-by family id --to-table
    assert (($grouped | length) == 112)
    let proof = $grouped | par-each --threads 4 --keep-order {|group|
        let rows = $group.items
        let path = $d | path join clock-proof $group.family $"($group.id).json"
        let text = open --raw $path
        let packet = $text | from json
        let digest = $text | hash sha256
        assert (($rows | length) == 27 and ($packet.rows | length) == 27)
        assert ($packet.family == $group.family and $packet.id == $group.id and $packet.work.useful == 1000000)
        assert ($packet.frontier_sha256 == $clocks.plan_sha256 and $packet.mix_sha256 == $clocks.mix_sha256)
        assert ($packet.calendar_sha256 == ($packet.calendar | to json -r | hash sha256))
        for pair in ($rows | zip $packet.rows) {
            let r = $pair.0
            let t = $pair.1
            assert ($r.certificate_sha256 == $digest and $r.proof_sha256 == ($t | to json -r | hash sha256))
            assert ($r.mode == $t.mode and $r.index == $t.index and $r.bulk_ns == $t.bulk_ns)
            assert ($r.max_ns == $t.max?.step_ns? and $r.probe == ($t.probe != null))
            assert ($r.greedy == $t.greedy?.fits? and $r.fill == $t.fill?.fits?)
            assert ($r.checks == $t.checks and $r.origin_bytes == $t.origin_bytes)
            assert ($r.max_ns == null or $r.origin_bytes <= $clocks.pending_cap_bytes)
        }
        {family:$packet.family id:$packet.id proof:$digest rows:($rows | length)}
    }
    assert (($proof.rows | math sum) == 3024)
    let full = $clocks.rows
    let feasible = $full.max_ns | compact
    let overflow = $full | where origin_bytes > 1000000 | length
    let checks = {possible:($feasible | length) pending:$overflow impossible:(3024 - ($feasible | length) - $overflow)}
    assert ($clocks.counts.screens == {fit:$checks.possible no_timing_fit:$checks.impossible pending_overflow:$checks.pending})
    {certificates:($proof | length) digest:($proof | to json -r | hash sha256) rows:($full | length)
        maximum:($feasible | math max) probe:($full | where probe | length) counts:$checks}
}
