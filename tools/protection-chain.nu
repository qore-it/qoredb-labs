# Rebuild both commitments and the answer counts from the scheduled commands.

def fail [msg: string] {
    error make {msg: $msg}
}

def expect [ok: bool, msg: string] {
    if not $ok { fail $msg }
}

def hex [bytes: list] {
    let digits = ["0" "1" "2" "3" "4" "5" "6" "7" "8" "9" "a" "b" "c" "d" "e" "f"]
    $bytes | each {|b| [($digits | get ($b // 16)) ($digits | get ($b mod 16))] | str join } | str join
}

def sha [text: string] {
    $text | hash sha256
}

def span-pages [after: int, through: int, limit: int] {
    if $through <= $after { 1 } else { (($through - $after) + $limit - 1) // $limit }
}

# Canonical digest of the sixteen-byte domain used by Publisher::create.
def genesis [domain: list] {
    sha (hex $domain)
}

# Writes for foreground transaction ordinal `o` (1..=64).
def writes [o: int] {
    let slot = (($o - 1) mod 4)
    let key = (3 + $slot)
    let tile = (141 + $slot)
    let time = (100 + $o)
    if $o == 19 {
        [
            {key: $key, time: $time, edit: {Put: (0..31 | each {"q"} | str join " ")}}
            {key: $tile, time: $time, edit: {Put: (0..31 | each {"z"} | str join " ")}}
        ]
    } else {
        [
            {key: $key, time: $time, edit: {Put: $"red ($o)"}}
            {key: $tile, time: $time, edit: {Put: $"ash ($o)"}}
        ]
    }
}

# Fork ancestry: caps are the view's own head plus every ancestor's fork cut.
def caps [branches: list, branch: int, through: int] {
    mut out = []
    mut b = $branch
    mut cap = $through
    loop {
        $out = ($out | append {branch: $b, cap: $cap})
        let node = ($branches | get $b)
        if $node.parent < 0 { break }
        $cap = ([$cap $node.base] | math min)
        $b = $node.parent
    }
    $out
}

def visible-records [records: list, branches: list, branch: int, through: int] {
    let cs = (caps $branches $branch $through)
    $records | where {|r| $cs | any {|c| $c.branch == $r.branch and $r.position <= $c.cap}}
}

def docs-in [records: list, branches: list, branch: int, through: int] {
    visible-records $records $branches $branch $through | each {|r| $r.docs} | flatten
}

def latest-doc [docs: list, key: int] {
    $docs | where {|d| $d.key == $key} | sort-by id.transaction id.ordinal | last
}

def effective-doc [docs: list, key: int, at: int] {
    $docs | where {|d| $d.key == $key and $d.time <= $at} | sort-by time id.transaction id.ordinal | last
}

def exact-doc [docs: list, key: int, id: record] {
    $docs | where {|d| $d.key == $key and $d.id == $id} | first
}

def edit-text [edit: record] {
    let tag = ($edit | columns | first)
    if $tag == "Put" or $tag == "Restore" { $edit | get $tag } else { null }
}

# What a reader serves for a document after policy redaction.
def served-edit [doc: record, deny: list, erase: list] {
    if $doc.key in $erase { "Erased" } else if $doc.key in $deny { "Denied" } else { ($doc.edit | columns | first) }
}

# One bounded feed slice: visible Update records with position in (after, stop].
def feed-slice [records: list, branches: list, branch: int, after: int, stop: int, through: int] {
    let cs = (caps $branches $branch $through)
    $records | where {|r|
        $r.position > $after and $r.position <= $stop and ($cs | any {|c| $c.branch == $r.branch and $r.position <= $c.cap})
    }
}

def redacted-count [items: list, deny: list, erase: list] {
    $items | each {|r| $r.docs} | flatten | where {|d| ($d.key in $deny) or ($d.key in $erase)} | length
}

# Bounded red rank page: latest allowed doc per key 1..7, text token `red`.
def page-count [records: list, branches: list, branch: int, through: int, deny: list, erase: list] {
    let docs = (docs-in $records $branches $branch $through)
    let latest = (1..7 | each {|k|
        $docs | where {|d| $d.key == $k and not (($k in $deny) or ($k in $erase))} | sort-by id.transaction id.ordinal | last
    } | compact)
    let matched = ($latest | where {|d|
        let text = (edit-text $d.edit)
        $text != null and (($text | str lowercase | split row " ") | any {|t| $t == "red"})
    })
    span-pages 0 ($matched | length) 2
}

# Detached command text length: preimage is `[prior,command]` with no whitespace.
def cmd-len [text: string, prior: record] {
    ($text | str length) - (($prior | to json -r) | str length) - 3
}

export def check-history [case: record] {
    let cfg = $case.config
    expect (($cfg.design) == "Complete") "design is not Complete"
    expect (($cfg.generation) == 1) "generation is not one"
    expect (($cfg.domain | length) == 16) "domain is not sixteen bytes"
    expect ($cfg.domain | all {|v| ($v | describe) == "int" and $v >= 0 and $v < 256}) "invalid domain bytes"
    let root = (genesis $cfg.domain)
    expect (($case.empty.head.digest) == $root) "genesis does not seal the domain"
    expect (($case.empty.head.slot) == 0 and ($case.empty.head.policy) == 0) "empty head is not genesis"
    expect (($case.preimages | length) == 73) "expected 73 preimages"
    expect (($case.replies | length) == 64) "expected 64 foreground replies"

    mut heads = [{slot: 0, digest: $root, policy: 0}]
    mut fps = [$root]
    mut branches = [[parent base]; [-1 0]]
    mut records = []
    mut deny = []
    mut erase = []
    mut heads_of = [0 0 0]
    mut revision = 0
    mut last_left = 0
    mut pins = [8 8 8]

    for i in 0..72 {
        let text = ($case.preimages | get $i)
        let pair = ($text | from json)
        let prior = ($pair | get 0)
        let cmd = ($pair | get 1)
        let seq = ($i + 1)
        expect (($pair | length) == 2) $"preimage ($i) is not a pair"
        expect ($prior == ($heads | last)) $"commitment chain broke at ($seq)"
        let digest = (sha $text)

        let branch = if $i < 8 { [0 0 0 0 1 2 2 1] | get $i } else if $seq in [25 26 73] {0} else { ($i - 8) mod 3 }
        let id = if $i < 8 { $seq } else { 100 + ($i - 7) }

        let action = if $i == 0 {
            {Update: [{key: 1, time: 30, edit: {Put: "red"}}, {key: 2, time: 30, edit: {Put: "red red ash ash"}}]}
        } else if $i == 1 {
            {Update: [{key: 1, time: 40, edit: {Put: "blue"}}, {key: 129, time: 31, edit: {Put: "secret"}}, {key: 130, time: 32, edit: {Put: "restricted"}}]}
        } else if $i == 2 {
            {Fork: {child: 1, owner: 1}}
        } else if $i == 3 {
            {Fork: {child: 2, owner: 2}}
        } else if $i == 4 {
            {Update: [{key: 140, time: 50, edit: {Put: (0..13 | each {"gray"} | str join " ")}}]}
        } else if $i == 5 {
            {Update: [{key: 1, time: 10, edit: {Delete: "private"}}]}
        } else if $i == 6 {
            {Update: [{key: 131, time: 35, edit: {Put: "red blue"}}]}
        } else if $i == 7 {
            {Update: [{key: 2, time: 5, edit: {Put: "blue"}}]}
        } else if $i == 72 {
            {Update: [{key: 7, time: 200, edit: {Put: "red close"}}, {key: 145, time: 200, edit: {Put: "ash close"}}]}
        } else {
            let o = ($i - 7)
            if $o == 17 { {Policy: {Deny: [130 true]}} } else if $o == 18 { {Policy: {Erase: 129}} } else { {Update: (writes $o)} }
        }
        let kind = ($action | columns | first)

        # Fork 2 reuses the view captured before commit 2: cut one, policy zero.
        let through = if $i in [2 3] { 1 } else { $i }
        expect ($through <= $i) "base cut is ahead of the chain"
        let commitment = ($fps | get $through)
        let base = {
            branch: $branch
            cut: {domain: $cfg.domain, epoch: $cfg.generation, group: $through, through: $through, checkpoint: ($through + 2), commitment: $commitment}
            policy: $revision
        }
        let expected = {actor: $branch, request: {id: $id, base: $base, action: $action}}
        expect ($expected == $cmd) $"command at ordinal ($seq) did not match the workload"
        expect (([($heads | last) $expected] | to json -r) == $text) $"command at ordinal ($seq) has the wrong serialized profile"

        # Rebuild the published group and its seal commitment.
        let current = (docs-in $records $branches $branch $through)
        let marker_prior = if $kind == "Update" { ($heads_of | get $branch) } else { 0 }
        let marker_kind = if $kind == "Update" { "Update" } else if $kind == "Fork" { "Fork" } else { $action }
        let request_hash = (sha ([$branch ($expected | get request)] | to json -r))
        let marker = {branch: (if $kind == "Fork" { ($action.Fork | get child) } else { $branch }), prior: $marker_prior, request_hash: $request_hash, kind: $marker_kind}
        let changes = if $kind == "Update" {
            (($action | get Update) | enumerate | each {|w|
                let prev = (latest-doc $current $w.item.key)
                let previous = if $prev == null { null } else { $prev.id }
                {key: $w.item.key, time: $w.item.time, value: ([$previous $w.item.edit] | to json -r)}
            }) | append {key: 255, time: 0, value: ($marker | to json -r)}
        } else {
            [{key: 255, time: 0, value: ($marker | to json -r)}]
        }
        let group = {first: $seq, number: $seq, items: [{id: $id, guard: null, changes: $changes}]}
        let seal = ([$cfg.domain "Batch" $cfg.generation ($fps | get ($seq - 1)) $last_left $group] | to json -r)
        let committed = (sha $seal)
        expect (($cmd.request.base.cut | get group) == $through) "cut group is not the through"
        expect (($cmd.request.base.cut | get checkpoint) == ($through + 2)) "cut checkpoint is not through plus two"

        let lane_zero = if $kind == "Update" { (($action | get Update) | any {|w| $w.key < 128}) } else { false }
        if $lane_zero { $last_left = $seq }

        let newrev = if $kind == "Policy" { $seq } else { $revision }
        if $kind == "Fork" {
            expect ($branch == 0 and ($action.Fork | get owner) == ($action.Fork | get child)) "fork roles are wrong"
            expect (($action.Fork | get child) == ($branches | length)) "fork child is not the next branch"
            $branches = ($branches | append {parent: $branch, base: $through})
            $heads_of = ($heads_of | upsert ($action.Fork | get child) $seq)
        } else if $kind == "Policy" {
            let rule = ($action | get Policy)
            let tag = ($rule | columns | first)
            if $tag == "Deny" {
                let key = ($rule.Deny | get 0)
                let denied = ($rule.Deny | get 1)
                if $denied { if not ($key in $deny) { $deny = ($deny | append $key) } } else { $deny = ($deny | where {|k| $k != $key}) }
            } else if $tag == "Erase" {
                let key = ($rule.Erase)
                if not ($key in $erase) { $erase = ($erase | append $key) }
            }
            $revision = $seq
        } else {
            let docs = (($action | get Update) | enumerate | each {|w|
                {key: $w.item.key, id: {transaction: $seq, ordinal: ($w.index)}, time: $w.item.time, edit: $w.item.edit}
            })
            $records = ($records | append {position: $seq, request: $id, branch: $branch, docs: $docs})
            $heads_of = ($heads_of | upsert $branch $seq)
        }

        $fps = ($fps | append $committed)
        $heads = ($heads | append {slot: $seq, digest: $digest, policy: $newrev})

        # Foreground answer for the matching reply (ordinals 1..=64 at i=8..=71).
        if $i >= 8 and $i <= 71 {
            let o = ($i - 7)
            let pin = ($pins | get $branch)
            let payload = (4 + (cmd-len $text $prior))
            mut points = 0
            mut pages = 0
            mut deliveries = 0
            mut feed_pages = 0
            mut refusals = 0
            mut redactions = 0
            if $kind == "Update" {
                for w in ($action | get Update) {
                    $points += 1
                    if (($w.key in $deny) or ($w.key in $erase)) { $redactions += 1 }
                }
            } else {
                # check_policy: three stale pins times three stale reads.
                $refusals += 9
                if $o == 17 {
                    $points += 1
                    if (130 in $deny) { $redactions += 1 }
                    $points += 1
                } else {
                    $points += 1
                    if (129 in $erase) { $redactions += 1 }
                    $points += 1
                    if (130 in $deny) { $redactions += 1 }
                }
                let head = (feed-slice $records $branches $branch 0 ([8 $seq] | math min) $seq)
                $feed_pages += 1
                $deliveries += ($head | length)
                $redactions += (redacted-count $head $deny $erase)
            }
            $pages += (page-count $records $branches $branch $seq $deny $erase)
            $points += 1
            if (2 in $deny) or (2 in $erase) { $redactions += 1 }
            let followed = (feed-slice $records $branches $branch $pin $seq $seq)
            $feed_pages += (span-pages $pin $seq 8)
            $deliveries += ($followed | length)
            $redactions += (redacted-count $followed $deny $erase)
            if $o == 19 { $refusals += 1 }
            let receipt = {store_id: $cfg.domain, sequence: $seq, events: (if $kind == "Update" { ($action | get Update | length) } else { 0 })}
            let tally = {
                receipt: $receipt
                retry: (if $o == 19 { $receipt } else { null })
                points: $points
                pages: $pages
                deliveries: $deliveries
                feed_pages: $feed_pages
                refusals: $refusals
                redactions: $redactions
                payload_bytes: $payload
            }
            let answer = ($case.replies | get ($o - 1) | get answer)
            expect ($tally == $answer) $"answer counts at ordinal ($o) disagree"
            expect ($receipt.sequence == (8 + $o)) $"ordinal ($o) missed its position"
            $pins = ($pins | upsert $branch $seq)
        }
    }

    # Post-promotion audit and closing write.
    let retry19 = ($case.replies | get 18 | get answer.receipt)
    expect (($case.replies | get 18 | get answer.retry) == $retry19) "ordinal 19 must retry its own receipt"
    let len19 = (cmd-len ($case.preimages | get 26) (($case.preimages | get 26 | from json) | get 0))
    let len73 = (cmd-len ($case.preimages | get 72) (($case.preimages | get 72 | from json) | get 0))

    mut points = 0
    mut pages = 0
    mut deliveries = 0
    mut feed_pages = 0
    mut redactions = 0
    # Two raw old pins, three stale reads each.
    let refusals = 6

    for b in 0..2 {
        let docs = (docs-in $records $branches $b 72)
        $pages += (page-count $records $branches $b 72 $deny $erase)
        expect ((latest-doc $docs 2) != null) $"branch ($b) lost key two"
        $points += 1
        if (2 in $deny) or (2 in $erase) { $redactions += 1 }
        expect ((effective-doc $docs 2 30) != null) $"branch ($b) lost effective key two"
        $points += 1
        let items = (feed-slice $records $branches $b 0 72 72)
        $feed_pages += (span-pages 0 72 8)
        $deliveries += ($items | length)
        $redactions += (redacted-count $items $deny $erase)
    }
    let d0 = (docs-in $records $branches 0 72)
    let d1 = (docs-in $records $branches 1 72)
    let d2 = (docs-in $records $branches 2 72)
    expect (((edit-text ((latest-doc $d0 1) | get edit)) == "blue")) "the parent did not keep blue"
    expect ((((latest-doc $d1 1) | get edit | columns | first) == "Put")) "the fork did not keep its key one"
    expect ((((latest-doc $d2 1) | get edit | columns | first) == "Delete")) "the sibling deletion moved"
    expect (((latest-doc $d0 131) == null) and ((latest-doc $d1 131) == null)) "a sibling insert leaked"
    expect ((((latest-doc $d2 131) | get edit | get Put) == "red blue")) "the sibling insert is wrong"
    expect (((served-edit (latest-doc $d0 129) $deny $erase) == "Erased")) "key 129 is not erased"
    expect (((served-edit (latest-doc $d0 130) $deny $erase) == "Denied")) "key 130 is not denied"

    $points += 3
    for b in 0..2 { if ((latest-doc (docs-in $records $branches $b 72) 1) == null) { fail $"key one missing on ($b)" } }
    $points += 3
    $points += 1
    if (129 in $erase) { $redactions += 1 }
    $points += 1
    if (130 in $deny) { $redactions += 1 }

    let head = (feed-slice $records $branches 0 0 8 72)
    $feed_pages += 1
    $deliveries += ($head | length)
    $redactions += (redacted-count $head $deny $erase)
    let shown = ($head | each {|r| $r.docs} | flatten)
    expect (($shown | any {|d| $d.key == 130 and (served-edit $d $deny $erase) == "Denied"})) "the denied change is not delivered"
    expect (($shown | any {|d| $d.key == 129 and (served-edit $d $deny $erase) == "Erased"})) "the erased change is not delivered"

    $points += 1
    let pinned = (exact-doc (docs-in $records $branches 1 72) 2 {transaction: 8, ordinal: 0})
    expect ($pinned != null and $pinned.id == {transaction: 8, ordinal: 0}) "the exact pinned version is unreachable"

    let r1 = (docs-in $records $branches 1 7)
    let r2 = (docs-in $records $branches 2 6)
    $pages += (page-count $records $branches 1 7 $deny $erase)
    expect ((latest-doc $r1 2) != null) "old ranked cut lost key two"
    $points += 1
    expect ((effective-doc $r1 2 30) != null) "old ranked cut lost effective key two"
    $points += 1
    expect ((latest-doc $r2 1) != null) "old private cut lost key one"
    $points += 1
    expect ((latest-doc $r2 131) == null) "the old sibling saw the insert"
    $points += 1
    let rank = (page-rank $records $branches 1 7 $deny $erase)
    expect (($rank | each {|h| $h.key }) == [2 1]) "the old ranked cut is out of order"
    expect (((latest-doc $r1 2) | get id) == {transaction: 1, ordinal: 1}) "pinned key two moved"

    let old_rank_feed = (feed-slice $records $branches 1 0 7 7)
    $feed_pages += (span-pages 0 7 8)
    $deliveries += ($old_rank_feed | length)
    $redactions += (redacted-count $old_rank_feed $deny $erase)
    let old_private_feed = (feed-slice $records $branches 2 0 6 6)
    $feed_pages += (span-pages 0 6 8)
    $deliveries += ($old_private_feed | length)
    $redactions += (redacted-count $old_private_feed $deny $erase)

    let resume1 = (feed-slice $records $branches 1 7 72 72)
    $feed_pages += (span-pages 7 72 8)
    $deliveries += ($resume1 | length)
    $redactions += (redacted-count $resume1 $deny $erase)
    let resume2 = (feed-slice $records $branches 2 6 72 72)
    $feed_pages += (span-pages 6 72 8)
    $deliveries += ($resume2 | length)
    $redactions += (redacted-count $resume2 $deny $erase)

    # The closing write (request 165, sequence 73).
    let close = ($case.preimages | get 72 | from json | get 1 | get request | get action | get Update)
    for w in $close {
        $points += 1
        if (($w.key in $deny) or ($w.key in $erase)) { $redactions += 1 }
    }
    expect (($close | length) == 2) "the closing write is not two keys"
    let next_docs = (docs-in $records $branches 0 73)
    for w in $close { expect ((latest-doc $next_docs $w.key) != null) $"closing key ($w.key) is not visible" }
    $pages += (page-count $records $branches 0 73 $deny $erase)
    $points += 1
    if (2 in $deny) or (2 in $erase) { $redactions += 1 }
    let close_feed = (feed-slice $records $branches 0 72 73 73)
    $feed_pages += (span-pages 72 73 8)
    $deliveries += ($close_feed | length)
    $redactions += (redacted-count $close_feed $deny $erase)

    let final = {
        receipt: {store_id: $cfg.domain, sequence: 73, events: 2}
        retry: $retry19
        points: $points
        pages: $pages
        deliveries: $deliveries
        feed_pages: $feed_pages
        refusals: $refusals
        redactions: $redactions
        payload_bytes: (8 + $len19 + $len73)
    }
    expect ($final == $case.final_answer) "final answer counts disagree"
    expect (($heads | length) == 74) "history is not genesis plus 73 commits"
    $heads
}

# Ranked red page for a historical cut, evaluated like the branch reader.
def page-rank [records: list, branches: list, branch: int, through: int, deny: list, erase: list] {
    let docs = (docs-in $records $branches $branch $through)
    let keys = ($docs | get key | uniq)
    let latest = ($keys | each {|k|
        let doc = (latest-doc $docs $k)
        if ($doc == null) or ($k in $deny) or ($k in $erase) { return null }
        let text = (edit-text $doc.edit)
        if $text == null { return null }
        {key: $doc.key, transaction: $doc.id.transaction, ordinal: $doc.id.ordinal, text: $text}
    } | compact)
    let n = ($latest | length)
    let total = ($latest | each {|d| $d.text | split row " " | length} | math sum)
    let scored = ($latest | each {|d|
        let tokens = ($d.text | str lowercase | split row " ")
        let length = ($tokens | length)
        let found = ($tokens | where {|t| $t == "red"} | length)
        let numerator = (4 * $found * $total)
        let denominator = ($numerator + $total + 3 * $length * $n)
        {key: $d.key, transaction: $d.transaction, ordinal: $d.ordinal, numerator: $numerator, denominator: $denominator}
    } | where {|h| $h.key >= 1 and $h.key < 8 and $h.numerator > 0})
    $scored | sort-by -c {|a,b|
        let lhs = $a.numerator * $b.denominator
        let rhs = $b.numerator * $a.denominator
        if $lhs == $rhs {$a.key < $b.key} else {$lhs > $rhs}
    }
}
