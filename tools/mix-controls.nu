#!/usr/bin/env nu
use std assert
use mix-receipts.nu check-gate

def main [data:path scratch:path --auditor:path = 'target/release/mix-audit'] {
    assert (not ($scratch | path exists)) "use a fresh scratch directory"
    mkdir $scratch
    let proofs = ($scratch | path join proofs)
    cp -r ($data | path join proofs) $proofs
    let source = ($data | path join timing.out)
    let base = (open --raw $source | from json)
    let first = ($proofs | path join 0.json)
    let original = (open --raw $first)
    let parsed = ($original | from json)
    let file = ($scratch | path join timing.out)
    # Bind the altered proof into the report; rejection must not rely on a stale outer digest.
    let trials = [
        [name change];
        [wrong-peak {|r| $r | update 1.merge.peak_bytes 1}]
        [wrong-buffer {|r| $r | update 1.min_hold_bytes ($r.1.min_hold_bytes + 1)}]
        [no-buffer {|r| $r | update 1.min_hold_bytes null}]
        [suboptimal {|r| $r | update 1.merge.step_ns ($r.1.merge.step_ns - 1)}]
        [optimistic {|r| $r | update 1.ticket.step_ns ($r.1.ticket.step_ns + 1)}]
        [impossible {|r| $r | update 1.merge null}]
        [defer {|r| $r | update 1.merge.waves.0.start_ns 0}]
        [unpaid {|r| $r | update 1.merge.waves.0.end_ns 0}]
        [ninth {|r| $r | update 1.ticket.waves.0.take.0 9}]
        [missing-job {|r| $r | update 0.lanes.0 ($r.0.lanes.0 | drop 1)}]
        [late-stage {|r| $r | update 0.lanes.1.0.ready_ns 8000001}]
        [false-admission {|r| $r | update 0.lanes.0.0.at_ns 1}]
        [lost-hot {|r| $r | update 0.lanes.0.0.hot true}]
        [lost-fence {|r| $r | update 0.lanes.0.4.after_other 1}]
        [waive-price {|r| $r | update 0.lanes.0.0.serial_ns 0}]
        [waive-reserve {|r| $r | update 0.reserve_percent 0}]
        [wrong-identity {|r| $r | update 1.plan_sha256 "other"}]
        [promotion {|r| $r | update 1.qualification_evidence true}]
        [timer-skip {|r| $r | update 2.0 null}]
        [timer-clock {|r| $r | update 2.0.waves.0.end_ns 0}]
    ]
    let negative = ($trials | each {|t|
        let wrong = (do $t.change $parsed)
        assert ($wrong != $parsed)
        let raw = ($wrong | to json -r)
        $raw | save --raw -f $first
        $base | update rows.0.proof_sha256 ($raw | hash sha256) | to json -r | save --raw -f $file
        let run = (^timeout -k 5s 60s $auditor $file $proofs | complete)
        assert ($run.exit_code == 1 and ($run.stderr | str contains "trace 0:")) $"bad rejection ($t.name): ($run.stderr)"
        if $t.name in [optimistic suboptimal] {
            assert ($run.stderr | str contains "wrong step boundary")
        }
        {name:$t.name code:$run.exit_code}
    })
    $original | save --raw -f $first
    let restored = (^timeout -k 5s 420s $auditor $source $proofs | complete)
    assert ($restored.exit_code == 0 and $restored.stdout == (open --raw ($data | path join comparison.out)))

    let spec = (open --raw docs/research/mix-plan.json)
    let cpu = (open --raw ($data|path join cpu.out) | from json)
    let attacks = [
        [name change];
        [body {|r| $r | update mixes.0.samples.0.commitments $r.mixes.0.samples.1.commitments}]
        [single-owner {|r| $r | update mixes.0.samples.0.owners_ns [1]}]
        [free-owner {|r| $r | update mixes.0.samples.0.receipt_total_ns $r.mixes.0.samples.0.receipt_ns}]
        [aborts-as-growth {|r| $r | update mixes.0.useful $r.mixes.0.attempted}]
        [missing-failure {|r| $r | update mixes.0.rejections []}]
        [short-receipt {|r| $r | update mixes.0.receipt_bytes 1}]
        [warmup {|r| $r | update warmup 1}]
        [missing-repeat {|r| $r | update mixes.0.samples ($r.mixes.0.samples | drop 1)}]
        [reordered {|r| $r | update mixes.0.samples.1.content_first false}]
    ]
    for t in $attacks {
        let wrong = (do $t.change $cpu)
        assert ($wrong != $cpu)
        let ok = (try {check-gate $wrong ($spec|from json) ($spec|hash sha256); true} catch {false})
        assert (not $ok) $"accepted ($t.name)"
    }
    print ({trace:$negative cpu:($attacks|get name) restored:true}|to json -r)
}
