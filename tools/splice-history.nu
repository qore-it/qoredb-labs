use std assert

def total [cells:list] {
    [bytes copies reads read_bytes replay_positions writes syncs] | each {|k|
        {name:$k total:($cells | get $k | math sum)}
    } | transpose -ird
}

export def history [data:path] {
    let r = open --raw ($data | path join recovery.out) | from json
    let folder = $data | path join recovery
    assert ($r == (open ($folder | path join report.json)) and $r.schema == 'qoredb-splice/recovery/v1')
    assert (not $r.qualification_evidence and $r.controls.all_held and $r.counts.cells == 24)
    assert ($r.controls.controls | all {|c| $c.held})
    assert ($r.counts.publisher_sigkills == 24 and $r.counts.recovery_sigkills == 24)
    assert ($r.counts.replay_cap == 8 and $r.counts.replay_max == 3)
    assert ($r.counts.decided == 18 and $r.counts.unknown == 6 and ($r.pairs | length) == 6)
    assert (($r.rows.private_fork_sha256 | uniq | length) == 1)
    for e in ($r.rows | enumerate) {
        let row = $e.item
        let i = $e.index
        let n = $i mod 4
        let live = $folder | path join cases $row.case
        let retired = $folder | path join retired $row.case
        assert ($row.layout == ([Log Tree Image] | get ($i // 8)) and $row.page == 1024)
        assert ($row.shape == ([Shift Scatter] | get (($i // 4) mod 2)))
        assert ($row.cut == ([Prepared One Both Reply] | get $n))
        assert ($row.publisher.signal == 9 and $row.recovery1.signal == 9 and not $row.authorization.protected_authorized)
        assert ($row.phase.prepared and $row.phase.vote1 == ($n > 0) and $row.phase.vote2 == ($n >= 2))
        assert ($row.phase.reachable_reply == ($n == 3))
        let prior = open --raw ($retired | path join ownerA prior base.bin) | hash sha256
        let sibling = open --raw ($retired | path join ownerA prior fork.json) | hash sha256
        assert ($sibling == $row.private_fork_sha256)
        for site in [C vD] {
            let base = $live | path join $site prior
            assert ($prior == (open --raw ($base | path join base.bin) | hash sha256))
            assert ($sibling == (open --raw ($base | path join fork.json) | hash sha256))
            let target = $live | path join $site target
            assert (($target | path join accept_fresh.json | path exists) == ($n != 0))
            if $n != 0 {
                let receipt = open ($target | path join accept_fresh.json)
                assert ($receipt.site == (if $site == C {0} else {1}) and $receipt.body_sha256 == $row.scan.reference_sha256)
                assert ($receipt.seal.count == $row.recovery2.answer.count and $receipt.seal_sha256 == $row.scan.target_seal_sha256)
                assert ($row.recovery2.reply_sha256 == (open --raw ($target | path join reply.json) | hash sha256))
            }
        }
        assert ($row.scan.reference_sha256 == $row.scan.tree_sha256 and $row.scan.reference_sha256 == $row.scan.image_sha256)
        assert ($row.work.writes == $row.work.syncs and $row.work.replay_positions == 6)
        assert ($row.recovery2.replay_positions == 3 and $row.recovery1.replay_positions == 3)
        if $n == 0 {
            assert ($row.recovery2.verdict == Unknown and $row.recovery2.answer.kind == Unknown)
            assert ($row.recovery2.reply_sha256 == null and $row.scan.feed_entries == 1)
        } else {
            assert ($row.recovery1.verdict == 'PossiblyChosen' and $row.recovery2.verdict == 'Decided')
            assert ($row.recovery2.answer == $row.scan.answer and $row.scan.feed_entries == 2)
            assert ($row.authorization.withdrawal_denied == 'retired_grant' and $row.authorization.stale_backup_denied == 'stale_grant')
            assert ($row.recovery2.log_operations == (if $row.layout == Log {$row.recovery2.edits} else {0}))
            assert ($row.recovery2.snapshot.copies > 0 and ($live | path join snapshot C prior fork.json | path exists))
        }
        if $n == 2 {
            let one = $r.rows | get ($i - 1)
            assert ($one.survivor == $row.survivor and $one.recovery1 == $row.recovery1 and $one.recovery2 == $row.recovery2)
        }
        if $n == 3 {
            assert ((open --raw ($retired | path join issuer target reply.json) | hash sha256) == $row.recovery2.reply_sha256)
        }
    }
    let work = $r.rows | group-by layout --to-table | sort-by layout | each {|g|
        let actual = total $g.items.work
        let snapshots = total ($g.items | where recovery2.verdict == Decided | get recovery2.snapshot)
        {layout:$g.layout trial:$actual snapshot:$snapshots audit:(total $g.items.audit)}
    }
    let total = total $r.rows.work
    for key in ($total | columns) {assert (($total | get $key) == ($r.counts | get $key))}
    {counts:$r.counts work:$work controls:$r.controls.controls.name pairs:$r.pairs comparisons:$r.comparisons}
}
