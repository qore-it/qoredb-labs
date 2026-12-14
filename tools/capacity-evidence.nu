#!/usr/bin/env nu
use std assert
use capacity-bill.nu calculate
use capacity-oracle.nu logical
use capacity-study.nu [name staircase resources alternatives]
use capacity-fleet.nu fleet

def sha [path:path] {open --raw $path | hash sha256}
def stage [dir:path file:string] {open --raw ($dir | path join $"($file).out") | from json}

def frozen [d:path] {
    let pin = sha ($d | path join cross.sha256)
    assert ($pin == 'fd35621e329c511767fc9a5fcb00c4e50f774f50995f4531380357d7c9aa1e44')
    for file in [cross.sha256 frozen.sha256] {
        let rows = open --raw ($d | path join $file) | lines | parse '{sha}  {path}'
        for r in $rows {assert ($r.sha == (sha ($d | path join $r.path))) $"changed input: ($r.path)"}
    }
    let docs = [plan.json protocol.md fleet.md cross.md] | each {|f|
        let hash = sha ($d | path join $f)
        assert ($hash == (sha $"docs/research/capacity-($f)"))
        {file:$f sha:$hash}
    } | transpose -ird
    let plan = open ($d | path join plan.json)
    let admission = open ($d | path join admission.nuon)
    let prior = stage $d first-27
    assert (($prior | length) == 27 and $prior.26.note == (open docs/research/domain-026.json))
    assert ($plan.domain_sha256 == $admission.pin and $admission.pin == $prior.26.note.evidence_sha256)
    assert ($admission.verified and $admission.files == 6354 and $admission.previous == $prior.26.run_id)
    assert (not $plan.qualification_evidence and $plan.validation == Ordered and $plan.publication == Grouped)
    for row in $admission.model {
        let raw = open ($d | path join $"($row.trial).json")
        let fg = $raw.offers | each {|o|$o.checked_ns - $o.start_ns} | math sum
        let copy = $raw.transfers.window.elapsed_ns | math sum
        assert ($fg == $row.fg_ns and $copy // 18 == $row.time_per_window)
        assert (($fg * 5 + 47999) // 48000 == $row.min_period_fg_us)
        assert (($copy * 190 + 2303999) // 2304000 == $row.min_period_copy_us)
    }
    {pin:$pin docs:$docs previous:$admission.previous plan:$plan}
}

def check [d:path label:string kind:string bound:record out:path bins:path restore:bool] {
    let root = $d | path join $label
    let measurement = stage $d $label
    let packet = open ($root | path join capacity.json)
    let receipt = stage $d $"restore-($label)"
    let pin = sha ($root | path join capacity.json)
    assert ($measurement.sha256 == $pin and $receipt.sha256 == $pin)
    assert ($receipt.ok and $receipt.restored == ($packet.rows | length) and $receipt.restored == $measurement.cells)
    assert ($receipt.crossings == $packet.crossings and $packet.crossings == $measurement.crossings)
    assert (not $packet.qualification_evidence and not $receipt.qualification_evidence and not $measurement.qualification_evidence)
    assert ($packet.kind == $kind and $measurement.kind == $kind and $packet.schema == 'qoredb-capacity/record/v1')
    assert ($packet.plan_sha256 == $bound.docs."plan.json" and $packet.protocol_sha256 == $bound.docs."protocol.md")
    assert ($packet.prefix == (sha ($root | path join prefix.json)))
    let prefix = open ($root | path join prefix.json)
    assert ($prefix.shallow.head.slot == 24 and $prefix.deep.head.slot == 152)
    assert ($prefix.shallow.config == $prefix.deep.config and $prefix.shallow.config.placement == [10 20 30])
    assert ($prefix.losses.signal == [9 9] and $prefix.losses.phase == [Accepted Applied])
    assert ($prefix.losses.recovered.slot == [9 10] and $prefix.losses.receipt.sequence == [9 10])
    assert ($prefix.losses.changed_rejected == [true true] and ($prefix.exams | length) == 20)
    assert ($prefix.held == (sha ($root | path join subscriber.json)))
    assert ($receipt.groups == ($packet.rows.case.groups | math sum))
    let recovery = open ($d | path join $"restore-($label)" recovery.json)
    assert ($recovery.case == $packet.rows.case)
    assert ($recovery | all {|r|$r.restore_ns > 0 and $r.open_ns > 0 and $r.checked_ns > 0 and $r.retry_ns > 0 and $r.certified == 4 * $r.case.groups})
    assert ($receipt.certified_retries == ($recovery.certified | math sum))
    if $restore {
        let target = $out | path join $"restored-($label)"
        let result = ^timeout -k 20s 14400s ($bins | path join qoredb-reference) capacity-verify $root $pin $target | complete
        assert ($result.exit_code == 0 and ($result.stdout | from json) == $receipt) $result.stderr
        assert ((open ($target | path join recovery.json)).case == $recovery.case)
    }
    {pin:$pin packet:$packet recovery:$recovery prefix:$prefix}
}

def oracle [d:path native:record] {
    let rows = $native.packet.rows | uniq-by history
    assert (($rows | length) == 3)
    $rows | each {|row|
        let dir = $d | path join native (name $row.case)
        let history = open ($dir | path join history.json)
        let raw = open ($dir | path join trace.json)
        let made = logical $history $raw.offers $row.case
        assert ($made.history == $row.history and $made.answers == $row.answers)
        assert (($history | first $made.start) == ($native.prefix.log | first $made.start))
        assert ($history.0.receipt.store_id == $native.prefix.shallow.config.domain)
        $made | merge {head:$row.head validation:$row.validation}
    }
}

def cell [dir:path row:record reference:list held:string times:record] {
    let c = $row.case
    let path = $dir | path join (name $c)
    assert ((open ($path | path join receipt.json)) == $row)
    for key in [history raw detail seal] {
        let f = if $key == raw {'trace.json'} else {$"($key).json"}
        assert ((sha ($path | path join $f)) == ($row | get $key)) $"hash: ($path)/($f)"
    }
    let raw = open ($path | path join trace.json)
    let info = open ($path | path join detail.json)
    let seal = open ($path | path join seal.json)
    let solution = $reference | where history == $row.history | get 0
    assert ($c == $raw.case and $raw.offers.trace == $solution.traces and $row.answers == $solution.answers)
    assert ($row.head == $solution.head and $row.validation == $solution.validation)
    assert ($solution.inventory == $info.inventory and $info.inventory.retained_bytes == $row.retained)
    assert ($solution.inventory.positions == $row.head.slot and $row.head.policy == $solution.policy.slot)
    let resume = $info.controls.resume
    assert ($resume.positions == $solution.feed and $resume.initial == 4 and $resume.saved_sha256 == $held)
    assert ($resume.following == ($solution.feed | length) - 4 and $resume.results == 16)
    assert ($info.controls.old_term_refused and $info.controls.old_grant_refused and $info.controls.erase_checked)
    assert ($info.voters.snapshot.member == [0 1 2] and $info.voters.0.snapshot.work.copied == $raw.through)
    assert ($info.voters | all {|v|
        ($v.snapshot.head == $row.head and $v.snapshot.pending == null and $v.publication.debt == 0
            and $v.publication.durable == $row.head.slot and $v.publication.mode == Grouped)
    })
    assert ($seal.head == $row.head and $seal.config.generation == 2 and $seal.config.design == Complete)
    assert ($seal.members.member == [0 1 2] and $seal.members.name == [learner '1' '2'])
    let stores = $seal.members.stores | flatten
    assert (($stores | length) == 12 and ($stores.frames | math sum) == $row.frames)
    assert (($stores.bytes | math sum) == $row.package and $seal.bytes == $row.package)
    let derived = calculate $raw
    assert ($derived.bill == $row.bill) $"accounting: ($path)"
    let b = $derived.bill
    let process = $info.resources_after
    let before = $info.resources_before
    let storage = {frames:$row.frames package:$row.package retained:$row.retained allocated:$info.footprint.allocated
        io_read:($process.read_bytes - $before.read_bytes) io_write:($process.write_bytes - $before.write_bytes)
        ticks:($process.system_ticks + $process.user_ticks - $before.system_ticks - $before.user_ticks)
        peak_rss_kib:$process.peak_rss_kib}
    let lifecycle = {promote_ns:$raw.promote_ns capture_ns:$info.backup_ns initial_open_ns:$info.open_ns
        other_ns:($info.until_capture_ns - $b.drain - $raw.promote_ns - $info.backup_ns - $info.open_ns)
        setup_ns:$info.meter_setup_ns?} | merge ($times | reject case)
    assert ($lifecycle.other_ns > 0)
    {id:(name $c) arm:($c.arm? | default Native) repeat:$c.repeat warm:$c.warm groups:$c.groups period_us:$c.period_us
        history_digest:$row.history ack_p99:$b.ack_ns.2 service_p99:$b.service_ns.2 checked_p99:$b.checked_ns.2
        busiest_voter:($b.voter | math max) accept_max:($b.accept | math max) learn_max:($b.learn | math max)
        wait_max:($b.contention | math max)} |
        merge ($b | reject ack_ns service_ns checked_ns voter accept learn contention) |
        merge ($derived | reject bill) | merge $storage | merge $lifecycle
}

def bills [d:path label:string record:record ref:list] {
    let root = $d | path join $label
    $record.packet.rows | zip $record.recovery | par-each --threads 4 --keep-order {|pair|
        cell $root $pair.0 $ref $record.prefix.held $pair.1
    }
}

def main [data:path fresh:path --bins:path = 'target/release' --restore --recorded] {
    let d = $data | path expand
    let out = $fresh | path expand
    let b = $bins | path expand
    let frozen = frozen $d
    assert (not ($out | path exists))
    mkdir $out
    let original = check $d native native $frozen $out $b $restore
    let crossed = check $d crossed cross $frozen $out $b $restore
    let native = $original.packet
    let cross = $crossed.packet
    assert ($native.prefix == $cross.prefix and $cross.comparison.source == $original.pin)
    assert ($cross.comparison.design == $frozen.docs."cross.md")
    let controls = stage $d controls
    assert ($controls.anchor == $crossed.pin and $controls.rejected == 53 and ($controls.tests | uniq | length) == 20)
    let limits = staircase $native $cross
    let logical = oracle $d $original
    let actual = bills $d native $original $logical
    let changed = bills $d crossed $crossed $logical
    assert (($actual | length) == 50 and ($changed | length) == 100)
    let all = $actual ++ $changed
    let input = resources $native $original.pin
    let fleet = fleet $d $input
    assert ($fleet.ok and not $fleet.qualification_evidence and $fleet.source_sha256 == $original.pin)
    assert ($input == (open ($d | path join resources.json)) and $fleet == (stage $d fleet))
    assert ($input == (open docs/research/capacity-resources.json) and (fleet docs/research $input) == $fleet)
    let free = alternatives $cross
    let measurements = $all | to tsv
    let packet = {schema:'qoredb-capacity/joint/v1' qualification_evidence:false binding:$frozen
        source:$original.pin comparison:$crossed.pin prefix:$native.prefix
        controls:$controls histories:($logical | each {|r|$r | reject traces feed})
        limits:$limits selection:$free resources:$input fleet_sha256:($fleet | to json -r | hash sha256)
        costs_sha256:($measurements | hash sha256) cells:($all | length)
        groups:($all.groups | math sum) timely:($all.timely | math sum) payload:($all.payload | math sum)
        certified_retries:($all.certified | math sum)}
    let text = $packet | to json -r
    let digest = $text | hash sha256
    if $recorded {
        let note = open docs/research/capacity-027.json
        assert ($note.evidence_sha256 == $digest and $note.task == $frozen.plan.task)
        assert ($note.change.plan_sha256 == $frozen.docs."protocol.md")
    }
    $measurements | save --raw ($out | path join costs.tsv)
    $text | save --raw ($out | path join packet.json)
    {sha256:$digest cells:$packet.cells groups:$packet.groups payload:$packet.payload timely:$packet.timely
        histories:($logical | length) controls:$controls.rejected certified_retries:$packet.certified_retries qualification_evidence:false} | to json -r
}
