# Reconstruct the small byte strings independently of the Rust journal.
use std assert

def frame [epoch: int, predecessor: int, requests: list] {
    let count = ($requests | length)
    [0 0 0 0 0 0 0 $epoch 0 0 0 0 0 0 0 $predecessor $count] | append ($requests | flatten)
}

def reads [design: string, old: int, durable: int] {
    if $design == "Mirror" and $durable == 0 {
        return [[W 0 0] [B $old $old]]
    }
    let extra = if $design == "Each" { $durable } else { $durable // 2 }
    [[W ($old + $extra) ($old + $durable)]]
}

def verify-restarts [case: record, old: int] {
    let design = $case.design
    let cuts = if $design == "Each" { [0 1 2] } else { [0 2] }
    let expected = ($cuts | each {|n| 0..$n | each {|ack| [$n $ack]}} | flatten)
    let cases = $case.outcome.restarts
    assert (($cases | each {|r| [$r.durable $r.delivered]}) == $expected)
    for r in $cases {
        let n = $r.durable
        let source = (reads $design $old $n)
        assert ($r.reopen.reads == $source)
        assert ($r.reopen.appends == [] and $r.reopen.imported_bytes == 0)
        assert (not $r.reopen.wait_for_expiry and not $r.retry.wait_for_expiry)
        let second = if $design == "Each" { reads $design $old ([$n 1] | math max) } else { [] }
        assert ($r.retry.reads == ($source | append $second))
        assert ($r.retry.appends == ($case.new.appends | skip $n))
        let copied = if $n == 0 { $case.new.imported_bytes } else { 0 }
        assert ($r.retry.imported_bytes == $copied)
    }
    $cases | length
}

def verify-world [case: record] {
    let kind = if $case.shape == "Claim" { 1 } else { 2 }
    assert ($case.prepared == [[1 $kind 10] [2 $kind 11]])
    let id = $case.winner
    let old = if $id == null { 0 } else { 1 }
    let site = match $case.design {
        "Private" => "A"
        "Mirror" => "B"
        _ => "W"
    }
    let chosen = if $old == 0 { [] } else { frame 1 0 [($case.prepared | get ($id - 1))] }
    let b = if $site == "B" { $chosen } else { [] }
    let w = if $site == "W" { $chosen } else { [] }
    assert ($case.reachable.b == $b and $case.reachable.w == $w)
    assert ($case.reachable.expired == ($site != "W"))
    assert ($case.new.wait_for_expiry == $case.reachable.expired)
    assert (not $case.old.wait_for_expiry and $case.old.imported_bytes == 0)
    let prior = if $old == 1 { [[$site 20]] } else { [] }
    let prior_reads = if $old == 1 { [[$site 0 0]] } else { [] }
    assert ($case.old.appends == $prior and $case.old.reads == $prior_reads)
    if $site == "A" {
        assert ($case.outcome == null and $case.new.appends == [])
        assert ($case.new.reads == [[W 0 0]] and $case.new.imported_bytes == 0)
        return 0
    }
    let requests = [[3 3 42] [4 4 0]]
    let separate = $case.design == "Each"
    let suffix = if $separate {
        frame 2 $old [$requests.0] | append (frame 2 ($old + 1) [$requests.1])
    } else {
        frame 2 $old $requests
    }
    let writes = if $separate { [[W 20] [W 20]] } else { [[W (23 + ($b | length))]] }
    assert ($case.new.appends == $writes and $case.new.imported_bytes == ($b | length))
    let checks = if $separate { reads $case.design $old 1 } else { [] }
    assert ($case.new.reads == (reads $case.design $old 0 | append $checks))
    assert ($case.outcome.witness == ($chosen | append $suffix))
    let feed = if $old == 0 { [3 4] } else { [$id 3 4] }
    assert ($case.outcome.feed == $feed)
    assert (($case.outcome.receipts | get id) == [3 4])
    assert (($case.outcome.receipts | get position) == [($old + 1) ($old + 2)])
    verify-restarts $case $old
}

def verify-group [cases: list] {
    let design = $cases.0.design
    let labels = ($cases | each {|c| [($c.winner | default 0) $c.delivered]})
    for wanted in [[0 false] [1 true] [1 false] [2 true] [2 false]] {
        assert ($wanted in $labels)
    }
    assert (($cases | length) == 5)
    let classes = ($cases | group-by {|c| $c.reachable | to nuon })
    let expected = if $design == "Private" { 1 } else { 3 }
    assert (($classes | columns | length) == $expected)
    for class in ($classes | values) {
        let acks = ($class | where delivered == true | get winner | uniq)
        let common = ([0 1 2] | where {|choice| $acks | all {|id| $id == $choice }})
        if $design == "Private" {
            assert (($acks | length) == 2 and ($common | is-empty))
        } else {
            assert (($class | get winner | uniq | length) == 1)
            assert (not ($common | is-empty))
        }
    }
    {
        design: $design
        shape: $cases.0.shape
        classes: ($classes | columns | length)
        progressed: ($cases | where {|c| $c.outcome != null } | length)
        restarts: ($cases | each {|c| verify-world $c } | math sum)
    }
}

def main [log: path, output: path] {
    let note = (open docs/research/publication-002.json)
    let plan = (open --raw docs/research/publication-protocol.md | hash sha256)
    assert ($plan == $note.change.plan_sha256) "publication plan changed"
    let text = (open --raw $log)
    assert (not ($text | str contains "test result: FAILED"))
    let suites = ($text | parse -r '(?ms)^running 7 tests\n(?<suite>.*?)^test result: ok\. 7 passed; 0 failed; 0 ignored;' | where {|s|
        $s.suite | str contains "test missing_owner ... "
    })
    assert (($suites | length) == 1) "expected one complete publication suite"
    let lines = ($suites.0.suite | lines)
    for control in [
        delayed_epoch_one_request_races_takeover
        expired_or_missing_sources_are_not_empty_prefixes
        incomplete_or_noncontiguous_frames_refuse
        mirror_import_is_atomic_and_self_contained
        mixed_authorities_cannot_overwrite_an_existing_prefix
        no_pair_can_straddle_the_window_or_publish_an_invalid_second_member
    ] {
        assert ($"test ($control) ... ok" in $lines) $"missing control: ($control)"
    }
    let cases = ($lines | where {|l| $l | str contains "publication-case " } | each {|l|
        let parts = ($l | split row "publication-case ")
        assert (($parts | length) == 2)
        $parts.1
    } | sort)
    assert (($cases | length) == 40)
    let rows = ($cases | each { from json })
    let checks = ([Each Batch Mirror Private] | each {|design|
        [Claim Joint] | each {|shape|
            verify-group ($rows | where {|c| $c.design == $design and $c.shape == $shape })
        }
    } | flatten)
    let raw = ($cases | str join (char newline)) + (char newline)
    assert (($raw | hash sha256) == $note.evidence_sha256) "publication evidence changed"
    assert (not ($output | path exists)) "use a fresh output file"
    $raw | save $output
    $checks
}
