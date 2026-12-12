# Architecture 006: generate a target from the protocol, observations from the reopened feed.
use std assert

const CHANNELS = [outcomes mirror offers schedule members left right left_slots right_slots heads]
const CONTROLS = [
    [name channels];
    [batch [outcomes]]
    [replicated [outcomes mirror]]
    [arrival [offers members]]
    [ordered_attempts [schedule members]]
    [local_logs [left right]]
    [latest [members heads]]
    [one_map [left right left_slots]]
    [both_maps [left right left_slots right_slots]]
]

def permutations [letters: list] {
    if ($letters | length) == 1 { return $letters }
    $letters | each {|letter|
        let rest = ($letters | where {|x| $x != $letter})
        permutations $rest | each {|suffix| $letter + $suffix}
    } | flatten
}

def encode [word: string] {
    $word | split chars | reduce -f 0 {|c, acc|
        6 * $acc + ({A:1 B:2 C:3 D:4 X:5} | get $c)
    }
}

def basis-worlds [] {
    let orders = (permutations [A B C D X])
    assert (($orders | uniq | length) == 120)
    $orders | each {|order|
        let schedule = (encode $order)
        0..15 | each {|mask|
            let word = ($order | split chars | where {|c|
                $c == X or ($mask | bits and ({A:1 B:2 C:4 D:8} | get $c)) != 0
            } | str join)
            {
                schedule:$schedule, word:$word,
                world:{id: $"($order)-($mask)", context: $"n($word | str length)", required:(encode $word)}
            }
        }
    } | flatten
}

def merge-lanes [placed:string, other:string, slots:int] {
    mut p = 0
    mut q = 0
    mut result = ""
    let a = ($placed | split chars)
    let b = ($other | split chars)
    let size = ($a | length) + ($b | length) - 1
    for i in 0..<$size {
        if ($slots | bits and (1 | bits shl $i)) != 0 {
            let event = ($a | get $p)
            if $event == X {
                assert (($b | get $q) == X)
                $q += 1
            }
            $result += $event
            $p += 1
        } else {
            let event = ($b | get $q)
            assert ($event != X)
            $result += $event
            $q += 1
        }
    }
    assert ($p == ($a | length) and $q == ($b | length))
    $result
}

def check-word [row: record] {
    assert (($row | columns | sort) == [heads left left_slots members right right_slots word])
    let events = ($row.word | split chars)
    assert ($row.members == ($events | sort | str join))
    for route in [[name letters slots]; [left [A B X] left_slots] [right [C D X] right_slots]] {
        let local = ($events | enumerate | where {|e| $e.item in $route.letters})
        assert (($row | get $route.name) == ($local | get item | str join))
        assert (($row | get $route.slots) == ($local | each {|e| 1 | bits shl $e.index} | math sum))
    }
    let heads = ([$row.left $row.right] | each {|s| $s | split chars | last} | str join)
    assert ($row.heads == $heads)
    assert ((merge-lanes $row.left $row.right $row.left_slots) == $row.word)
    assert ((merge-lanes $row.right $row.left $row.right_slots) == $row.word)
}

def checked-log [log: path, expected: list] {
    let text = (open --raw $log)
    assert (not ($text | str contains "test result: FAILED"))
    let marker = "test reopened_history_basis ... "
    let suites = ($text | parse -r '(?ms)^running 1 test\n(?<body>.*?)^test result: (?<result>[^\n]+)' | where {|s|
        $s.body | str contains $marker
    })
    assert (($suites | length) == 1 and ($suites.0.result | str starts-with "ok. 1 passed; 0 failed; 0 ignored;"))
    let lines = ($suites.0.body | lines | where {|s| $s != ""})
    assert (($lines | length) == 262 and ($lines | last) == "ok")
    let rows = ($lines | drop 1 | enumerate | each {|e|
        let data = ($e.item | split row "basis-word ")
        let prefix = if $e.index == 0 { $marker } else { "" }
        assert (($data | length) == 2 and $data.0 == $prefix)
        $data.1 | from json
    } | sort-by word)
    assert (($rows | get word) == $expected)
    for row in $rows { check-word $row }
    $rows
}

def search [bin:path, profile:string, output:path, inputs:list, readings:record] {
    let target = {
        schema:"qoredb-goals/target/v1", task:{task:qoredb.multi-pb, failure_family:order-reconstruction}
        loss_budget:(if $profile == loss { 1 } else { 0 })
        worlds:($inputs | get world)
    }
    let static_offers = (encode "ABCDX")
    let rows = ($inputs | each {|x|
        let r = ($readings | get $x.word)
        let arrival = if $profile == fixed { $x.schedule } else { $static_offers }
        {id:$x.world.id, values:[
            $r.outcomes $r.outcomes $arrival $x.schedule $r.members
            $r.left $r.right $r.left_slots $r.right_slots $r.heads
        ]}
    })
    let plan = ($output | path join $"($profile)-target.json")
    let observed = ($output | path join $"($profile)-channels.json")
    $target | to json -r | save $plan
    let digest = (open --raw $plan | hash sha256)
    {
        schema:"qoredb-goals/channels/v1", target_sha256:$digest
        channels:$CHANNELS, controls:$CONTROLS, readings:$rows
    } | to json -r | save $observed
    let result = (^$bin synthesize --target $plan --channels $observed --json | complete)
    assert ($result.exit_code == 0) $result.stderr
    let report = ($result.stdout | from json)
    assert ($report.target_sha256 == $digest and $report.inventory_sha256 == (open --raw $observed | hash sha256))
    assert ($report.worlds == 1920 and $report.subsets == 1024 and not $report.qualification_evidence)
    let passed = ($report.controls | where {|c| $c.counterexample == null} | get name | sort)
    let predicted = match $profile {
        fixed => [arrival batch both_maps one_map ordered_attempts replicated]
        flexible => [batch both_maps one_map ordered_attempts replicated]
        loss => [replicated]
    }
    assert ($passed == $predicted) $"unexpected ($profile) controls: ($passed)"
    {profile:$profile, report:$report}
}

def main [log: path, output: path, --release] {
    assert (not ($output | path exists)) "use a fresh output directory"
    let note = (open docs/research/basis-006.json)
    let plan = (open --raw docs/research/basis-protocol.md | hash sha256)
    assert ($plan == $note.change.plan_sha256) "changed basis protocol"
    let bin = if $release { "target/release/qoredb-goals" } else { "target/debug/qoredb-goals" }
    let inputs = (basis-worlds)
    let expected = ($inputs | get word | uniq | sort)
    assert (($inputs | length) == 1920 and ($expected | length) == 261)
    let records = (checked-log $log $expected)
    let readings = ($records | reduce -f {} {|r, acc|
        $acc | insert $r.word {
            outcomes:(encode $r.word), members:(encode $r.members)
            left:(encode $r.left), right:(encode $r.right)
            left_slots:$r.left_slots, right_slots:$r.right_slots, heads:(encode $r.heads)
        }
    })
    assert ($readings.ABX.left != $readings.BAX.left)
    assert (($readings.ACX | select left right heads members) == ($readings.CAX | select left right heads members))
    assert ($readings.ACX.left_slots != $readings.CAX.left_slots)
    # A foreign map of the same length can decode cleanly to the wrong order.
    let acx = ($records | where word == ACX | get 0)
    assert ((merge-lanes $acx.left $acx.right $readings.CAX.left_slots) == "CAX")
    mkdir $output
    let reports = ([fixed flexible loss] | each {|p| search $bin $p $output $inputs $readings})
    let artifact = ({plan_sha256:$plan, reopened:$records, searches:$reports} | to json -r)
    assert (($artifact | hash sha256) == $note.evidence_sha256) "changed basis evidence"
    $artifact | save ($output | path join basis.json)
    $reports | each {|r|
        {profile:$r.profile, subsets:$r.report.subsets, distinguish:$r.report.separating_subsets,
            minimal:($r.report.minimal_sets | length), pairs:$r.report.pairs_requiring_separation}
    }
}
