use std assert
use capacity-bill.nu calculate
use capacity-study.nu name
use capacity-fleet.nu fleet
use span-oracle.nu [logical probes heads]

const ARMS = [Four Eight Log Span]

def grid [] {
    mut order = $ARMS
    mut rows = []
    for pass in ([[160000 100000 60000] [60000 100000 160000] [100000 160000 60000] [100000]] | enumerate) {
        for us in $pass.item {
            let n = if $pass.index == 3 {48} else {16}
            for arm in $order {
                $rows = $rows | append {arm:$arm warm:0 period_us:$us groups:$n repeat:($pass.index mod 3)}
            }
            $order = ($order | skip 1) ++ [$order.0]
        }
    }
    $rows
}

def phases [raw:record] {
    let arm = $raw.case.arm
    let prepared = $arm in [Log Span]
    let expected = if $arm == Four {14} else if $prepared {4} else {7}
    let services = $raw.offers | each {|o|
        let p = $o.pair
        let f = $p.decision
        let clocks = [$o.start $p.build $o.proposal $p.first_ack $o.ack]
        assert ($clocks == ($clocks | sort) and $f.calls == $expected)
        assert ($f.bytes <= $o.foreground.bytes and $f.accept == $o.foreground.accept and $f.learn == $o.foreground.learn)
        assert ($f.service.0 == 0 and $f.service.1 <= $o.foreground.service.1 and $f.service.2 <= $o.foreground.service.2)
        for i in [1 2] {
            assert (($f.accept | get $i) + ($f.learn | get $i) <= ($f.service | get $i))
            assert (($f.service | get $i) + ($f.wait | get $i) <= $o.ack - $o.proposal)
        }
        let post = if $arm == Four {
            let m = $p.early_flush
            assert ($m.start >= $p.first_ack and $m.end <= $o.ack)
            assert ($m.voters.member == [1 2] and ($m.voters | all {|v|
                $v.commits == 1 and $v.debt == 4 and $v.through == $o.trace.through - 4 and $v.service_ns + $v.wait_ns <= $m.end - $m.start
            }))
            $m.end - $m.start
        } else {
            assert ($p.early_flush == null and $p.first_ack == $o.ack)
            0
        }
        let material = if $prepared {
            assert ($p.identity =~ '^[0-9a-f]{64}$' and $p.deposits.member == [1 2])
            for d in $p.deposits {
                assert ($d.verified == 8 and $d.commands > 0 and ($d.owners | math min) > 0)
                assert (($d.image > 0) == ($arm == Span) and $d.image < $d.owners.1)
                assert (($d.stage_us + $d.build_us) * 1000 <= $o.proposal - $p.build)
            }
            assert (($p.deposits | select commands owners image | uniq | length) == 1)
            {image:($p.deposits.image | math sum) commands:($p.deposits.commands | math sum)
                objects:(($p.deposits.owners | flatten | math sum) - ($p.deposits.image | math sum))}
        } else {
            assert ($p.identity == null and ($p.deposits | is-empty))
            {image:0 commands:0 objects:0}
        }
        {prepare:($o.proposal - $p.build) decision:($o.ack - $o.proposal) client:($p.build - $o.start)
            first:($p.first_ack - $o.due) early:$post busy:($f.service | math max)
            wire:$f.bytes before:$o.foreground.bytes} | merge $material
    }
    let sum = $services | math sum
    let n = $raw.case.groups
    let budget = 120832
    let max_latency = $services.first | math max
    let timely = $services | where first <= 40000000 | length
    {prepare:$sum.prepare inputs:$sum.client release:$sum.decision first_flush:$sum.early
        release_bytes:$sum.wire writer_bytes:$sum.before image_bytes:$sum.image staged_commands:$sum.commands
        staged_objects:$sum.objects voter_min:($services.busy | math min) release_min:($services.decision | math min)
        release_max:($services.decision | math max) release_fits:($services.decision | where $it <= $budget | length)
        first_max:$max_latency first_timely:$timely paired:$n}
}

def established [root:path rows:list seed:record previous:record] {
    let unique = $rows | uniq-by history
    assert (($unique | length) == 2)
    $unique | each {|row|
        let dir = $root | path join (name $row.case)
        let log = open ($dir | path join history.json)
        let trace = open ($dir | path join trace.json)
        assert (($log | first 24) == $seed.log and $log.0.receipt.store_id == $seed.shallow.config.domain)
        let ref = logical $log (probes $trace.offers) $row.case.groups
        let chain = heads $seed.shallow.head $log
        assert ($ref.answers == $row.answers and $ref.history == $row.history)
        let control = $previous.histories | where groups == $ref.groups and start == 24 | get 0
        assert ($control.inventory == $ref.inventory and $control.answers == $ref.answers)
        $ref | merge {windows:$chain validation:$row.validation head:$row.head}
    }
}

def cell [root:path row:record reference:list held:string recovery:record] {
    let c = $row.case
    let dir = $root | path join (name $c)
    assert ($c == $recovery.case and $recovery.certified == $c.groups * 8)
    assert ($row == (open ($dir | path join receipt.json)))
    for key in [history raw detail seal] {
        let file = if $key == raw {'trace.json'} else {$"($key).json"}
        assert ((open --raw ($dir | path join $file) | hash sha256) == ($row | get $key))
    }
    let expected = $reference | where history == $row.history | get 0
    let raw = open ($dir | path join trace.json)
    let info = open ($dir | path join detail.json)
    let seal = open ($dir | path join seal.json)
    assert ($raw.case == $c and (probes $raw.offers | get trace) == $expected.traces)
    assert (($raw.transfers.window.through | skip 6) == $expected.windows)
    assert ($expected.head == $row.head and $expected.validation == $row.validation and $expected.answers == $row.answers)
    assert ($expected.inventory == $info.inventory and $row.retained == $info.inventory.retained_bytes)
    assert ($info.inventory.positions == $row.head.slot and $row.head.policy == $expected.policy.slot)
    assert ($info.controls.old_term_refused and $info.controls.old_grant_refused and $info.controls.erase_checked)
    let resume = $info.controls.resume
    assert ($resume.saved_sha256 == $held and $resume.positions == $expected.feed)
    assert ($resume.initial == 4 and $resume.following + 4 == ($expected.feed | length))
    assert ($seal.head == $row.head and $seal.config.generation == 2 and $seal.config.design == Complete)
    assert ($seal.members.member == [0 1 2] and $seal.members.name == [learner '1' '2'])
    let stores = $seal.members.stores | flatten
    assert (($stores.frames | math sum) == $row.frames and ($stores.bytes | math sum) == $row.package and $seal.bytes == $row.package)
    let installs = 8 + $c.groups * (if $c.arm == Four {2} else {1})
    let voters = $info.voters
    assert ($voters.snapshot.member == [0 1 2] and $voters.0.snapshot.work.copied == $raw.through)
    assert ($voters.publication.work.catalog_commits == [8 $installs $installs])
    assert ($voters | all {|v|
        $v.snapshot.head == $row.head and $v.snapshot.pending == null and $v.publication.debt == 0 and $v.publication.durable == $row.head.slot
    })
    let derived = calculate $raw
    let timing = phases $raw
    let b = $derived.bill
    assert ($b == $row.bill and $b.decision == $timing.release and $b.writer == $timing.release + $timing.prepare + $timing.inputs)
    let ledger = $raw.audits.progress.target.sequence
    let calls = if $c.arm == Four {4} else if $c.arm == Eight {2} else {3}
    assert (($ledger | math max) - ($ledger | math min) == $c.groups * $calls)
    let acked = 4 * ($timing.first_timely + $b.timely)
    {name:(name $c) arm:$c.arm period:$c.period_us repeat:$c.repeat n:$c.groups position_acks:$acked
        timely:$b.timely served:$b.served_bps fit:$b.reserved busy:$b.busy_fit due_p99:$b.ack_ns.2
        service_p99:$b.service_ns.2 checked_p99:$b.checked_ns.2 foreground:$b.foreground writer:$b.writer
        read:$b.read history:$b.history rpc_bytes:$b.rpc_bytes extra_flush:$derived.flush_ns
        audit:$b.audit peak_audit:$b.audit_peak copy:$b.copy install:$b.install copied_bytes:$b.copied_bytes
        peak_lag:$b.peak_debt owed:$b.end_debt learned_lag:$derived.learned_debt drain:$b.drain horizon:$b.horizon
        max_wait:$b.max_wait_ns peak_queue:$b.peak_waiting voter:($b.voter | math max)
        retained:$row.retained frames:$row.frames package:$row.package allocated:$info.footprint.allocated
        promote:$raw.promote_ns backup:$info.backup_ns restore:$recovery.restore_ns certified:$recovery.certified
        replay:$recovery.retry_ns open:$recovery.open_ns check:$recovery.checked_ns} | merge $timing
}

export def analyze [data:path] {
    let root = $data | path join timed
    let record = open ($root | path join capacity.json)
    let seed = open ($root | path join prefix.json)
    let previous = open ($data | path join capacity.json)
    let recovery = open ($data | path join restored recovery.json)
    assert ($record.kind == span and not $record.qualification_evidence and $record.crossings == [])
    assert ($record.rows.case == (grid) and $recovery.case == $record.rows.case)
    assert ($seed.shallow.head.slot == 24 and $seed.deep == null and $seed.shallow.config.placement == [10 20 30])
    assert ($seed.losses.signal == [9 9] and $seed.losses.phase == [Accepted Applied] and $seed.losses.changed_rejected == [true true])
    assert ((open --raw ($root | path join prefix.json) | hash sha256) == $record.prefix)
    assert ((open --raw ($root | path join subscriber.json) | hash sha256) == $seed.held)
    let refs = established $root $record.rows $seed $previous
    let rows = $record.rows | zip $recovery | par-each --threads 4 --keep-order {|pair|cell $root $pair.0 $refs $seed.held $pair.1}
    assert (($rows | length) == 40)
    let prices = $rows | group-by arm --to-table | each {|group|
        let input = $group.items | each {|row|
            let n = $row.n * 2
            {frames:(($row.frames * 1000000 + $row.retained - 1) // $row.retained)
                fg:(($row.foreground + $n - 1) // $n) voter:(($row.voter + $n - 1) // $n)}
        }
        let stats = {schema:'qoredb-capacity/resources/v1' qualification_evidence:false
            source_sha256:(open --raw ($root | path join capacity.json) | hash sha256)
            frame_low_ppm:($input.frames | math min) frame_high_ppm:($input.frames | math max)
            fg_min_ns:($input.fg | math min) fg_max_ns:($input.fg | math max)
            voter_min_ns:($input.voter | math min) voter_max_ns:($input.voter | math max)
            bytes_per_group:7552 positions:4}
        let stress = fleet docs/research $stats
        assert ($stress.ok and not $stress.qualification_evidence)
        {arm:$group.arm equivalent_four:$stats compute:$stress.compute
            prices:$stress.prices_sha256 scenarios:($stress.scenarios | where case in [FramesLow FramesHigh])}
    }
    let oracle = $rows | chunks 4 | each {|arms|
        let cells = $arms | where fit | get arm | sort
        {period:$arms.0.period repeat:$arms.0.repeat pairs:$arms.0.n passing:$cells
            fastest_mean:(($arms.release | math min) // $arms.0.n) fastest_single:($arms.release_min | math min)}
    }
    {rows:$rows fleet:$prices oracle:$oracle logical:($refs | each {|r|$r | reject traces feed windows})}
}
