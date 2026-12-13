#!/usr/bin/env nu
use std assert
use closure-evidence.nu [schedule verify]

def rejection [name:string outcome:closure] {
    let issue = (try {do $outcome | ignore; null} catch {|e| $e.msg})
    assert ($issue != null) $"accepted altered evidence: ($name)"
    {name:$name error:$issue}
}

def main [log:path] {
    let lines = (open --raw $log | lines | where {|s| $s =~ '^closure-(case|complete)'})
    let raw = (schedule $lines)
    let records = ($raw | each {|s| $s | from json})
    let variants = [
        [name index change];
        [missed-vote 3 {|c| $c | update crash.reopened.0.snap.pending null}]
        [unproved 3 {|c| $c | update crash.stopped.0.closure.durable $c.crash.stopped.0.snap.head}]
        [wrong-value 3 {|c| $c | update crash.reopened.0.snap.pending.digest $c.crash.observed.0.snap.head.digest}]
        [early-learn 3 {|c| $c | update crash.reopened.0.snap.head $c.crash.stopped.0.snap.head}]
        [forgot-replay 0 {|c| $c | update crash.reopened.1.snap.work.replayed 4}]
        [adopted 2 {|c| $c | update crash.elected.1.snap.work.votes 0}]
        [rebatch 2 {|c| $c | update crash.elected.0.closure.work.body_writes 1}]
        [different-term 1 {|c| $c | update crash.elected.0.snap.term 1}]
        [minority 3 {|c| $c | update crash.isolated Unknown}]
        [ninth 2 {|c| $c | update crash.pressure Unknown}]
        [old-leader 3 {|c| $c | update crash.fenced false}]
        [aborted 3 {|c| $c | update crash.first.outcomes.1.verdict Committed}]
        [missing-ack 0 {|c| $c | update crash.second null}]
        [uncertain 8 {|c| $c | update crash.second $c.crash.first}]
        [dropped 9 {|c| $c | update crash.lost 0}]
        [retry-abort 9 {|c| $c | update crash.retried.1.outcomes.1.receipt.sequence 9}]
        [wrong-fork 9 {|c| $c | update crash.fork.cut.commitment $c.current.first.cut.commitment}]
        [duplicate 3 {|c| $c | update calls.0.step.ids.2 1000}]
        [example 1 {|c| $c | update example.outcomes.1.receipt.events 1}]
        [read-only 0 {|c| $c | update calls.1.step.batch.outcomes.3.receipt.events 1}]
        [witness 3 {|c| $c | update calls.1.step.batch.work.probes 0}]
        [reused 3 {|c| $c | update calls.0.step.batch.reused.2 true}]
        [mislabel 1 {|c| $c | update calls.0.step.hot false}]
        [frame 0 {|c| $c | update preimages ($c.preimages | drop 1)}]
        [chain 0 {|c| $c | update preimages.2 $c.preimages.1}]
        [history 2 {|c| $c | update post.pages 7}]
        [range 3 {|c| $c | update before.points 1}]
        [redaction 0 {|c| $c | update post.first.policy 0}]
        [fork 0 {|c| $c | update current.first.cut.through 5}]
        [lost-cut 1 {|c| $c | update post.through.1 4}]
        [feed 1 {|c| $c | update post.deliveries 0}]
        [gap 2 {|c| $c | update post.feeds 0}]
        [retry 1 {|c| $c | update retried 16}]
        [mismatch 1 {|c| $c | update refusals.0.Rejected Conflict}]
        [stale 0 {|c| $c | update stale.Rejected Invalid}]
        [unsealed 3 {|c| $c | update settled.0.debt 4}]
        [live-proof 3 {|c| $c | update calls.0.proofs.0.debt 0}]
        [false-seal 0 {|c| $c | update calls.1.proofs.1.work.seals 1}]
        [frontier 2 {|c| $c | update calls.7.proofs.1.work.body_writes 0}]
        [early-fold 3 {|c| $c | update calls.0.proofs.0.work.folds 1}]
        [proof-size 3 {|c| $c | update calls.1.proofs.1.bytes 1}]
        [free-ledger 3 {|c| $c | update settled.1.work.ledger_writes 16}]
        [free-overlap 1 {|c| $c | update settled.1.work.overlap_us 999999999}]
        [retention 2 {|c| $c | update closed.0.snap.bodies 0}]
        [reopen 1 {|c| $c | update opened.1.snap.work.replayed 0}]
        [clear 2 {|c| $c | update closed.2.projection.debt 4}]
        [catalog 0 {|c| $c | update closed.0.projection.work.catalog_commits 64}]
        [owner 3 {|c| $c | update closed.0.projection.work.owner_commits 0}]
        [quorum 3 {|c| $c | update switch.pair.1.member 0}]
        [voting 0 {|c| $c | update switch.learner.work.votes 1}]
        [generation 0 {|c| $c | update switch.config.generation 1}]
        [placement 2 {|c| $c | update switch.config.placement.0 20}]
        [learner 2 {|c| $c | update copied.body_writes 0}]
        [window 3 {|c| $c | update jobs.3.copy.window.base.id $c.config.domain}]
        [bytes 2 {|c| $c | update jobs.0.copy.sizes.0 1}]
        [request 1 {|c| $c | update jobs.1.copy.bytes 0}]
        [wrong-source 3 {|c| $c | update jobs.0.copy.window.lost 1}]
        [future 3 {|c| $c | update jobs.1.start 0}]
        [partial 0 {|c| $c | update jobs.1.copy.through $c.jobs.2.copy.through}]
        [offer 0 {|c| $c | update calls.5.offer.due 0}]
        [paired 9 {|c| $c | update calls.1.offer.due 125000}]
        [emission 0 {|c| $c | update calls.5.offer.sent 0}]
        [clock 0 {|c| $c | update calls.1.ack 0}]
        [grant 3 {|c| $c | update grants.0.start 0}]
        [peer 3 {|c| $c | update traffic.learning.1 0}]
        [drain 1 {|c| $c | update screen.installed 10}]
        [service 0 {|c| $c | update screen.foreground_us 0}]
        [maintenance 1 {|c| $c | update screen.maintenance_us 0}]
        [peak 2 {|c| $c | update screen.close_us 0}]
        [verdict 3 {|c| $c | update screen.pass (not $c.screen.pass)}]
    ]
    for i in ($variants | get index | uniq) {verify ($records | get $i) | ignore}
    let cases = ($variants | each {|v|
        let c = ($records | get $v.index)
        let bad = (do $v.change $c)
        assert ($bad != $c) $"unchanged control ($v.name)"
        rejection $v.name {|| verify $bad}
    })
    let logs = [
        (rejection footer {|| schedule ($lines | drop 1)})
        (rejection missing {|| schedule ($lines | skip 1)})
        (rejection reorder {|| schedule ($lines | update 0 $lines.1 | update 1 $lines.0)})
        (rejection failed {|| schedule ($lines | append "test result: FAILED. 1 failed")})
    ]
    let miss = ($records.0 | update crash.elapsed_us 3000000 | update screen.pass false)
    let result = (verify $miss)
    assert (not $result.pass and $result.takeover_us == 3000000)
    print ($cases | append $logs | to nuon)
    print $"rejected=(($cases | length) + ($logs | length)) genuine_miss=1"
}
