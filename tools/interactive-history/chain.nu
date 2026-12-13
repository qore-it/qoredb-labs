# Rebuild the raw command chain, every head digest and every publication pin.
# The preimages are the only source; profiles come from the frozen workload.

use ./model.nu *

export const INTERACTIVE_IDS = [101 102 103 104 105 106 107 108 109 110 111 112 113 114 115 116 53 117 118 119 120 121 122 123 124 125 126 127]

export def branch-of [id: int] {
    if ($id in [103 108 120 125 126 127]) { 1 } else { 0 }
}

export def seed-slots [cold: int] {
    $cold + 2
}

# Cohort pin slots after the seed, including the one-position policy gap.
export def cohort-bounds [cold: int] {
    let s = (seed-slots $cold)
    let sizes = [4 4 4 4 4 4 1 1 1]
    mut out = []
    mut at = $s
    for k in 0..8 {
        if $k == 4 { $at = $at + 1 }
        let b = $at
        let a = ($b + ($sizes | get $k))
        $out = ($out | append {before: $b, after: $a})
        $at = $a
    }
    $out
}

# The frozen workload for the seed prelude and each interactive requester.
def profile [cold: int, i: int, slot: int, cmd: record] {
    let req = $cmd.request
    let base = $req.base
    expect ((($cmd | columns | sort) == ([actor request] | sort))) $"command ($slot) has extra fields"
    expect ((($base | columns | sort) == ([branch cut policy] | sort))) $"view ($slot) has extra fields"
    expect ((($base.cut | columns | sort) == ([checkpoint commitment domain epoch group through] | sort))) $"cut ($slot) has extra fields"
    if $i < $cold {
        expect ($cmd.actor == 0 and $req.id == ($i + 1)) $"cold command ($slot) identity changed"
        let act = $req.action
        expect (((($act | columns) | first) == "Update")) $"cold command ($slot) is not an update"
        expect ($act.Update == [{key: 200, time: 10, edit: {Put: "cold"}}]) $"cold command ($slot) payload changed"
        expect ($base.branch == 0) $"cold command ($slot) moved branch"
    } else if $i == $cold {
        expect ($cmd.actor == 0 and $req.id == 51 and $base.branch == 0) $"seed 51 identity changed"
        let act = $req.action
        expect (((($act | columns) | first) == "Update")) $"seed 51 is not an update"
        expect ($act.Update == [
            {key: 1, time: 10, edit: {Put: "2"}}
            {key: 2, time: 10, edit: {Put: "red"}}
            {key: 3, time: 10, edit: {Put: "on"}}
            {key: 4, time: 10, edit: {Put: "on"}}
            {key: 5, time: 10, edit: {Put: "original"}}
            {key: 7, time: 10, edit: {Put: "restricted"}}
        ]) $"seed 51 payload changed"
    } else if $i == ($cold + 1) {
        expect ($cmd.actor == 0 and $req.id == 52 and $base.branch == 0) $"fork identity changed"
        expect ($req.action == {Fork: {child: 1, owner: 1}}) $"fork rule changed"
        expect ($base.cut.through == ($cold + 1)) $"fork does not name the parent cut after the seed write"
    } else {
        let k = ($i - $cold - 2)
        let id = ($INTERACTIVE_IDS | get $k)
        expect ($req.id == $id) $"slot ($slot) expected requester ($id)"
        if $id == 53 {
            expect ($cmd.actor == 0 and $base.branch == 0) $"policy ($slot) is not the administrator on branch zero"
            expect ($slot == ((seed-slots $cold) + 17)) $"policy ($slot) is not in the fixed gap"
            expect ($req.action == {Policy: {Erase: 7}}) $"policy ($slot) rule changed"
        } else {
            expect ($cmd.actor == (branch-of $id)) $"requester ($id) actor ($cmd.actor) is not its branch"
            expect ($base.branch == $cmd.actor) $"requester ($id) base branch is not the actor"
            let act = $req.action
            expect (((($act | columns) | first) == "Checked")) $"requester ($id) is not certified"
            let cert = $act.Checked
            expect ((($cert | columns | sort) == ([input verdict] | sort))) $"certificate ($id) has extra fields"
            expect ($cert.input.actor == $cmd.actor and $cert.input.id == $req.id) $"certificate ($id) identity changed"
            expect ($cert.input.base == $base) $"certificate ($id) base differs from the request"
            expect ($cert.verdict in ["Committed" "ReadOnly" "Conflict" "Exists" "Policy"]) $"certificate ($id) verdict is unknown"
            check-input $cert.input $base.cut.domain
        }
    }
}

export def check-input [input: record, domain: list] {
    expect ((($input | columns | sort) == ([actor base id reads spans unique writes] | sort))) "input has extra fields"
    expect (($input.reads | length) <= 32 and ($input.writes | length) <= 4) "input exceeds a bound"
    expect ($input.base.cut.epoch == 1) "input base epoch changed"
    expect ($input.base.cut.through == $input.base.cut.group) "input base cut is not one group"
    expect ($input.base.cut.domain == $domain) "input base domain changed"
    for w in $input.reads {
        expect ($w.key != 255) "input reads the marker key"
        expect ((select-tag $w.select) in ["Latest" "Effective"]) $"input witness uses ($w.select)"
        if $w.seen != null {
            let id = ($w.seen | get 0)
            let time = ($w.seen | get 1)
            expect ($id.transaction > 0 and $id.transaction <= $input.base.cut.through) "input witness version is out of the cut"
            if (select-tag $w.select) == "Effective" {
                expect ($time <= ($w.select | get Effective)) "input witness time exceeds its bound"
            }
        }
    }
    mut end = 0
    for span in $input.spans {
        let start = ($span | get 0)
        let width = ($span | get 1)
        expect ($start >= $end and $width >= 1 and $width <= 16) $"span ($span) is invalid"
        let keys = ($input.reads | skip $start | first $width)
        expect (($keys | length) == $width) $"span ($span) is outside the reads"
        expect (($keys | window 2 | all {|p| $p.0.key + 1 == $p.1.key and $p.0.select == $p.1.select})) $"span ($span) is not contiguous"
        $end = $start + $width
    }
    let keys = ($input.writes | get key)
    expect (($keys | length) == ($keys | uniq | length)) "input writes a key twice"
    expect (not (255 in $keys)) "input writes the marker key"
    for w in $input.writes {
        expect (((($w.edit | columns) | first) == "Put") and (($w.edit.Put | str length) <= 512)) $"input write ($w.key) is invalid"
    }
    expect ($input.unique | all {|k| $k in $keys}) "unique key is not written"
}

export def seal [domain: list, previous: string, left: int, slot: int, id: int, changes: list] {
    let group = {first: $slot, number: $slot, items: [{id: $id, guard: null, changes: $changes}]}
    sha ([$domain "Batch" 1 $previous $left $group] | to json -r)
}

def low-key [changes: list] {
    $changes | any {|c| $c.key < 128}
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

# Build the whole chain from the raw preimages, deciding each certified cohort in order.
# Preimages must begin at the genesis head so every position is checkable from the domain digest.
export def build [case: record, cold: int, genesis: string] {
    let domain = $case.config.domain
    let texts = $case.preimages
    expect (($texts | length) == ($cold + 30)) "preimage count is not seed plus workload"
    ($texts | enumerate | reduce --fold {
        heads: [{slot: 0, digest: $genesis, policy: 0}]
        commitments: [$genesis]
        records: []
        branches: [{parent: null, base: 0}]
        anchor: [0]
        left: 0
        policy: 0
        deny: []
        erase: []
        policies: []
        commands: []
    } {|pair, seed|
        mut st = $seed
        let i = ($pair.index)
        let text = ($pair.item)
        let slot = ($i + 1)
        let parsed = ($text | from json)
        expect (($parsed | length) == 2) $"preimage ($slot) is not a pair"
        let prior = ($parsed | get 0)
        let cmd = ($parsed | get 1)
        expect (([$prior $cmd] | to json -r) == $text) $"preimage ($slot) is not canonical JSON"
        expect ($prior == ($st.heads | last)) $"chain link ($slot) does not match the prior head"
        expect ($prior.slot == $i) $"preimage ($slot) skips a position"
        profile $cold $i $slot $cmd
        let base = $cmd.request.base
        expect ($base.cut.domain == $domain) $"view ($slot) domain changed"
        expect ($base.cut.epoch == 1) $"view ($slot) epoch changed"
        let t = $base.cut.through
        expect ($t >= 0 and $t <= $prior.slot) $"view ($slot) names a future cut"
        expect ($base.cut.group == $t) $"view ($slot) group is not through"
        expect ($base.cut.checkpoint == ($t + 2)) $"view ($slot) checkpoint is not through plus two"
        expect ($base.cut.commitment == ($st.commitments | get $t)) $"view ($slot) commitment is not the pin at ($t)"
        expect ($base.policy == (($st.heads | get $t).policy)) $"view ($slot) policy label is not the head policy at ($t)"
        expect ($base.branch == $cmd.actor) $"view ($slot) branch is not the actor"

        let tag = ($cmd.request.action | columns | first)
        let next_policy = if $tag == "Policy" { $slot } else { $prior.policy }
        let head = {slot: $slot, digest: (sha $text), policy: $next_policy}

        mut verdict = "none"
        mut input: any = null
        mut writes = []
        mut marker_prior = 0
        mut marker_kind: any = null
        mut marker_branch = $base.branch
        mut docs = []
        mut kind = "none"
        if $tag == "Update" {
            let w = $cmd.request.action.Update
            $docs = (changed-docs $st.records $st.branches $base.branch $prior.slot $w $slot)
            $writes = $w
            $marker_prior = ($st.anchor | get $base.branch)
            $marker_kind = "Update"
            $kind = "update"
        } else if $tag == "Fork" {
            let fork = $cmd.request.action.Fork
            expect ($fork.child == ($st.branches | length) and $fork.owner == $fork.child) $"fork ($slot) is not the next child"
            $marker_kind = "Fork"
            $marker_branch = $fork.child
            $kind = "fork"
        } else if $tag == "Policy" {
            $marker_kind = $cmd.request.action
            $marker_branch = 0
            $kind = "policy"
        } else if $tag == "Checked" {
            let cert = $cmd.request.action.Checked
            $input = $cert.input
            $marker_branch = $input.base.branch
            $marker_prior = ($st.anchor | get $input.base.branch)
            if $input.base.policy != $st.policy {
                $verdict = "Policy"
            } else {
                for w in $input.writes {
                    expect (not ($w.key in $st.erase)) $"certified ($slot) writes an erased key"
                    expect (not ($w.key in $st.deny)) $"certified ($slot) writes a denied key"
                }
                $verdict = (verdict $input $st $prior.slot)
            }
            expect ($verdict == $cert.verdict) $"independent verdict ($slot) is ($verdict), proposed ($cert.verdict)"
            if $verdict == "Committed" {
                $marker_kind = "Update"
                let w = $input.writes
                $docs = (changed-docs $st.records $st.branches $input.base.branch $prior.slot $w $slot)
                $writes = $w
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
        let left = if (low-key $changes) { $slot } else { $st.left }

        if $kind == "update" {
            $st.records = ($st.records | append {position: $slot, request: $cmd.request.id, branch: $base.branch, docs: $docs})
            $st.anchor = ($st.anchor | upsert $base.branch $slot)
        } else if $kind == "fork" {
            let fork = $cmd.request.action.Fork
            $st.branches = ($st.branches | append {parent: $base.branch, base: $base.cut.through})
            $st.anchor = ($st.anchor | append $slot)
        } else if $kind == "policy" {
            let rule = $cmd.request.action.Policy
            let rtag = ($rule | columns | first)
            if $rtag == "Erase" { $st.erase = ($st.erase | append $rule.Erase) }
            if $rtag == "Deny" {
                let key = ($rule.Deny | get 0)
                if ($rule.Deny | get 1) { $st.deny = ($st.deny | append $key) } else {
                    $st.deny = ($st.deny | where {|k| $k != $key})
                }
            }
            $st.policies = ($st.policies | append {slot: $slot, kind: $rtag, key: (if $rtag == "Erase" { $rule.Erase } else { $rule.Deny | get 0 })})
        }
        $st.policy = $next_policy
        $st.left = $left
        $st.heads = ($st.heads | append $head)
        $st.commitments = ($st.commitments | append $commitment)
        $st.commands = ($st.commands | append {
            slot: $slot, id: $cmd.request.id, actor: $cmd.actor, branch: $base.branch,
            action: $tag, verdict: $verdict, input: $input, base: $base, writes: $writes
        })
        $st
    })
}
