# Handoff 007. A correctly reported timing miss is still evidence.
use std assert

const PERIOD = 30000
const PAIRS = 16
const SERVICE_BUDGET = 384000
const P99_BUDGET = 150000
const RESTART_BUDGET = 2000000
const DRAIN_BUDGET = 2000000

# The driver alternates arm order across cells: odd cells reverse the arms.
def schedule [] {
    [
        {cold: 0, idle: 0, design: "Batch"}
        {cold: 0, idle: 0, design: "Frontier"}
        {cold: 32, idle: 0, design: "Frontier"}
        {cold: 32, idle: 0, design: "Batch"}
        {cold: 0, idle: 8, design: "Batch"}
        {cold: 0, idle: 8, design: "Frontier"}
        {cold: 32, idle: 8, design: "Frontier"}
        {cold: 32, idle: 8, design: "Batch"}
    ]
}

def repeat [count: int, value: list] {
    0..<$count | each { $value }
}

# Exact expected journal groups, rebuilt from fixture.rs and pace.rs.
def expected-samples [pin: record, n: int] {
    let seed = {id: 100, guard: null, changes: [
        {key: 1, time: 30, value: "base"}
        {key: 128, time: 30, value: "10"}
    ]}
    let winner = {id: 101, guard: {pin: $pin, pointer: 128, start: 10}, changes: [
        {key: 10, time: 40, value: "red"}
        {key: 130, time: 40, value: "red"}
    ]}
    let same_batch = {id: 102, guard: null, changes: [{key: 131, time: 40, value: "same-batch"}]}
    let delete = {id: 103, guard: null, changes: [
        {key: 10, time: 50, value: null}
        {key: 130, time: 50, value: null}
    ]}
    let independent = {id: 104, guard: null, changes: [{key: 5, time: 55, value: "solo"}]}
    let timed = (0..<$PAIRS | each {|i|
        let value = if $i < 10 { $"value-0($i)" } else { $"value-($i)" }
        let other = if $i == 0 {
            {key: 1, time: 10, value: "late"}
        } else {
            {key: ($i + 170), time: 70, value: $value}
        }
        {
            first: ($n + 5 + 2 * $i)
            number: ($n + 4 + $i)
            items: [
                {id: (1000 + 2 * $i), guard: null, changes: [{key: 160, time: (60 + $i), value: $value}]}
                {id: (1001 + 2 * $i), guard: null, changes: [$other]}
            ]
        }
    })
    [
        {first: $n, number: $n, items: [$seed]}
        {first: ($n + 1), number: ($n + 1), items: [$winner $same_batch]}
        {first: ($n + 3), number: ($n + 2), items: [$delete]}
        {first: ($n + 4), number: ($n + 3), items: [$independent]}
    ] | append $timed
}

# Exact expected (tag, outcome) multiset; repeated concurrency is order free.
def expected-tags [cold: int] {
    [
        [1 create ok]
        [12 pin ok]
        [$cold cold ok]
        [1 seed ok]
        [21 read ok]
        [1 kill_Prepared unknown]
        [3 recover ok]
        [3 restart_p ok]
        [1 no_partial Invalid]
        [1 kill_Closed unknown]
        [1 lost_ack ok]
        [25 replay ok]
        [1 wrong_retry Mismatch]
        [1 occupied Conflict]
        [1 delete ok]
        [1 phantom Conflict]
        [1 foreign_pin Scope]
        [1 missing Unavailable]
        [1 blocked Unavailable]
        [1 independent ok]
        [1 restart_b ok]
        [1 copy ok]
        [16 timed ok]
        [1 kill_Fenced unknown]
        [1 foreign_map Corrupt]
        [1 moved_retry ok]
        [1 stale Scope]
        [1 restart_a ok]
        [1 old_owner Stale]
    ] | each {|row| repeat $row.0 [$row.1 $row.2] } | flatten
}

def verify-work [span: record] {
    let keys = ["catalog_bytes" "closes" "copied_bytes" "decoded" "fences" "fetched_bytes" "gets" "lookups" "object_bytes" "puts"]
    assert (($span.work | columns | sort) == ($keys | sort)) $"unexpected work keys on ($span.tag)"
    for value in ($span.work | values) {
        assert (($value | describe) == "int" and $value >= 0) $"invalid work counter on ($span.tag)"
    }
}

def verify-case [case: record, want: record, position: int] {
    let config = $case.config
    assert ($config == $want) $"cell ($position) config ($config) != ($want)"
    assert ($config.cold in [0 32]) "unexpected cold"
    assert ($config.idle in [0 8]) "unexpected idle"
    assert ($config.design in ["Batch" "Frontier"]) "unexpected design"

    let n = ($config.cold + 1)
    let pin = $case.pin
    assert ($pin.epoch == 1) "seed epoch"
    assert ($pin.group == $n) "seed group"
    assert ($pin.through == $n) "seed through"
    assert ($pin.checkpoint == ($config.cold + 2)) "pin checkpoint"
    assert (($pin.domain | length) == 16) "pin domain width"
    assert (($pin.domain | all {|b| ($b >= 0) and ($b <= 255)})) "pin domain byte"
    assert ($pin.commitment =~ '^[0-9a-f]{64}$') "pin commitment"

    let spans = $case.timeline
    let trace = $case.trace
    let start = $trace.start_us
    let end = $trace.end_us
    assert (($spans | length) > 0) "empty timeline"
    assert (($case.wall_us >= $end) and ($case.wall_us > 0)) "wall time shorter than trace"

    for span in $spans {
        assert (0 <= $span.start_us and $span.start_us <= $span.end_us and $span.end_us <= $case.wall_us)
        assert ($span.service_us >= 0)
        if $span.tag not-in [create recover] {
            assert ($span.service_us <= $span.end_us - $span.start_us) "service exceeds elapsed time"
        }
        verify-work $span
    }

    # Exact control flow: names, outcomes and duplicated counts only; read and
    # replay interleaving with the paced pair loop is not constrained.
    let tags = ($spans | each {|span| [$span.tag $span.outcome]} | sort)
    assert ($tags == (expected-tags $config.cold | sort)) "timeline tags/outcomes differ"
    let control = ($spans | get tag | where {|name| $name not-in [read replay pin cold timed]})
    assert ($control == [
        create seed kill_Prepared recover restart_p no_partial kill_Closed recover restart_p
        lost_ack wrong_retry occupied delete phantom foreign_pin missing blocked independent
        restart_b copy kill_Fenced recover restart_p foreign_map moved_retry stale restart_a old_owner
    ]) "wrong publication, failure or restart order"

    # Service window: copy start through the final subscriber read, inclusive.
    let window = ($spans | where {|span| ($span.start_us >= $start) and ($span.end_us <= $end)})
    let service = ($window | get service_us | math sum)
    assert ($service == $trace.service_us) $"service sum ($service) != report ($trace.service_us)"
    let concurrent = ($window | get tag | where {|t| $t in [pin read replay]})
    assert (($concurrent | uniq --count | sort-by value | get count) == [1 5 20])
    let serial = ($window | get tag | where {|t| $t not-in [pin read replay]})
    assert (($serial | first 5) == [copy timed kill_Fenced recover restart_p])
    assert (($serial | skip 5 | all {|t| $t == "timed"}))
    let copy = ($spans | where {|span| $span.tag == "copy"})
    assert (($copy | length) == 1) "expected one copy span"
    let copy_work = ($copy | get 0).work
    let copy_bytes = ($window | get work.copied_bytes | math sum)
    assert (($copy | get 0).start_us >= $start) "copy starts before the trace window"
    assert (($window | where {|span| $span.tag == "kill_Fenced"} | length) == 1) "kill_Fenced outside service"
    assert (($window | where {|span| $span.tag == "recover"} | length) == 1) "post-copy recovery outside service"
    assert (($window | where {|span| $span.tag == "timed"} | length) == $PAIRS) "timed pair outside service"

    # Copy moves only the bounded active chain; cold/idle must not enlarge it.
    assert ($copy_work.copied_bytes > 0 and $copy_work.fetched_bytes == 2 * $copy_work.copied_bytes)
    assert (($copy_work.decoded == 0) and ($copy_work.fences == 0) and ($copy_work.object_bytes == 0)) "copy performed value work"
    assert ([$copy_work.gets $copy_work.puts $copy_work.closes $copy_work.lookups] == [8 4 1 4])

    # Bounded direct recovery: no full repair and at most eight replayed items.
    let recovery = ($spans | where {|span| $span.tag == "recover"})
    assert (($recovery | length) == 3) "expected three recoveries"
    for span in $recovery {
        let work = $span.work
        assert ($work.copied_bytes == 0) "recovery copied payload"
        assert ($work.fences == 0) "recovery fenced"
        assert ($work.puts == 0) "recovery wrote objects"
        assert (($work.decoded <= 8) and ($work.object_bytes == 0)) "recovery replayed too much"
        assert ($work.gets == 2 and $work.lookups == 2) "unexpected recovery fan-out"
    }
    assert (($recovery | get work.decoded) == [1 2 2])
    assert (($recovery | get work.closes) == [0 0 1])

    # Interrupted spans carry partial work but no answered reply.
    let kills = ($spans | where {|span| $span.tag | str starts-with "kill_"})
    assert (($kills | get tag | sort) == ["kill_Closed" "kill_Fenced" "kill_Prepared"]) "kill set"
    assert (($kills | get work.closes) == [0 1 2] and ($kills | get work.fences) == [0 0 2])
    assert (($kills | get work.puts) == [2 2 1])
    assert (($kills | get work.decoded) == [2 2 0])
    assert (($kills | get work.gets) == [4 4 2] and ($kills | get work.lookups) == [12 12 1])
    assert ($kills.0.work.catalog_bytes == 0 and $kills.1.work.catalog_bytes > 0)
    assert ($kills.0.work.object_bytes == $kills.1.work.object_bytes)
    assert ($kills.2.work.fetched_bytes == 2 * $kills.2.work.copied_bytes and $kills.2.work.copied_bytes > 0)

    # Five outer restarts. Their elapsed recovery is reported once; the spans
    # themselves must carry no service or work, so nothing is double counted.
    let restarts = ($spans | where {|span| $span.tag | str starts-with "restart_"})
    assert (($restarts | length) == 5) "expected five outer restarts"
    assert (($restarts | get tag | sort) == ["restart_a" "restart_b" "restart_p" "restart_p" "restart_p"]) "restart set"
    for span in $restarts {
        assert ($span.service_us == 0) "restart elapsed leaked into service"
        for value in ($span.work | values) {
            assert ($value == 0) "restart carried work"
        }
    }
    let restart_us = ($restarts | each {|span| $span.end_us - $span.start_us} | math max)

    # Four untimed race groups, then sixteen paced pairs on a fixed calendar.
    let samples = $trace.samples
    assert (($samples | length) == (4 + $PAIRS)) "sample count"
    let expected = (expected-samples $pin $n)
    assert (($samples | get group) == $expected) "committed groups differ"
    assert ($trace.delivered == ($samples | get group)) "subscriber delivered different groups"

    let acks = ($samples | get ack_us)
    assert (($acks | enumerate | skip 1 | all {|x| ($acks | get ($x.index - 1)) < $x.item})) "acks not increasing"
    assert (($samples | first 4 | all {|sample| $sample.ack_us < $start})) "untimed group after trace start"
    let first_timed = ($samples | get 4).ack_us
    assert ($first_timed >= $start) "timed pair before copy"

    let verified = $trace.verified_us
    assert (($verified | length) == (4 + $PAIRS)) "verification count"
    assert (($verified | enumerate | skip 1 | all {|x| ($verified | get ($x.index - 1)) < $x.item})) "verification not ordered"
    assert (($verified | enumerate | all {|x| $x.item >= ($acks | get $x.index)})) "verified before ack"
    assert (($verified | first 5 | all {|v| $v >= $first_timed})) "first delivery before first ack"
    assert (($verified | skip 5 | enumerate | all {|x| $x.item >= ($acks | get ($x.index + 5))})) "delivery before ack"
    assert (($verified | all {|v| $v <= $end})) "delivery after trace end"

    let timed = ($samples | skip 4)
    assert (($timed | length) == $PAIRS) "timed pair count"
    for pair in ($timed | enumerate) {
        let due = ($start + $PERIOD * $pair.index)
        assert ($pair.item.ack_us >= $due) $"pair ($pair.index) completed before its offer"
    }

    let offered = $trace.offered_us
    assert (($offered | length) == $PAIRS and $offered == ($offered | sort))
    let calls = ($window | where tag == timed)
    for pair in ($timed | enumerate) {
        let i = $pair.index
        let call = ($calls | get $i)
        let arrival = ($offered | get $i)
        assert ($arrival >= $start + $PERIOD * $i and $arrival <= $call.start_us)
        assert ($call.end_us <= $pair.item.ack_us)
        assert ($call.work.closes == 1 and $call.work.puts == (if $i == 0 {2} else {1}))
    }
    let footprint = $trace.footprint
    assert (($footprint | length) == 2 and ($footprint | all {|row| ($row | length) == 3}))
    for store in 0..<3 {
        let before = ($footprint | get 0 | get $store)
        let after = ($footprint | get 1 | get $store)
        assert ($before.store_id == $after.store_id and $after.head > $before.head)
    }
    let p99 = ($timed | enumerate | each {|pair|
        $pair.item.ack_us - ($start + $PERIOD * $pair.index)
    } | math max)
    let queue = ($timed | enumerate | each {|pair|
        let arrived = (((($pair.item.ack_us - $start) // $PERIOD) + 1))
        let bounded = if $arrived > $PAIRS { $PAIRS } else { $arrived }
        $bounded - $pair.index
    } | math max)
    let lag = ($samples | enumerate | each {|sample|
        ($sample.index + 1) - ($verified | where {|v| $v < $sample.item.ack_us} | length)
    } | math max)
    let oldest = ($verified | enumerate | each {|v|
        $v.item - ($acks | get $v.index)
    } | math max)
    let drain = ($end - ($start + ($PAIRS - 1) * $PERIOD))

    assert ($p99 == $trace.p99_us) "p99 differs from report"
    assert ($queue == $trace.peak_queue) "peak queue differs from report"
    assert ($lag == $trace.peak_lag) "peak lag differs from report"
    assert ($oldest == $trace.oldest_us) "oldest age differs from report"
    assert ($restart_us == $trace.restart_us) "restart differs from report"
    assert ($drain == $trace.drain_us) "drain differs from report"

    let pass = (($service <= $SERVICE_BUDGET) and ($p99 <= $P99_BUDGET) and ($restart_us <= $RESTART_BUDGET) and ($drain <= $DRAIN_BUDGET))
    assert ($pass == $trace.pass) "computed pass differs from report"

    {
        design: $config.design
        cold: $config.cold
        idle: $config.idle
        pairs: $PAIRS
        p99_us: $p99
        service_us: $service
        queue: $queue
        lag: $lag
        oldest_us: $oldest
        restart_us: $restart_us
        drain_us: $drain
        copy_bytes: $copy_bytes
        pass: $pass
    }
}

def main [log: path, output: path, --recorded] {
    assert (not ($output | path exists)) "use a fresh output file"
    let text = ((open --raw $log) | ansi strip | str replace --all (char cr) "")
    assert ($text !~ '(?m)^error: test failed\b') "cargo reported a failed test"
    let results = ($text | parse -r '(?m)^test result: (?<status>\w+)\.')
    if not ($results | is-empty) {
        assert (($results | get status | all {|status| $status == "ok"})) "a test suite did not pass"
    }

    let lines = ($text | lines)
    let case_lines = ($lines | enumerate | where {|line| ($line.item | str starts-with "handoff-case ")})
    assert (($case_lines | length) == 8) $"expected 8 handoff cases, found ($case_lines | length)"
    let markers = ($lines | enumerate | where {|line| ($line.item | str trim) == "handoff-complete: 8 cases"})
    assert (($markers | length) == 1) "expected exactly one completion marker"
    assert (($markers | get 0 | get index) > ($case_lines | last | get index)) "completion marker before final case"

    let raw = ($case_lines | each {|line| $line.item | str replace --regex '^handoff-case ' "" | str trim})
    let rows = ($raw | each { from json })
    assert (($rows | get config) == (schedule)) "case order or configuration differs"
    assert (($rows | get config | uniq | length) == 8) "configurations are not unique"

    let reports = ($rows | enumerate | each {|row| verify-case $row.item (schedule | get $row.index) $row.index})

    let payload = ((($raw | sort) | str join (char newline)) + (char newline))
    if $recorded {
        let note = (open docs/research/handoff-007.json)
        assert ((open --raw docs/research/handoff-protocol.md | hash sha256) == $note.change.plan_sha256)
        assert (($payload | hash sha256) == $note.evidence_sha256) "changed recorded handoff evidence"
    }
    $payload | save $output
    $reports | each {|report|
        $"($report.design) cold=($report.cold) idle=($report.idle) pairs=($report.pairs) p99_us=($report.p99_us) service_us=($report.service_us) peak_queue=($report.queue) peak_lag=($report.lag) verify_age_us=($report.oldest_us) restart_us=($report.restart_us) drain_us=($report.drain_us) copy_bytes=($report.copy_bytes) pass=($report.pass)"
    }
}
