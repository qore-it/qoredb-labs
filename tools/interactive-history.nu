# Reconstruct the serial history from the original command preimages.

use ./interactive-history/model.nu *
use ./interactive-history/chain.nu *
use ./interactive-history/verify.nu *

export def check-history [c: record] {
    let cfg = $c.config
    expect ($cfg.design == "Complete") "design is not Complete"
    expect ($cfg.generation == 1) "generation is not one"
    expect (($cfg.domain | length) == 16) "domain is not sixteen bytes"
    expect ($cfg.domain | all {|v| ($v | describe) == "int" and $v >= 0 and $v < 256}) "invalid domain bytes"
    expect ($c.mode in ["Serial" "Ordered" "Parallel"]) "mode is unknown"
    expect ($c.boundary in ["Accepted" "Applied"]) "boundary label is unknown"
    let cold = ($c.cold | into int)
    expect ($cold in [0 8]) "cold profile is unknown"
    let genesis = (sha (hex $cfg.domain))
    let built = (build $c $cold $genesis)
    let seed = (seed-slots $cold)

    # Genesis head and initial majority snapshot.
    expect (($built.heads | first) == {slot: 0, digest: $genesis, policy: 0}) "genesis head is not the domain digest"
    expect (($c.initial | length) == 3) "initial snapshot count changed"
    for s in ($c.initial | enumerate) {
        expect ($s.item.member == $s.index) "initial snapshot member changed"
        expect ($s.item.term == 1) "initial term is not one"
        expect ($s.item.head == ($built.heads | get $seed)) "initial snapshot is not the seeded head"
        expect ($s.item.pending == null) "initial snapshot has a pending group"
        expect ($s.item.bodies == 0) "initial snapshot retains bodies"
    }

    expect ($c.refusals == [{Rejected: "Conflict"} {Rejected: "Stale"} {Rejected: "Mismatch"}]) "refusal verdicts changed"

    check-cohorts $c $built $cold
    check-audits $c $built $cold
    check-retries $c
    check-recovery $c $built $cold
    check-switch $c $built

    # An aborted or read-only attempt never creates a domain version or delivery.
    let committed = if $cold > 0 { (1..$cold | each {|i| $i}) } else { [] }
    let expected_records = ($committed | append [51 101 102 103 105 108 109 111 113 114 118 121 125 126])
    expect (($built.records | get request) == $expected_records) "an aborted attempt had an effect or a commit is missing"
    expect (($built.records | all {|r| ($r.docs | length) > 0})) "a committed record has no version"

    # Close budget, excluding the interrupted cohort.
    let closes = ($c.cohorts | enumerate | where {|g| $g.index != 5} | each {|g| (($g.item.finished | into int) - ($g.item.submitted | into int))})
    let max_close = ($closes | math max)
    expect (($c.max_close | into int) == $max_close) "reported close maximum disagrees"
    let pass = (($max_close <= 250000) and (($c.recovery.elapsed_us | into int) <= 2000000) and (($c.switch.elapsed_us | into int) <= 2000000))
    expect ($c.pass == $pass) "reported pass disagrees"
    $built.heads
}

