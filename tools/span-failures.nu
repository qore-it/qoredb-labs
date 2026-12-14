use std assert

def joint [values:list] {$values | each {|x|$x | to json -r} | str join | hash sha256}

def expected [choice:int] {
    let name = ["red span selection four" "blue span selection five"] | get $choice
    let value = {|label key|$"span fault ($label) key ($key) 0123456789abcdef0123456789abcdef0123456789abcdef"}
    let first = ['blue current' 'red red pear' 'red orchard' null 'blue berry' 'red ninth' 'lime green' null null]
    let picked = do $value four 13
    let last = ['blue current' (do $value one 1) (do $value four 3) 'red orchard' $name null 'blue berry'
        (do $value one 9) 'lime green' $picked null null null null]
    let cuts = 9..16 | each {|n|[$n (if $n >= 14 {$name}) (if $n >= 12 {$picked})]}
    {text:$name hashes:{cut8:(joint $first) cut16:(joint $last) intermediate:(joint $cuts)}}
}

def copy [base:path c:record item:record content:record] {
    let r = $item.recovery
    let m = $r.members
    let removed = $item.removed
    let dir = $base | path join $c.dir $"copy-($removed)" authority
    let live = [0 1 2] | where $it != $removed
    let opened = $r.positions.opened.members
    let applied = $c.phase == Applied
    let indexed = $c.arm == Span
    let replay = if $applied and not $indexed {8} else {0}
    let installed = if $applied and $indexed {8} else {0}
    let at = if $applied {16} else {8}
    let lag = if $applied {0} else {8}
    assert ($item.copy_ns > 0 and $item.copied_bytes > 0 and $m.removed == $removed and $m.survivors == $live)
    assert (not ($dir | path join ($removed | into string) | path exists))
    for voter in $live {assert ($dir | path join ($voter | into string) ledger store.qdb | path exists)}
    assert ($opened.member == $live and $opened.head.slot == [$at $at] and $opened.durable == [$at $at])
    assert ($opened.replayed == [$replay $replay] and $opened.restored_span == [$installed $installed])
    assert ($m.sync.member == $live and $m.sync.before == [$lag $lag] and $m.sync.after == [0 0])
    assert ($m.second.quorum.read == NoQuorum and $m.second.quorum.elect == NoQuorum and $m.second.fence_ns > 0)
    let head = $r.positions.synced.members.0.head
    assert ($head.slot == 16 and $head.policy == 0)
    for rows in [$r.positions.synced.members $r.positions.reopened.members] {
        assert ($rows.member == $live and ($rows | all {|x|$x.head == $head and $x.debt == 0 and $x.pending == null}))
    }
    if $c.phase == Accepted {
        assert ($opened.pending == [$head $head])
    } else {
        assert ($opened.pending == [null null])
    }
    if $c.phase == Prepared {
        assert ($r.slot == 8 and $r.unvoted.content_absent and $r.unvoted.cut_above_prefix and $r.unvoted.feed == 4)
        assert ($r.redecided.identity != $c.child.prepared.identity and $r.redecided.deposits.member == $live)
        assert (($r.redecided.reused | length) == 8 and ($r.redecided.reused | all {|x|not $x}))
    } else {assert ($r.slot == 16 and $r.redecided? == null)}
    if $applied {
        assert ($r.resume.replayed == $opened.replayed and $r.resume.restored_span == $opened.restored_span)
        assert ($m.tail.receipt.sequence == 17 and $m.second.reopened_again.members.head.slot == [17 17])
    }
    assert ($r.historical.branch == [0 1 2] and $r.historical.cut == [8 8 8] and $r.historical.points == [13 13 13])
    assert ($r.feed.positions == [1 2 3 8 9 11 12 14 15] and $r.feed.tail == [[9 4] [11 4] [12 4] [14 4] [15 4]])
    assert ($r.content == $content.hashes and $r.fences.owner == 'blue private west')
    assert ($r.fences.foreign_actor == Forbidden and $r.fences.sibling == Forbidden and $r.fences.stale_parent == 'Some(Rejected(Conflict))')
    assert ($r.retries.changed == Mismatch and $r.retries.head_held and $r.read_only_conflict.read_only)
    assert ($r.retries.reused == [[true true true true] [true true true true]])
    {arm:$c.arm choice:$c.choice phase:$c.phase removed:$removed head:$head.digest open_ns:$m.open_ns elect_ns:$m.elect_ns
        checks_ns:$m.checks_ns reopen_ns:$m.second.reopen_ns replayed:$replay installed:$installed
        prefix:($r.historical | to json -r | hash sha256) content:$r.content.cut16 checks:$r.checks}
}

export def recoveries [data:path] {
    let root = $data | path join faults
    let report = open ($root | path join report.json)
    let c = $report.cohort
    assert ($c.verdicts == [Committed ReadOnly Committed Committed Conflict Committed Committed Exists])
    assert ($c.events == [4 0 4 4 0 4 4 0] and $c.positions == [9 11 12 14 15])
    assert ($report.cells_digest == ($report.cells | to json -r | hash sha256))
    assert ($report.totals.ok and $report.totals.failed_cells == 0 and $report.totals.base_shared)
    assert (($report.cells | length) == 12 and ($report.cells.base | uniq | length) == 1 and ($report.cells.observed | uniq | length) == 1)
    let checked = $report.cells | enumerate | each {|entry|
        let v = $entry.item
        let arm = [Log Span] | get ($entry.index // 6)
        let phase = [Prepared Accepted Applied] | get (($entry.index // 2) mod 3)
        let choice = $entry.index mod 2
        let planned = expected $choice
        let child = $v.child
        let prep = $child.prepared
        let repeat = $v.regenerated
        assert (not $v.failed and $v.arm == $arm and $v.phase == $phase and $v.choice == $choice)
        assert ($v.dir == $"($arm)-($phase | str lowercase)-($choice)")
        assert ($v.observed.text == 'blue private west' and $v.observed.cut == 8 and $v.observed.branch == 2)
        assert ($v.prefix.head == $report.prefix.head and $v.prefix.digest == $report.prefix.digest)
        assert ($prep.head == $report.prefix.head and $prep.identity == $repeat.identity and $prep.through == 8)
        assert ($child.signal == 9 and $child.prepare_ns > $child.spawn_ns and $child.kill_ns > 0)
        if $phase == Prepared {assert ($child.boundary == null)} else {assert ($child.boundary.stage == ($phase | str lowercase))}
        assert ($prep.deposits.member == [0 1 2] and $prep.deposits.verified == [8 8 8])
        let charges = $prep.deposits | each {|d|
            assert (($d.image > 0) == ($arm == Span))
            [$d.member $d.commands $d.owners $d.image $d.verified]
        }
        assert ($repeat.deposit_charge == $charges and $repeat.content == $planned.text and $prep.content == $planned.text)
        assert ($repeat.altered != $planned.text and $repeat.altered_base == $v.base)
        assert ($v.copies.removed == [0 1 2])
        $v.copies | each {|item|copy $root $v $item $planned}
    } | flatten
    assert (($checked | length) == 36 and ($checked.checks | math sum) == $report.totals.checks)
    assert (($checked.prefix | uniq | length) == 1 and ($checked.head | uniq | length) == 2)
    for branch in ($checked | group-by choice --to-table) {
        assert (($branch.items.head | uniq | length) == 1 and ($branch.items.content | uniq | length) == 1)
    }
    $checked
}
