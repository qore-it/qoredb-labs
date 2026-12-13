use std assert
use interactive-history/model.nu [sha hex]
use interactive-history/chain.nu seal
use serving-evidence.nu [natural projection]

const verdicts = [Committed Conflict Committed ReadOnly]
const events = [2 0 1 0]

export def proof-bytes [heads: list, base: int] {
    let rows = (1..4 | each {|n| {next:($heads | get ($base + $n)) votes:[0 1]}})
    [($heads | get $base) $rows] | to json -r | str length --utf-8-bytes
}

def pin [domain: list, position: int, commitment: string] {
    {domain:$domain epoch:1 group:$position through:$position checkpoint:($position + 2) commitment:$commitment}
}

# Reconstruct the two issued groups, including the one whose replies were dropped.
def history [domain: list] {
    let genesis = (sha (hex $domain))
    mut heads = [{slot:0 digest:$genesis policy:0}]
    mut pins = [(pin $domain 0 $genesis)]
    mut last = 0
    for n in 1..11 {
        let prior = ($heads | last)
        let at = if $n < 3 {$n - 1} else if $n < 7 {2} else if $n < 11 {6} else {3}
        let base = {branch:0 cut:($pins | get $at) policy:$prior.policy}
        let id = if $n in [1 2 11] {$n} else if $n < 7 {$n + 98} else {$n + 194}
        let action = if $n == 1 {
            {Update:[{key:7 time:1 edit:{Put:private}}]}
        } else if $n == 2 {
            {Policy:{Erase:7}}
        } else if $n == 11 {
            {Fork:{child:1 owner:1}}
        } else {
            let key = if $n < 7 {1} else {3}
            let i = $n - $at - 1
            let reads = match $i {
                1 => [{key:$key select:Latest seen:null}]
                3 => [{key:5 select:Latest seen:null}]
                _ => []
            }
            let writes = match $i {
                0 => [{key:$key time:30 edit:{Put:red}} {key:($key + 128) time:30 edit:{Put:joint}}]
                1 => [{key:($key + 1) time:40 edit:{Put:rejected}}]
                2 => [{key:$key time:30 edit:{Put:blue}}]
                _ => []
            }
            let input = {actor:0 id:$id base:$base reads:$reads spans:[] writes:$writes unique:[]}
            {Checked:{input:$input verdict:($verdicts | get $i)}}
        }
        let request = {id:$id base:$base action:$action}
        let text = ([$prior {actor:0 request:$request}] | to json -r)
        let head = {slot:$n digest:(sha $text) policy:(if $n >= 2 {2} else {0})}
        $heads = ($heads | append $head)
        let checked = $action.Checked?
        let tag = if $checked == null {[0 $request]} else {[0 $checked.input $checked.verdict]}
        let writes = if $n == 1 {$action.Update} else if $checked != null and $checked.verdict == Committed {
            $checked.input.writes
        } else {[]}
        let predecessor = if $n in [5 9] {{transaction:($n - 2) ordinal:0}} else {null}
        let changes = ($writes | each {|w|
            {key:$w.key time:$w.time value:([$predecessor $w.edit] | to json -r)}
        })
        let kind = if $n == 2 {$action} else if $n == 11 {"Fork"} else if ($changes | is-empty) {"Control"} else {"Update"}
        let marker = {
            branch:(if $n == 11 {1} else {0}) prior:(if $n in [2 11] {0} else {$last})
            request_hash:(sha ($tag | to json -r)) kind:$kind
        }
        let all = ($changes | append {key:255 time:0 value:($marker | to json -r)})
        let hash = (seal $domain ($pins | last | get commitment) $last $n $id $all)
        $pins = ($pins | append (pin $domain $n $hash))
        if not ($changes | is-empty) {$last = $n}
    }
    {heads:$heads fork:{branch:1 cut:$pins.11 policy:2}}
}

def batch [b base reused domain] {
    let outcomes = (0..3 | each {|i|
        let receipt = {events:($events | get $i) sequence:($base + $i + 1) store_id:$domain}
        {receipt:$receipt verdict:($verdicts | get $i)}
    })
    let probes = if $reused {0} else {2}
    assert ($b.outcomes == $outcomes and $b.reused == [$reused $reused $reused $reused]) "crash decisions"
    assert ($b.work == {edges:($probes // 2) hits:0 levels:0 probes:$probes workers:0})
}

export def check-crash [c: record] {
    let x = $c.crash
    let mode = $c.cell.mode
    let lose = $c.cell.burst
    let held = $mode in [Frontier Carry]
    let domain = $x.config.domain
    assert (($domain | length) == 16 and ($domain | all {|v| ($v | describe) == "int" and $v in 0..255}))
    assert ($domain != $c.config.domain and $x.config == ($c.config | update domain $domain))
    let expected = (history $domain)
    let heads = $expected.heads
    assert ($x.fork == $expected.fork) "wrong fork commitment"
    assert ($x.isolated == NoQuorum and $x.fenced == true and $x.mismatch == {Rejected:Mismatch})
    natural $x.elapsed_us
    batch $x.first 2 false $domain
    if $lose {
        assert ($x.second == null and $x.lost == 3 and $x.pressure == Unknown)
    } else {
        assert ($x.lost == 0 and $x.pressure == Limit)
        batch $x.second 6 false $domain
    }
    assert (($x.retried | length) == 2)
    batch $x.retried.0 2 true $domain
    batch $x.retried.1 6 true $domain

    for stage in [observed stopped reopened elected] {
        let before = $stage in [observed stopped]
        let elected = $stage == elected
        let open = $stage == reopened
        let records = ($x | get $stage)
        assert (($records | length) == (if $before {3} else {2}))
        let tip = if $stage == observed or ($open and $held) {6} else {10}
        let debt = if $held and not $open {4} else {0}
        let attempts = if $before {$tip} else if $elected {$debt} else {0}
        let groups = if $before {2 + (($tip - 2) // 4)} else {$attempts // 4}
        let replayed = if $before {0} else if $held {4} else {8}
        let bytes = if $debt == 0 {0} else {proof-bytes $heads ($tip - $debt)}
        for row in ($records | enumerate) {
            let id = $row.index + (if $before {0} else {1})
            let r = $row.item
            let s = $r.snap
            let a = $r.closure
            let w = $a.work
            let promises = if $before {1} else if $elected {3 - $id} else {0}
            let seals = if $before and $held {1} else {0}
            let learns = if $held {0} else {$groups}
            let bodies = if $mode == Frontier and $before {$groups} else {0}
            for counter in [...($s.work | values) ...($w | values) $s.bodies $s.ledger $s.projection] {natural $counter}
            assert ($s.member == $id and $s.term == (if $elected {3} else {1}))
            assert ($s.head == ($heads | get $tip)) $"($stage) wrong recovered head"
            assert ($s.pending == (if $open and $held {$heads.10} else {null})) "wrong tentative vote"
            assert ($s.ledger > 0 and $s.projection > 0 and ($s.bodies > 0) == ($mode == Frontier))
            assert (($s.work.ledger_bytes == 0) == $open)
            assert (($s.work | reject ledger_bytes) == {
                votes:$attempts learned:$attempts promises:$promises replayed:$replayed
                staged:0 copied:0 fetched:0 body_bytes:0
            })
            assert ($a.policy == $mode and $a.debt == $debt and $a.bytes == $bytes)
            assert ($a.durable == ($heads | get ($tip - $debt))) "wrong sealed prefix"
            assert (($w | reject ledger_us body_us overlap_us) == {
                ledger_writes:($promises + $groups + $seals + $learns) body_writes:$bodies learn_writes:$learns
                folds:(if $held and $before {$groups - 2} else {0}) held:($groups - $learns)
                seals:$seals peak_bytes:$bytes
            }) $"($stage) wrong closure counters"
            assert (($w.ledger_us == 0) == $open)
            if $mode != Frontier {assert ($w.body_us == 0)}
            if $mode != Overlap {assert ($w.overlap_us == 0)}
            if $before {
                projection $r Suffix ($tip - 2) 2 1 2 ($tip - 2) $held
            } else {
                projection $r Suffix $debt 0 0 0 $debt $held
                let stopped = ($x.stopped | get $id | get snap)
                assert ($stopped.bodies == $s.bodies and $stopped.projection < $s.projection)
                if $open {
                    assert ($stopped.ledger == $s.ledger)
                } else {
                    assert ($s.work.replayed + $s.work.votes == 8 and $stopped.ledger < $s.ledger)
                }
            }
        }
    }
}
