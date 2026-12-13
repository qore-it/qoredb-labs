# Check cohort pins, client observations, decisions, retries, recovery and audits.

use ./model.nu *
use ./chain.nu *

export const COHORT_IDS = [
    [101 102 103 104]
    [105 106 107 108]
    [109 110 111 112]
    [113 114 115 116]
    [117 118 119 120]
    [121 122 123 124]
    [125]
    [126]
    [127]
]

# The verdict the frozen workload must produce at each decision point.
export const VERDICTS = [
    {id: 101, v: "Committed"} {id: 102, v: "Committed"} {id: 103, v: "Committed"} {id: 104, v: "ReadOnly"}
    {id: 105, v: "Committed"} {id: 106, v: "Conflict"} {id: 107, v: "Exists"} {id: 108, v: "Committed"}
    {id: 109, v: "Committed"} {id: 110, v: "Conflict"} {id: 111, v: "Committed"} {id: 112, v: "Conflict"}
    {id: 113, v: "Committed"} {id: 114, v: "Committed"} {id: 115, v: "Conflict"} {id: 116, v: "Conflict"}
    {id: 117, v: "Policy"} {id: 118, v: "Committed"} {id: 119, v: "Conflict"} {id: 120, v: "ReadOnly"}
    {id: 121, v: "Committed"} {id: 122, v: "Conflict"} {id: 123, v: "Exists"} {id: 124, v: "ReadOnly"}
    {id: 125, v: "Committed"} {id: 126, v: "Committed"} {id: 127, v: "ReadOnly"}
]

def ops [id: int] {
    if $id >= 101 and $id <= 103 {
        [{tag: "point", key: 1, select: "Latest"} {tag: "point", key: 2, select: "Latest"}]
    } else if $id == 104 {
        [{tag: "point", key: 2, select: "Latest"}]
    } else if $id == 106 {
        [{tag: "range", start: 20, end: 24, select: "Latest"}]
    } else if $id == 109 or $id == 110 {
        [{tag: "point", key: 3, select: "Latest"} {tag: "point", key: 4, select: "Latest"}]
    } else if $id == 111 or $id == 124 {
        [{tag: "point", key: 4, select: "Latest"}]
    } else if $id == 112 {
        [{tag: "point", key: 3, select: "Latest"}]
    } else if $id == 114 {
        [{tag: "point", key: 5, select: {Effective: 15}}]
    } else if $id == 115 or $id == 119 or $id == 120 {
        [{tag: "point", key: 5, select: {Effective: 20}}]
    } else if $id == 116 {
        [{tag: "point", key: 5, select: "Latest"}]
    } else if $id == 117 {
        [{tag: "point", key: 7, select: "Latest"}]
    } else if $id == 122 {
        [{tag: "range", start: 40, end: 43, select: "Latest"}]
    } else if $id == 126 {
        [{tag: "point", key: 42, select: "Latest"}]
    } else if $id == 127 {
        [{tag: "range", start: 40, end: 44, select: "Latest"}]
    } else {
        []
    }
}

def expected-writes [id: int] {
    if $id == 101 { [[10 40 "red 101"] [140 40 "joint"]]
    } else if $id == 102 { [[11 40 "red 102"]]
    } else if $id == 103 { [[10 40 "red 103"]]
    } else if $id == 105 or $id == 107 or $id == 108 { [[21 41 "reserve"]]
    } else if $id == 106 { [[22 42 "empty"]]
    } else if $id == 109 { [[3 43 "off"]]
    } else if $id == 110 { [[4 43 "off"]]
    } else if $id == 111 { [[30 44 "still on"]]
    } else if $id == 113 { [[5 20 "correction"]]
    } else if $id == 114 { [[31 45 "observed"]]
    } else if $id == 115 { [[32 45 "observed"]]
    } else if $id == 117 { [[33 46 "old policy"]]
    } else if $id == 118 { [[5 20 "tie"]]
    } else if $id == 121 { [[41 50 "red recovered"] [145 50 "both"]]
    } else if $id == 122 { [[146 51 "lost"]]
    } else if $id == 123 { [[41 52 "duplicate"]]
    } else if $id == 125 { [[42 55 "after"]]
    } else if $id == 126 { [[43 55 "later"]]
    } else { [] }
}

def expected-unique [id: int] {
    if ($id in [105 107 108]) { [21] } else if ($id in [121 123]) { [41] } else if $id == 126 { [43] } else { [] }
}

# Policy projection at a cut: the redaction set a served answer used.
export def policy-at [policies: list, through: int] {
    let erased = ($policies | where {|p| $p.slot <= $through and $p.kind == "Erase"} | get key)
    let denied = ($policies | where {|p| $p.slot <= $through and $p.kind == "Deny"} | get key)
    {erase: $erased, deny: $denied}
}

def expected-base [id: int, pin: int] {
    if $id == 117 { $pin - 1 } else { $pin }
}

def check-answers [client: record, built: record, id: int, erase: list, deny: list] {
    let input = $client.ticket.input
    let base = $input.base
    let t = $base.cut.through
    let branch = $base.branch
    let plan_ops = (ops $id)
    expect (($client.answers | length) == ($plan_ops | length)) $"requester ($id) answer count changed"
    mut exp_reads = []
    mut exp_spans = []
    for pair in ($plan_ops | enumerate) {
        let op = $pair.item
        let index = $pair.index
        let a = ($client.answers | get $index)
        let tag = ($a | columns | first)
        expect ((($a | get $tag | get view) == $base)) $"answer ($id) view is not the ticket pin"
        if $op.tag == "point" {
            expect ($tag == "Point") $"answer ($id) is not a point"
            let p = ($a | get $tag)
            expect ($p.key == $op.key and $p.select == $op.select) $"answer ($id) point label changed"
            let want = (point-answer $built.records $built.branches $branch $t $op.key $op.select $erase $deny)
            expect ($p.document == $want) $"answer ($id) point differs from the pinned branch"
            $exp_reads = ($exp_reads | append {key: $op.key, select: $op.select})
        } else {
            expect ($tag == "Range") $"answer ($id) is not a range"
            let s = ($a | get $tag)
            expect ($s.start == $op.start and $s.end == $op.end and $s.select == $op.select) $"answer ($id) range label changed"
            let want = (range-items $built.records $built.branches $branch $t $op.start $op.end $op.select $erase $deny)
            expect ($s.items == $want) $"answer ($id) range differs from the pinned branch"
            let width = ($op.end - $op.start)
            $exp_spans = ($exp_spans ++ [[($exp_reads | length) $width]])
            for k in ($op.start..<$op.end) {
                $exp_reads = ($exp_reads | append {key: $k, select: $op.select})
            }
        }
    }
    expect (($input.spans) == $exp_spans) $"requester ($id) spans changed"
    expect ((($input.reads | each {|r| {key: $r.key, select: $r.select}})) == $exp_reads) $"requester ($id) read labels changed"
    # Every recorded witness is exactly the version the client was served.
    for r in ($input.reads | enumerate) {
        let w = $r.item
        let selected = (select-doc (visible-docs $built.records $built.branches $branch $t) $w.key $w.select)
        let want = if $selected == null { null } else { [$selected.id $selected.time] }
        expect ($w.seen == $want) $"requester ($id) witness ($w.key) is not its observation"
    }
    let unique = (expected-unique $id)
    expect ($input.unique == $unique) $"requester ($id) uniqueness set changed"
    let writes = (expected-writes $id)
    let want_writes = ($writes | each {|w| {key: ($w | get 0), time: ($w | get 1), edit: {Put: ($w | get 2)}}})
    expect ($input.writes == $want_writes) $"requester ($id) write set changed"
    expect ($client.writes == $want_writes) $"requester ($id) observed writes changed"
    if $id >= 101 and $id <= 103 {
        let first = ($client.answers | get 0 | get Point | get document)
        expect ($first != null and (edit-text $first.edit) == "2") $"requester ($id) did not read the key selecting its second read: ($first | to json -r)"
        expect (($input.reads | get 1).key == (($first.edit.Put) | into int)) $"requester ($id) second key is not the returned value"
        let second = ($client.answers | get 1 | get Point | get document)
        expect ((($want_writes | get 0).edit.Put) == $"((edit-text $second.edit)) ($id)") $"requester ($id) write is not its observation"
    }
}

export def check-cohorts [case: record, built: record, cold: int] {
    let cohorts = $case.cohorts
    expect (($cohorts | length) == 9) "cohort count changed"
    let bounds = (cohort-bounds $cold)
    mut previous_finished = 0
    for c in ($cohorts | enumerate) {
        let k = $c.index
        let g = $c.item
        let bd = ($bounds | get $k)
        let want_ids = ($COHORT_IDS | get $k)
        expect ($g.before.slot == $bd.before) $"cohort ($k) pin moved"
        expect ($g.after.slot == $bd.after) $"cohort ($k) end moved"
        expect ($g.before == ($built.heads | get $bd.before)) $"cohort ($k) before is not the chain head"
        expect ($g.after == ($built.heads | get $bd.after)) $"cohort ($k) after is not the chain head"
        expect (($g.clients | length) == ($want_ids | length)) $"cohort ($k) client count changed"
        let ids = ($g.clients | each {|cl| $cl.ticket.input.id})
        expect ($ids == $want_ids) $"cohort ($k) requesters changed"
        expect (($g.batch.outcomes | length) == ($want_ids | length)) $"cohort ($k) outcome count changed"
        let expect_reused = if $k == 5 { [true true true true] } else { $ids | each {false}}
        expect ($g.batch.reused == $expect_reused) $"cohort ($k) reuse flags changed"
        if $k == 5 {
            expect (($g.batch.work.probes) == 0) "recovered cohort was reprobed"
            expect ($g.traffic.staged == 3 and $g.traffic.discarded == 3) "interruption did not affect the whole decision round"
        }
        let before_finished = $previous_finished
        let submitted = ($g.submitted | into int)
        let finished = ($g.finished | into int)
        expect ($submitted >= $before_finished) $"cohort ($k) submitted before the prior close"
        expect ($finished >= $submitted) $"cohort ($k) finished before it was submitted"
        for cl in $g.clients {
            let begin = ($cl.begin | into int)
            expect ($begin >= $before_finished and $begin <= $submitted) $"cohort ($k) client (($cl.ticket.input.id)) began outside the window"
        }
        for cl in ($g.clients | enumerate) {
            let cli = $cl.item
            let id = ($cli.ticket.input.id)
            let slot = ($bd.before + 1 + $cl.index)
            let cmd = ($built.commands | where {|x| $x.slot == $slot})
            expect (($cmd | length) == 1) $"cohort ($k) missing command at ($slot)"
            let cm = ($cmd | first)
            let ticket = $cli.ticket
            expect ($ticket.failed == false) $"requester ($id) ticket is failed"
            expect ($cm.input == $ticket.input) $"requester ($id) certificate is not the proposal"
            expect ($cm.id == $id and $cm.actor == $ticket.input.actor) $"requester ($id) request identity changed"
            expect ($cm.input.base.cut.through == (expected-base $id $bd.before)) $"requester ($id) did not begin at its expected pin"
            let outcome = ($g.batch.outcomes | get $cl.index)
            expect ($outcome.verdict == $cm.verdict) $"requester ($id) batch verdict differs from its certificate"
            let want_verdict = ($VERDICTS | where {|x| $x.id == $id} | first | get v)
            expect ($cm.verdict == $want_verdict) $"requester ($id) has the wrong decision status"
            expect ($outcome.receipt.store_id == $case.config.domain) $"requester ($id) receipt store changed"
            expect ($outcome.receipt.sequence == $slot) $"requester ($id) receipt sequence is not its position"
            let events = if $outcome.verdict == "Committed" { ($ticket.input.writes | length) } else { 0 }
            expect ($outcome.receipt.events == $events) $"requester ($id) receipt events changed"
            let pol = (policy-at $built.policies $ticket.input.base.cut.through)
            check-answers $cli $built $id $pol.erase $pol.deny
        }
        $previous_finished = $finished
    }
}

def audit-counts [built: record, through: int, erase: list, deny: list] {
    mut pages = 0
    let feeds = 2 * (feed-pages $through 4)
    for branch in 0..1 {
        let none_hits = (selected-docs $built.records $built.branches $branch $through $erase $deny | where {|d| $d.key >= 1 and $d.key < 200 and (edit-text $d.edit) != null and (($d.edit | columns | first) != "Delete")} | length)
        let red_hits = (text-match-count $built.records $built.branches $branch $through 1 200 $erase $deny "red")
        $pages = ($pages + (page-count $none_hits 4) + (page-count $red_hits 4))
    }
    {points: 120, pages: $pages, feed_pages: $feeds}
}

export def check-audits [case: record, built: record, cold: int] {
    let cohorts = $case.cohorts
    let survivors_through = ($cohorts | get 5 | get after | get slot)
    let post_through = ($built.heads | last | get slot)
    let spol = (policy-at $built.policies $survivors_through)
    let surv = (audit-counts $built $survivors_through $spol.erase $spol.deny)
    expect ($case.survivors.points == $surv.points) "survivor point count changed"
    expect ($case.survivors.pages == $surv.pages) "survivor page count disagrees with the oracle"
    expect ($case.survivors.feed_pages == $surv.feed_pages) "survivor feed page count disagrees"
    let surv_ids = (0..1 | each {|b| feed-ids $built.records $built.branches $b $survivors_through})
    expect ($case.survivors.ids == $surv_ids) "survivor feed identities changed"
    let ppol = (policy-at $built.policies $post_through)
    let post = (audit-counts $built $post_through $ppol.erase $ppol.deny)
    expect ($case.post.points == $post.points) "post point count changed"
    expect ($case.post.pages == $post.pages) "post page count disagrees with the oracle"
    expect ($case.post.feed_pages == $post.feed_pages) "post feed page count disagrees"
    let post_ids = (0..1 | each {|b| feed-ids $built.records $built.branches $b $post_through})
    expect ($case.post.ids == $post_ids) "post feed identities changed"
}

export def check-retries [case: record] {
    let cohorts = $case.cohorts
    expect (($case.retried | length) == 6) "retry count changed"
    for r in ($case.retried | enumerate) {
        let k = $r.index
        let old = ($cohorts | get (5 - $k))
        let back = ($old.batch.outcomes | reverse)
        expect ($r.item.outcomes == $back) $"retry ($k) did not return the original receipts"
        expect ($r.item.reused == [true true true true]) $"retry ($k) reprobed a decided request"
        expect ($r.item.work == {edges: 0, hits: 0, levels: 0, probes: 0, workers: 0}) $"retry ($k) did work"
    }
}

export def check-recovery [case: record, built: record, cold: int] {
    let rec = $case.recovery
    let cohorts = $case.cohorts
    let before = ($cohorts | get 5 | get before)
    let after = ($cohorts | get 5 | get after)
    expect ($rec.boundary == $case.boundary) "recovery boundary label changed"
    expect ($rec.fenced) "the interrupted proposal was not fenced"
    expect (($rec.before | length) == 3 and ($rec.stopped | length) == 3) "recovery snapshot count changed"
    for s in $rec.before { expect ($s.head == $before and $s.pending == null) "recovery did not start at the cohort pin" }
    expect ($rec.recovered == $after) "recovery did not land on the recovered group"
    expect ($rec.recovered.slot == ($before.slot + 4)) "recovered group is not four positions"
    for s in $rec.stopped {
        if $case.boundary == "Accepted" {
            expect ($s.head == $before and $s.pending == $after) "accepted group was not pending after the cut"
        } else {
            expect ($s.head == $after and $s.pending == null) "applied group was not durable after the cut"
        }
    }
    expect (($rec.reopened | length) == 2 and ($rec.elected | length) == 2) "survivor snapshot count changed"
    for s in $rec.reopened {
        if $case.boundary == "Accepted" {
            expect ($s.head == $before and $s.pending == $after) "reopened survivor lost the pending group"
        } else {
            expect ($s.head == $after and $s.pending == null) "reopened survivor lost the applied group"
        }
    }
    for s in $rec.elected { expect ($s.head == $after and $s.pending == null) "elected survivor is not settled" }
}

export def check-switch [case: record, built: record] {
    let sw = $case.switch
    let after = ($case.cohorts | get 5 | get after)
    let final = ($built.heads | last)
    expect ($sw.config.design == $case.config.design and $sw.config.domain == $case.config.domain and $sw.config.placement == $case.config.placement) "replacement changed the enrolled domain"
    expect (($sw.config.generation | into int) == (($case.config.generation | into int) + 1)) "promotion did not advance the generation"
    expect ($sw.learner.head == $after) "learner did not install the surviving head"
    expect ($sw.fenced) "donor removal did not fence the old proposal"
    expect (($sw.transfer | into int) > 0) "replacement transferred nothing"
    expect (($sw.pair | length) == 2) "replacement pair is not two"
    for s in $sw.pair { expect ($s.head == $after and $s.pending == null) "replacement pair is not settled" }
    expect (($sw.runs | length) > 0) "no prefix run was installed"
    let slots = ($sw.runs | each {|r| $r.slot})
    expect (($slots | window 2 | all {|p| $p.0 < $p.1})) "installed prefixes are not increasing"
    expect (($slots | last) == $after.slot) "last installed prefix is not the learner head"
    for r in $sw.runs { expect ($r == ($built.heads | get $r.slot)) "installed prefix (($r.slot)) is not the chain head" }
    expect (($case.final_pair | length) == 2) "final pair is not two"
    for s in $case.final_pair { expect ($s.head == $final and $s.pending == null) "final pair is not the closing head" }
}
