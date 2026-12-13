# Serving 013 history: rebuild the raw command chain, head digests and pins.
# The preimages are the only authority; the frozen workload supplies identity.

use ./interactive-history/model.nu *
use ./interactive-history/chain.nu [seal]

const POSITIONS = 72

def low-key [changes: list] { $changes | any {|c| $c.key < 128} }

def segment-of [cold: int, i: int] {
    if $i < $cold { "cold" } else if $i == $cold { "seed" } else if $i < ($cold + 5) { "example"
    } else if $i == ($cold + 5) { "fork" } else if $i == ($cold + 6) { "policy"
    } else if $i < ($cold + 71) { "timed" } else { "sibling" }
}

def changed-docs [records: list, branches: list, branch: int, prior: int, writes: list, slot: int] {
    $writes | enumerate | each {|x|
        let prev = (select-doc (visible-docs $records $branches $branch $prior) ($x.item | get key) "Latest")
        {
            key: ($x.item | get key)
            id: {transaction: $slot, ordinal: $x.index}
            previous: (if $prev == null { null } else { $prev.id })
            time: ($x.item | get time)
            edit: ($x.item | get edit)
        }
    }
}

def seed-writes [] {
    [
        {key: 1, time: 1, edit: {Put: "original"}}
        {key: 2, time: 1, edit: {Put: "two red"}}
        {key: 3, time: 2, edit: {Put: "three red"}}
        {key: 4, time: 3, edit: {Put: "four"}}
        {key: 5, time: 4, edit: {Put: "five"}}
        {key: 6, time: 10, edit: {Put: "six"}}
        {key: 7, time: 1, edit: {Put: "secret"}}
    ]
}

def timed-keys [ordinal: int, hot: bool] {
    let low = 8 + $ordinal
    let other = 24 + $ordinal
    {
        low: $low
        other: $other
        high: (130 + $ordinal)
        unaffected: (90 + $ordinal)
        target: (if $hot { $low } else { $other })
    }
}

def check-checked [cmd: record, id: int, actor: int, writes: list, reads: list, verdict: string, where: string] {
    let tag = ($cmd.request.action | columns | first)
    expect ($tag == "Checked") $"($where) is not certified"
    expect ($cmd.actor == $actor) $"($where) actor ($cmd.actor)"
    expect ($cmd.request.id == $id) $"($where) id ($cmd.request.id)"
    let cert = ($cmd.request.action.Checked)
    expect ((($cert | columns | sort) == ([input verdict] | sort))) $"($where) certificate fields"
    expect ($cert.verdict == $verdict) $"($where) verdict label ($cert.verdict)"
    let input = ($cert.input)
    expect ((($input | columns | sort) == ([actor base id reads spans unique writes] | sort))) $"($where) input fields"
    expect ($input.actor == $actor and $input.id == $id) $"($where) input identity"
    expect ($input.base == $cmd.request.base) $"($where) input base differs"
    expect (($input.spans | is-empty) and ($input.unique | is-empty)) $"($where) carries spans or unique keys"
    expect ($input.writes == $writes) $"($where) writes changed: ($input.writes | to nuon)"
    expect ($input.reads == $reads) $"($where) reads changed: ($input.reads | to nuon)"
}

def profile [cold: int, hot: bool, i: int, slot: int, cmd: record] {
    let req = ($cmd.request)
    let base = ($req.base)
    expect ((($cmd | columns | sort) == ([actor request] | sort))) $"command ($slot) fields"
    expect ((($req | columns | sort) == ([action base id] | sort))) $"request ($slot) fields"
    expect ((($base | columns | sort) == ([branch cut policy] | sort))) $"view ($slot) fields"
    expect ((($base.cut | columns | sort) == ([checkpoint commitment domain epoch group through] | sort))) $"cut ($slot) fields"
    let tag = ($req.action | columns | first)
    let where = $"slot ($slot)"
    let at = ($base.cut.through)
    if $i < $cold {
        expect ($tag == "Update") $"($where) is not an update"
        expect ($cmd.actor == 0 and $req.id == ($i + 1)) $"($where) cold identity ($cmd.actor) ($req.id)"
        expect ($base.branch == 0 and $at == $i and $base.policy == 0) $"($where) cold base"
        expect ($req.action.Update == [{key: 200, time: 1, edit: {Put: "cold"}}]) $"($where) cold payload"
    } else if $i == $cold {
        expect ($tag == "Update") $"($where) seed is not an update"
        expect ($cmd.actor == 0 and $req.id == 51) $"($where) seed identity"
        expect ($base.branch == 0 and $at == $cold and $base.policy == 0) $"($where) seed base"
        expect ($req.action.Update == (seed-writes)) $"($where) seed payload"
    } else if $i < ($cold + 5) {
        let j = ($i - $cold - 1)
        expect ($base.branch == 0 and $at == ($cold + 1) and $base.policy == 0) $"($where) example base"
        let reads = [
            []
            [{key: 1, select: "Latest", seen: [{transaction: ($cold + 1), ordinal: 0}, 1]}]
            []
            []
        ] | get $j
        let writes = [
            [{key: 1, time: 30, edit: {Put: "red"}}, {key: 129, time: 30, edit: {Put: "joint"}}]
            [{key: 2, time: 20, edit: {Put: "aborted"}}]
            [{key: 1, time: 30, edit: {Put: "blue"}}]
            [{key: 1, time: 5, edit: {Put: "red"}}]
        ] | get $j
        check-checked $cmd (101 + $j) 0 $writes $reads (["Committed" "Conflict" "Committed" "Committed"] | get $j) $where
    } else if $i == ($cold + 5) {
        expect ($tag == "Fork") $"($where) is not a fork"
        expect ($cmd.actor == 0 and $req.id == 61) $"($where) fork identity"
        expect ($base.branch == 0 and $at == ($cold + 2) and $base.policy == 0) $"($where) fork base"
        expect ($req.action.Fork == {child: 1, owner: 1}) $"($where) fork rule"
    } else if $i == ($cold + 6) {
        expect ($tag == "Policy") $"($where) is not policy"
        expect ($cmd.actor == 0 and $req.id == 62) $"($where) policy identity"
        expect ($base.branch == 0 and $at == ($cold + 6) and $base.policy == 0) $"($where) policy base"
        expect ($req.action.Policy == {Erase: 7}) $"($where) policy rule"
    } else if $i < ($cold + 71) {
        let k = ($i - $cold - 7)
        let ordinal = ($k // 4)
        let step = ($k mod 4)
        let keys = (timed-keys $ordinal $hot)
        expect ($base.branch == 0 and $at == ($cold + 7 + 4 * $ordinal)) $"($where) group base"
        expect ($base.policy == ($cold + 7)) $"($where) group policy label ($base.policy)"
        let reads = (if $step == 1 {[{key: $keys.low, select: "Latest", seen: null}]} else if $step == 3 {[{key: $keys.unaffected, select: "Latest", seen: null}]} else {[]})
        let writes = [
            [{key: $keys.low, time: 60, edit: {Put: $"low ($ordinal)"}}, {key: $keys.high, time: 60, edit: {Put: $"high ($ordinal)"}}]
            [{key: $keys.low, time: 61, edit: {Put: $"conflict ($ordinal)"}}]
            [{key: $keys.target, time: 62, edit: {Put: (if $hot { $"red hot ($ordinal)" } else { $"red spread ($ordinal)" })}}]
            []
        ] | get $step
        check-checked $cmd (1000 + 10 * $ordinal + $step) 0 $writes $reads (["Committed" "Conflict" "Committed" "ReadOnly"] | get $step) $where
    } else {
        expect ($base.branch == 1 and $at == ($cold + 71) and $base.policy == ($cold + 7)) $"($where) sibling base"
        check-checked $cmd 901 1 [{key: 41, time: 70, edit: {Put: "sibling red"}}] [] "Committed" $where
    }
}

def scan-heads [value: any] {
    let kind = ($value | describe)
    if ($kind | str starts-with "record") {
        if ((($value | columns | sort) == ([digest policy slot] | sort))) {
            [$value]
        } else {
            $value | values | each {|v| scan-heads $v} | flatten
        }
    } else if ($kind | str starts-with "list") or ($kind | str starts-with "table") {
        $value | each {|v| scan-heads $v} | flatten
    } else {
        []
    }
}

def head-at [built: record, slot: int] {
    expect ($slot >= 0 and $slot < ($built.heads | length)) $"head slot ($slot) is outside the chain"
    $built.heads | get $slot
}

def expect-head [head: record, built: record, where: string] {
    let want = (head-at $built $head.slot)
    expect ($head.digest == $want.digest) $"($where) head digest at ($head.slot)"
    expect ($head.policy == $want.policy) $"($where) head policy at ($head.slot)"
}

def check-outcome [outcome: record, want: record, built: record, where: string] {
    expect ($outcome.verdict == $want.verdict) $"($where) verdict ($outcome.verdict) != ($want.verdict)"
    expect ($outcome.receipt.sequence == $want.slot) $"($where) sequence ($outcome.receipt.sequence)"
    expect ($outcome.receipt.events == $want.events) $"($where) events ($outcome.receipt.events) != ($want.events)"
    expect ($outcome.receipt.store_id == $built.domain) $"($where) store id"
}

def expected-checks [built: record, cold: int, phase: record] {
    let cuts = ($built.cuts | first $phase.cuts)
    let forks = ($built.fork_cuts | first $phase.forks)
    let last = (if ($cuts | is-empty) { null } else { $cuts | last })
    let tip = (if $last == $phase.tip { [] } else { [$phase.tip] })
    let views = (($cuts | each {|t| {branch: 0, through: $t}}) | append ($forks | each {|t| {branch: 1, through: $t}}) | append ($tip | each {|t| {branch: 0, through: $t}}))
    let ranked = ($views | each {|v| text-match-count $built.records $built.branches $v.branch $v.through 1 255 $phase.erase $phase.deny "red" })
    let entries = ($views | each {|v|
        visible-docs $built.records $built.branches $v.branch $v.through
        | where {|d| $d.key >= 1 and $d.key < 255 and ($d.key not-in $phase.erase) and ($d.key not-in $phase.deny)}
        | length
    })
    let pages = (0..<($views | length) | each {|k| (page-count ($ranked | get $k) 8) + (page-count ($entries | get $k) 8)} | math sum)
    {
        views: ($views | length)
        points: (8 * ($views | length))
        pages: $pages
        feeds: ($views | each {|v| feed-pages $v.through 8} | math sum)
        deliveries: ($views | each {|v| feed-ids $built.records $built.branches $v.branch $v.through | length} | math sum)
        through: (($cuts | append $tip))
        first: {
            branch: 0
            cut: {
                checkpoint: ($cold + 4)
                commitment: ($built.commitments | get ($cold + 2))
                domain: $built.domain
                epoch: 1
                group: ($cold + 2)
                through: ($cold + 2)
            }
            policy: $phase.policy
        }
    }
}

def check-counters [actual: record, expected: record, where: string] {
    for field in [views points pages feeds deliveries] {
        let got = ($actual | get $field)
        let want = ($expected | get $field)
        expect ($got == $want) $"($where).($field) = ($got), expected ($want)"
    }
    expect ($actual.through == $expected.through) $"($where).through = ($actual.through | to nuon)"
    expect ($actual.first == $expected.first) $"($where) changed the first intermediate pin"
}

def check-results [c: record, built: record, cold: int, hot: bool] {
    # The example group and its four intermediate cuts.
    expect (($c.example.outcomes | length) == 4) "example outcome count"
    expect (($c.example.reused == [false false false false])) "example reused decisions"
    for j in 0..3 {
        let want = ($built.outcomes | where {|o| $o.slot == ($cold + 2 + $j)} | first)
        check-outcome ($c.example.outcomes | get $j) $want $built $"example ($j)"
    }
    # Every timed step: four positions, one conflict, one read-only.
    expect (($c.calls | length) == 16) "timed call count"
    for o in 0..15 {
        let call = ($c.calls | get $o)
        let step = ($call.step)
        let base = ($cold + 7 + 4 * $o)
        let keys = (timed-keys $o $hot)
        expect ($step.ordinal == $o) $"call ($o) ordinal"
        expect ($step.hot == $hot and $step.mode == "Ordered") $"call ($o) shape"
        expect ($step.base == $base and $step.first == ($base + 1) and $step.through == ($base + 4)) $"call ($o) positions"
        expect ($step.ids == [(1000 + 10 * $o) (1001 + 10 * $o) (1002 + 10 * $o) (1003 + 10 * $o)]) $"call ($o) ids"
        expect ($step.keys.low == $keys.low and $step.keys.high == $keys.high and $step.keys.other == $keys.other and $step.keys.unaffected == $keys.unaffected and $step.keys.target == $keys.target) $"call ($o) keys"
        expect ($step.points == 4 and $step.views == 2) $"call ($o) probe counts"
        expect (($step.batch.reused == [false false false false])) $"call ($o) reused decisions"
        expect (($step.batch.outcomes | length) == 4) $"call ($o) outcome count"
        for j in 0..3 {
            let want = ($built.outcomes | where {|o| $o.slot == ($base + 1 + $j)} | first)
            check-outcome ($step.batch.outcomes | get $j) $want $built $"call ($o) outcome ($j)"
        }
    }
    # Rejection, exact retry and the ordered feed.
    expect ($c.stale.Rejected == "Stale") "stale rejection"
    let stalled = (if $c.cell.mode == "Suffix" { "Limit" } else { null })
    expect ($c.stalled == $stalled) $"stalled refusal ($c.stalled)"
    expect (($c.refusals | length) == 3) "refusal count"
    expect (($c.refusals | get Rejected) == [Mismatch Stale Stale]) $"refusal order ($c.refusals | get Rejected)"
    expect ($c.retried == 17) $"exact retries ($c.retried)"
    expect (($built.cuts | first) == ($cold + 2)) "first recorded cut"
    expect (($built.cuts | last) == ($cold + 71)) "last recorded cut"
    expect (($built.cuts | window 2 | all {|w| $w.0 < $w.1})) "recorded cuts ascend"
    expect (($built.fork_cuts) == [($cold + 6) ($cold + 72)]) $"recorded fork pins ($built.fork_cuts)"
    expect (($built.records | length) == ($cold + 37)) $"committed update records (($built.records | length))"
    expect ($built.records | all {|r| $r.position not-in [($cold + 3)]}) "an aborted decision published a version"
    expect ((($built.outcomes | get id) | uniq | length) == ($built.outcomes | length)) "a request id was published twice"
    let bounded = (visible-records $built.records $built.branches 1 ($cold + 6))
    expect (($bounded | length) == ($cold + 2)) $"fork pin feed length (($bounded | length))"
    expect ($bounded | all {|r| $r.branch == 0}) "fork pin leaks a private change"
    let tip = ($cold + 72)
    let sibling = (visible-records $built.records $built.branches 1 $tip)
    expect ((($sibling | last).position == $tip) and (($sibling | last).request == 901)) "sibling feed position"
    expect (((($sibling | last).docs | get 0).key == 41)) "sibling feed change"
    expect (($built.records | where {|r| $r.branch == 1 and $r.position <= $tip} | length) == 1) "private branch records"
    expect ($built.records | where {|r| $r.branch == 0} | all {|r| $r.request != 901}) "sibling leaked to the parent feed"
    let parent = (feed-ids $built.records $built.branches 0 $tip)
    let committed = ($built.outcomes | where {|o| $o.branch == 0 and $o.events > 0} | get id)
    expect ($parent == $committed) $"parent feed order ($parent)"
}

def check-phases [c: record, built: record, cold: int] {
    let before = (expected-checks $built $cold {cuts: 4, forks: 0, tip: ($cold + 5), erase: [], deny: [], policy: 0})
    let current = (expected-checks $built $cold {cuts: 4, forks: 1, tip: ($cold + 7), erase: [7], deny: [], policy: ($cold + 7)})
    let post = (expected-checks $built $cold {
        cuts: ($built.cuts | length)
        forks: ($built.fork_cuts | length)
        tip: ($cold + 72)
        erase: [7]
        deny: []
        policy: ($cold + 7)
    })
    check-counters $c.before $before "before"
    check-counters $c.current $current "current"
    check-counters $c.post $post "post"
    expect ($c.post.first == $c.current.first) "post.first differs from current.first"
    expect (($c.post.through | first ($c.before.through | length)) == $c.before.through) "post.through does not extend before.through"
    expect (($c.post.through | last) == ($cold + 72)) "post.through tip"
}

def check-heads [c: record, built: record, cold: int] {
    let heads = (scan-heads $c)
    expect (($heads | length) > 0) "no heads in the case"
    for head in $heads {
        expect-head $head $built "trace"
    }
    expect ((($c.seed | first).before) == ($built.heads | get 0)) "learner starts at genesis"
    expect ((($c.seed | last).through) == ($built.heads | get ($cold + 7))) "learner caught the opened tip"
    expect ((($c.jobs | last).copy.through) == ($built.heads | get ($cold + 71))) "learner caught the last submitted cut"
    for j in 0..15 {
        let job = ($c.jobs | get $j)
        expect ($job.copy.before.slot == ($cold + 7 + 4 * $j)) $"job ($j) starts after its predecessor"
        expect ($job.copy.through.slot == ($cold + 11 + 4 * $j)) $"job ($j) installs four positions"
    }
    let slots = {
        durable: ($cold + 5)
        pending: ($cold + 5)
        base: ($cold + 7)
        stopped: ($cold + 7)
        opened: ($cold + 7)
        closed: ($cold + 71)
        pair: ($cold + 72)
    }
    for field in [durable pending base stopped opened closed pair] {
        let want = ($slots | get $field)
        let rows = ($c | get $field)
        expect (($rows | length) == (if $field == "pair" { 2 } else { 3 })) $"($field) row count"
        for row in $rows {
            expect ($row.snap.head.slot == $want) $"($field) head slot ($row.snap.head.slot), expected ($want)"
            expect ($row.projection.head.slot == $want) $"($field) projection head slot"
        }
    }
    let moved = ($built.heads | where {|h| $h.slot > 0 and $h.policy != ($built.heads | get ($h.slot - 1)).policy} | get slot)
    expect ($moved == [($cold + 7)]) $"policy revision moves at ($moved)"
    expect ($c.switch.learner.head.slot == ($cold + 71)) "switch learner head"
    for row in $c.switch.pair {
        expect ($row.head.slot == ($cold + 71)) "switch pair head"
    }
}

export def check-history [c: record] {
    let cold: int = $c.cell.cold
    let hot: bool = $c.cell.hot
    let domain = ($c.config.domain)
    expect (($domain | length) == 16 and ($domain | all {|b| ($b | describe) == "int" and $b in 0..255})) "invalid domain"
    let genesis = ($c.seed | first | get before)
    expect ($genesis.slot == 0 and $genesis.policy == 0) "genesis head is not slot zero"
    expect ($genesis.digest == (sha (hex $domain))) "genesis digest is not the domain digest"
    let texts = ($c.preimages | each {|t| $t | into string})
    expect (($texts | length) == ($cold + $POSITIONS)) $"preimage count (($texts | length)), expected ($cold + $POSITIONS)"

    let built = ($texts | enumerate | reduce --fold {
        heads: [$genesis]
        commitments: [$genesis.digest]
        records: []
        branches: [{parent: null, base: 0}]
        anchor: [0]
        left: 0
        policy: 0
        deny: []
        erase: []
        cuts: []
        fork_cuts: []
        outcomes: []
        domain: $domain
    } {|pair, seed|
        mut st = $seed
        let i = ($pair.index)
        let slot = ($i + 1)
        let text = ($pair.item)
        let segment = (segment-of $cold $i)
        let parsed = ($text | from json)
        expect (($parsed | length) == 2) $"preimage ($slot) is not a pair"
        let prior = ($parsed | get 0)
        let cmd = ($parsed | get 1)
        expect (([$prior $cmd] | to json -r) == $text) $"preimage ($slot) is not canonical JSON"
        expect ($prior == ($st.heads | last)) $"chain link ($slot) does not match the prior head"
        expect ($prior.slot == $i) $"preimage ($slot) skips a position"
        profile $cold $hot $i $slot $cmd
        let base = ($cmd.request.base)
        expect ($base.cut.domain == $domain) $"view ($slot) domain changed"
        expect ($base.cut.epoch == 1) $"view ($slot) epoch changed"
        let t = ($base.cut.through)
        expect ($t >= 0 and $t <= $prior.slot) $"view ($slot) names a future cut"
        expect ($base.cut.group == $t) $"view ($slot) group is not through"
        expect ($base.cut.checkpoint == ($t + 2)) $"view ($slot) checkpoint is not through plus two"
        expect ($base.cut.commitment == ($st.commitments | get $t)) $"view ($slot) commitment is not the pin at ($t)"
        expect ($base.policy == (($st.heads | get $t).policy)) $"view ($slot) policy label is not the head policy at ($t)"
        expect ($base.branch == $cmd.actor) $"view ($slot) branch is not the actor"

        let tag = ($cmd.request.action | columns | first)
        let head = {slot: $slot, digest: (sha $text), policy: (if $tag == "Policy" { $slot } else { $prior.policy })}

        mut verdict = "none"
        mut input: any = null
        mut writes = []
        mut marker_prior = 0
        mut marker_kind: any = null
        mut marker_branch = $base.branch
        mut docs = []
        mut kind = "none"
        if $tag == "Update" {
            let w = ($cmd.request.action.Update)
            $docs = (changed-docs $st.records $st.branches $base.branch $prior.slot $w $slot)
            $writes = $w
            $marker_prior = ($st.anchor | get $base.branch)
            $marker_kind = "Update"
            $kind = "update"
        } else if $tag == "Fork" {
            let fork = ($cmd.request.action.Fork)
            expect ($fork.child == ($st.branches | length) and $fork.owner == $fork.child) $"fork ($slot) is not the next child"
            $marker_kind = "Fork"
            $marker_branch = $fork.child
            $kind = "fork"
        } else if $tag == "Policy" {
            $marker_kind = $cmd.request.action
            $marker_branch = 0
            $kind = "policy"
        } else if $tag == "Checked" {
            let cert = ($cmd.request.action.Checked)
            $input = ($cert.input)
            $marker_branch = ($input.base.branch)
            $marker_prior = ($st.anchor | get ($input.base.branch))
            if ($input.base.policy != $st.policy) {
                $verdict = "Policy"
            } else {
                for w in $input.writes {
                    expect (($w.key not-in $st.erase) and ($w.key not-in $st.deny)) $"certified ($slot) writes a restricted key"
                }
                $verdict = (verdict $input $st $prior.slot)
            }
            expect ($verdict == $cert.verdict) $"independent verdict ($slot) is ($verdict), proposed ($cert.verdict)"
            if $verdict == "Committed" {
                $marker_kind = "Update"
                $writes = $input.writes
                $docs = (changed-docs $st.records $st.branches ($input.base.branch) $prior.slot $writes $slot)
                $kind = "update"
            } else {
                $marker_kind = "Control"
            }
        } else {
            fail $"command ($slot) has an unknown action"
        }

        let changes = ($docs | each {|d| {key: $d.key, time: $d.time, value: ([$d.previous $d.edit] | to json -r)}})
        let req_hash = if $tag == "Checked" {
            sha ([$cmd.actor $input $verdict] | to json -r)
        } else {
            sha ([$cmd.actor $cmd.request] | to json -r)
        }
        let marker = {branch: $marker_branch, prior: $marker_prior, request_hash: $req_hash, kind: $marker_kind}
        let all = ($changes | append {key: 255, time: 0, value: ($marker | to json -r)})
        let commitment = (seal $domain ($st.commitments | last) $st.left $slot $cmd.request.id $all)
        let left = (if (low-key $changes) { $slot } else { $st.left })

        if $kind == "update" {
            $st.records = ($st.records | append {position: $slot, request: $cmd.request.id, branch: $base.branch, docs: $docs})
            $st.anchor = ($st.anchor | upsert $base.branch $slot)
        } else if $kind == "fork" {
            $st.branches = ($st.branches | append {parent: $base.branch, base: $base.cut.through})
            $st.anchor = ($st.anchor | append $slot)
        } else if $kind == "policy" {
            $st.erase = ($st.erase | append $cmd.request.action.Policy.Erase)
        }
        if $segment in ["example" "timed"] {
            $st.cuts = ($st.cuts | append $slot)
        } else if $segment in ["fork" "sibling"] {
            $st.fork_cuts = ($st.fork_cuts | append $slot)
        }
        $st.policy = $head.policy
        $st.left = $left
        $st.heads = ($st.heads | append $head)
        $st.commitments = ($st.commitments | append $commitment)
        $st.outcomes = ($st.outcomes | append {
            slot: $slot
            id: $cmd.request.id
            branch: $base.branch
            verdict: $verdict
            events: ($docs | length)
        })
        $st
    })

    expect (($built.heads | length) == ($cold + $POSITIONS + 1)) "head count"
    expect (($built.commitments | length) == ($built.heads | length)) "commitment count"
    expect (($built.cuts | length) == 68) $"recorded branch-zero cuts (($built.cuts | length))"
    expect (($built.fork_cuts | length) == 2) "recorded fork pins"
    expect (($built.erase | sort) == [7]) "current erasure"
    expect (($built.deny | length) == 0) "current denial"
    expect ((($built.heads | last).policy) == ($cold + 7)) "current policy revision"
    check-heads $c $built $cold
    check-phases $c $built $cold
    check-results $c $built $cold $hot
    $built.heads
}
