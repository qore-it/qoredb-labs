#!/usr/bin/env nu
use std assert
use span-bound.nu ceiling
use span-failures.nu recoveries
use span-study.nu analyze

def sha [p:path] {open --raw $p | hash sha256}
def stage [d:path task:string] {open --raw ($d | path join $"($task).out") | from json}

def inputs [d:path] {
    let pin = sha ($d | path join frozen.sha256)
    assert ($pin == '78adf0c0b1dfdf0c4e064062d3c8bd059a460c0d0145a2ef2b8700a71c0aa42f')
    let entries = open --raw ($d | path join frozen.sha256) | lines | parse '{digest}  {path}'
    for row in $entries {assert ((sha ($d | path join $row.path)) == $row.digest) $"changed input: ($row.path)"}
    let files = [span-plan.json span-bound.json span-protocol.md] | each {|file|
        let hash = sha ($d | path join $file)
        assert ($hash == (sha $"docs/research/($file)"))
        {name:$file hash:$hash}
    } | transpose -ird
    let earlier = stage $d first-28
    let admission = open ($d | path join admission.nuon)
    let plan = open ($d | path join span-plan.json)
    assert (($earlier | length) == 28 and $earlier.27.note == (open docs/research/capacity-027.json))
    assert ($admission.checked == 5751 and $admission.previous == $earlier.27.run_id)
    assert ($plan.previous_sha256 == $earlier.27.note.evidence_sha256 and not $plan.qualification_evidence)
    assert ($plan.previous_sha256 == (sha ($d | path join capacity.json)))
    assert ((open ($d | path join capacity.json)).costs_sha256 == (sha ($d | path join capacity.tsv)))
    assert ($plan.positions * $plan.bytes_per_position * $plan.long_pairs <= $plan.pending_bytes)
    let bound = ceiling $d
    assert ($bound == (stage $d checked-bound))
    {frozen:$pin documents:$files plan:$plan prior:$admission.previous bound:$bound}
}

def check [d:path frozen:record] {
    let plan = $frozen.documents."span-plan.json"
    let protocol = $frozen.documents."span-protocol.md"
    let timed = open ($d | path join timed capacity.json)
    let faults = open ($d | path join faults report.json)
    for packet in [$timed $faults] {
        assert ($packet.plan_sha256 == $plan and $packet.protocol_sha256 == $protocol and not $packet.qualification_evidence)
    }
    let authority = stage $d timed
    let kills = stage $d faults
    assert ($authority.sha256 == (sha ($d | path join timed capacity.json)))
    assert ($kills.sha256 == (sha ($d | path join faults report.json)))
    assert ($authority.kind == span and $authority.cells == 40 and not $authority.qualification_evidence)
    assert ($kills.totals == $faults.totals and $kills.totals.recoveries == 36 and $kills.totals.kills == 12)
    let restored = stage $d restored
    let rechecked = stage $d identities
    let failures = stage $d recovered
    assert ($restored == $rechecked and $restored.ok and $restored.sha256 == $authority.sha256)
    assert ($restored.restored == 40 and $restored.groups == 768 and $restored.certified_retries == 6144)
    assert ($failures.record == $kills.sha256 and $failures.verified == 36 and $failures.ok)
    let negative = stage $d controls
    assert ($negative.anchor == $authority.sha256 and $negative.rejected == 80)
    assert ($negative.logical == 38 and $negative.fixed == 18 and $negative.rebound == 18 and $negative.other == 6)
    {timed:$authority.sha256 faults:$kills.sha256 reopened:$restored survivors:$failures controls:$negative}
}

def totals [rows:list] {
    let n = $rows.n | math sum
    let stage = $rows.release | math sum
    let paid = $rows.foreground | math sum
    let budget = 120832
    {pairs:$n timely:($rows.timely | math sum) position_acks:($rows.position_acks | math sum)
        cells:($rows | length) fits:($rows | where fit | length) occupancy:($rows | where busy | length)
        shortest_ns:($rows.release_min | math min) fastest_voter_ns:($rows.voter_min | math min)
        release_ns:($stage // $n) foreground_ns:($paid // $n)
        decision_fits:($rows.release_fits | math sum)
        full_equivalents:(($paid + $budget * $n - 1) // ($budget * $n))
        lowest_rate:($rows.served | math min) highest_rate:($rows.served | math max)}
}

def main [data:path fresh:path --recorded] {
    let d = $data | path expand
    let out = $fresh | path expand
    assert (not ($out | path exists))
    let frozen = inputs $d
    let checks = check $d $frozen
    let measured = analyze $d
    let failures = recoveries $d
    let cost = $measured.rows | to tsv
    let fleet = $measured.fleet | to json -r
    let recovery = $failures | to tsv
    let short = $measured.rows | where n == 16
    let rules = $short | group-by arm --to-table | each {|g|{arm:$g.arm} | merge (totals $g.items)}
    let oracle = $measured.oracle | where pairs == 16
    let upper = $oracle | where {|x|not ($x.passing | is-empty)} | length
    let all = totals $measured.rows
    assert ($all.pairs == $checks.reopened.groups and ($measured.rows.certified | math sum) == $all.pairs * 8)
    let record = {
        schema:'qoredb-span/joint/v1' qualification_evidence:false frozen:$frozen evidence:$checks totals:$all
        logical:$measured.logical fixed:$rules free:$upper opportunities:$measured.oracle
        service_sha256:($cost | hash sha256) fleet_sha256:($fleet | hash sha256) survival_sha256:($recovery | hash sha256)
    }
    let packet = $record | to json -r
    let key = $packet | hash sha256
    if $recorded {
        let decision = open docs/research/span-028.json
        assert ($decision.change.plan_sha256 == $frozen.documents."span-protocol.md")
        assert ($decision.evidence_sha256 == $key and $decision.task == $frozen.plan.task)
    }
    mkdir $out
    $cost | save --raw ($out | path join service.tsv)
    $recovery | save --raw ($out | path join survival.tsv)
    $fleet | save --raw ($out | path join fleet.json)
    $packet | save --raw ($out | path join packet.json)
    {sha256:$key cells:$all.cells groups:$all.pairs timely:$all.timely restores:$checks.reopened.restored
        retries:$checks.reopened.certified_retries recoveries:$checks.survivors.verified controls:$checks.controls.rejected
        qualification_evidence:false} | to json -r
}
