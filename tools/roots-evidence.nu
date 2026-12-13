#!/usr/bin/env nu
use std assert
use roots-pack.nu [assemble applied write-size]
use roots-answers.nu answers

const modes = [Ordered Grants Zones Selector]

def natural [x] {
    assert (($x | describe) == 'int' and $x >= 0) "invalid counter"
}

def evidence [m] {
    match $m {
        "Grants" => {all:511 missing:256 quorum:8}
        "Ordered" | "Zones" => {all:511 missing:448 quorum:5}
        "Selector" => {all:1 missing:0 quorum:1}
    }
}

def round [r mask domain manifest wave seal] {
    let ids = (0..8 | where {|i| ($mask bit-and (1 bit-shl $i)) != 0})
    assert ($r.mask == $mask and ($r.work | get member) == $ids) "wrong voters"
    natural $r.elapsed_us
    for vote in $r.work {
        for x in ($vote | values) {natural $x}
        assert ($vote.finish_us <= $r.elapsed_us and $vote.durable_ns > 0)
        assert ($vote.durable_ns < 1000 * ($vote.finish_us + 1))
        assert ($vote.sequence == $wave + (if $seal == null {0} else {1}))
        let bytes = (write-size $domain $vote.member $manifest $wave $seal)
        assert ($vote.bytes == $bytes) "changed witness request"
    }
}

def empty [result] {
    let window = {wave:0 positive:0 missing:256 lower:0 upper:0 charge:0}
    assert ($result.pack == null and $result.interval == $window and $result.head == null)
    assert ($result.before_frames == 0 and $result.after_frames > 0)
    assert ($result.applied == {indexes:0 index_bytes:0 replayed:0 replay_bytes:0 bodies:0 body_bytes:0})
    round $result.seals 255 ('a' | fill -w 64 -c 'a') null 0 $window
}

export def interrupted [i x] {
    let mode = ($modes | get ($i // 2))
    let layout = ([Full Tail] | get ($i mod 2))
    let c = $x.cell
    assert ($c == {mode:$mode layout:$layout width:32 useful:500})
    let profile = (evidence $mode)
    let wave = if $mode == Grants {1} else {3}
    let visible = if $mode == Grants {63} else {15}
    assert ($x.delivered == [$visible ($visible + 256)])
    assert (($x.results | length) == 2 and $x.results.0 == $x.results.1) "different recovered outcomes"
    let r = $x.results.0
    let pack = (assemble $c $r.head.domain 24)
    assert ($r.manifest == $pack.description and $r.head == $pack.pins.24)
    assert ($r.retained_bytes == $pack.manifest.segments.3.data.offset)
    assert ($r.interval == {wave:$wave positive:$visible missing:$profile.missing lower:16 upper:24 charge:8})
    assert ($r.resumed == 511 - $profile.missing - 1)
    assert ($r.read == (applied $pack.manifest 24 2)) "replayed an already installed cut"
    answers 24 $pack.domain $pack.requests $pack.receipts $pack.pins $r.audit
}

def io [x] {
    for n in ($x | values) {natural $n}
    assert ($x.reads > 0 and $x.writes > 0 and $x.rchar > 0 and $x.wchar > 0)
}

def publication [c data e pack] {
    let p = $data.publication
    let w = $c.width
    let cost = $p.cost
    let threshold = if $c.mode == Grants and $w == 8 {5} else {$e.quorum}
    let n = if $c.mode in [Grants Selector] {1} else {$w // 8}
    let len = $pack.body_bytes + $pack.index_bytes
    assert ($data.manifest == $pack.description and $p.pack == $pack.pack)
    assert ($p.head == ($pack.pins | last) and $p.applied == (applied $pack.manifest $w 3))
    assert ($cost.body_bytes == $pack.body_bytes and $cost.index_bytes == $pack.index_bytes)
    assert ($cost.useful_bytes == $w * $c.useful and $p.verified == [$len $len $len])
    assert (($cost.owner_us | length) == 3 and ($cost.owner_us | math max) <= $cost.stage_us)
    for t in [$data.setup_us $data.ack_us $p.verify_us $p.apply_us $cost.stage_us $cost.build_us ...$cost.owner_us] {natural $t}
    assert ($p.threshold == $threshold and ($p.waves | length) == $n)
    assert ($p.witness_frames > 0 and $data.io.rchar >= 3 * $len)
    io $data.io
    let stock = ($p.waves | enumerate | each {|item|
        let wave = $item.item
        round $wave $e.all $pack.domain $pack.manifest ($item.index + 1) null
        let k = $threshold - 1
        {required:($wave.work | get finish_us | sort | get $k)
         floor:($wave.work | get durable_ns | sort | get $k)
         bytes:($wave.work | get bytes | math sum)
         writes:($wave.work | length)}
    })
    let span = ($p.waves | get elapsed_us | math sum)
    assert ($data.ack_us >= $cost.build_us + $cost.stage_us + $p.verify_us + $span + $p.apply_us)
    assert ($data.reply == (if $c.useful == 1000 {$pack.receipts} else {null})) "reply schedule or outcomes"
    {
        waves:$n dependencies_us:$span required_us:($stock | get required | math sum)
        floor_ns:($stock | get floor | math sum) commands:($stock | get writes | math sum)
        witness_bytes:($stock | get bytes | math sum)
    }
}

def recovery [x e pack n] {
    let r = $x.takeover
    let mask = $e.all - $e.missing
    let w = $x.cell.width
    let charge = if $x.cell.layout == Tail {8} else {0}
    let proof = {wave:$n positive:$mask missing:$e.missing lower:$w upper:$w charge:$charge}
    assert ($r.pack == $pack.pack and $r.interval == $proof and $r.head == ($pack.pins | last))
    assert ($r.applied == (applied $pack.manifest $w 2)) "activation bytes or replay"
    assert ($r.before_frames > 0 and $r.after_frames > $r.before_frames)
    let live = $x.worker.publication.witness_frames
    if $e.missing == 0 {assert ($live == $r.before_frames)} else {assert ($live > $r.before_frames)}
    round $r.seals $mask $pack.domain $pack.manifest $n $proof
    for t in [$x.open_us $r.apply_us $x.ready_us $x.first_us $x.check_us] {natural $t}
    assert ($x.ready_us >= $x.open_us + $r.apply_us + $r.seals.elapsed_us)
    assert ($x.first == $pack.pins.1)
    assert (($x.reads | reject bodies body_bytes) == ($r.applied | reject bodies body_bytes))
    assert ($x.reads.bodies > 0 and $x.reads.body_bytes >= $x.reads.bodies * $x.cell.useful)
    io $x.recovery_io
    assert ($x.recovery_io.rchar >= $r.applied.replay_bytes + $r.applied.index_bytes)
    for pair in [$x.worker.initial $x.sealed $x.depleted $x.post] {
        assert (($pair | length) == 2)
        for v in $pair {natural $v;assert ($v > 0)}
        assert ($pair.1 mod 512 == 0)
    }
    let len = ($pack.body | str length)
    # A commit can truncate free witness pages. Only deletion leaves other files unchanged.
    let roster = ($x.spec | str length)
    assert ($x.worker.initial.0 > $roster)
    assert ($x.sealed.0 >= $roster + 3 * $len + $live)
    assert ($x.depleted.0 >= $roster + 2 * $len + $r.before_frames)
    assert ($x.post.0 >= $roster + 2 * $len + $r.after_frames)
    assert ($x.sealed.0 - $x.depleted.0 >= $len + $live - $r.before_frames)
}

export def verify [x] {
    let c = $x.cell
    let e = (evidence $c.mode)
    let domain = ($x.spec | hash sha256)
    let spec = ($x.spec | from json)
    let ids = $spec.stores
    assert ($spec == {format:1 authority:$c.mode stores:$ids})
    assert (($ids | length) == (if $c.mode == Selector {1} else {9}))
    assert (($ids | uniq | length) == ($ids | length))
    for id in $ids {assert (($id | length) == 16 and ($id | all {|b| ($b | describe) == int and $b in 0..255}))}
    let pack = (assemble $c $domain $c.width)
    assert ($x.body == $pack.body) "command, index, posting or offset changed"
    let p = $x.worker
    let costs = (publication $c $p $e $pack)
    recovery $x $e $pack $costs.waves
    let budget = $c.useful * $c.width // 125
    let screen = {
        dependencies_us:$costs.dependencies_us required_us:$costs.required_us budget_us:$budget
        close:($p.ack_us <= 40000) ready:($x.ready_us <= 2000000)
        capacity:($costs.dependencies_us <= $budget) optimistic:($costs.required_us <= $budget)
    }
    assert ($x.screen == $screen) "changed timing verdict"
    let a = $x.audit
    answers $c.width $domain $pack.requests $pack.receipts $pack.pins $a --reads $x.reads
    let prep = $p.publication
    let r = $x.takeover
    let load = $r.applied
    $c | merge $costs | merge $screen | merge {
        domain:$domain setup_us:$p.setup_us ack_us:$p.ack_us
        build_us:$prep.cost.build_us stage_us:$prep.cost.stage_us verify_us:$prep.verify_us apply_us:$prep.apply_us
        pack_bytes:($x.body | str length) body_bytes:$pack.body_bytes index_bytes:$pack.index_bytes
        last_data_bytes:($pack.manifest.segments | last | get data.len)
        witness_frames:$prep.witness_frames initial_bytes:$p.initial.1 sealed_bytes:$x.sealed.1
        ingest_read:$p.io.rchar ingest_write:$p.io.wchar ingest_device:$p.io.write_bytes
        open_us:$x.open_us ready_us:$x.ready_us restore_us:$r.apply_us seal_us:$r.seals.elapsed_us
        seal_frames:($r.after_frames - $r.before_frames) seal_bytes:($r.seals.work | get bytes | math sum)
        recovery_read:$x.recovery_io.rchar recovery_write:$x.recovery_io.wchar
        read_bytes:$x.recovery_io.read_bytes write_bytes:$x.recovery_io.write_bytes
        inspected:($load.index_bytes + $load.replay_bytes) replayed:$load.replayed
        first_us:$x.first_us checks_us:$x.check_us lookup_bytes:$x.reads.body_bytes
        points:$a.points ranges:$a.ranges ranks:$a.ranks feeds:$a.feeds retries:$a.retries
    }
}

export def schedule [lines] {
    assert ($lines | all {|s| $s !~ '^error: test failed' and ($s !~ '^test result:' or $s =~ '^test result: ok\.')})
    let evidence = ($lines | where {|s| $s =~ '^roots-(empty|pair|case|complete)'})
    assert (($evidence | length) == 40 and $evidence.39 == "roots-complete: 32 cases")
    $evidence | drop 1 | enumerate | each {|row|
        let i = $row.index - 7
        let tag = if $i == -7 {"roots-empty "} else if $i < 0 {"roots-pair "} else {"roots-case "}
        assert ($row.item | str starts-with $tag)
        let raw = ($row.item | str replace $tag '')
        if $i >= 0 {
            let block = $i // 4
            let expected = {
                mode:($modes | get (($i + $block) mod 4))
                width:(if $block < 4 {8} else {32})
                useful:(if ($block mod 4) < 2 {1000} else {500})
                layout:(if ($block mod 2) == 0 {"Full"} else {"Tail"})
            }
            assert (($raw | from json | get cell) == $expected) "cell schedule"
        }
        $raw
    }
}

def main [log:path out:path --recorded] {
    assert (not ($out | path exists)) "use a fresh output directory"
    let raw = (schedule (open --raw $log | ansi strip | lines))
    empty ($raw.0 | from json)
    for i in 0..5 {interrupted $i ($raw | get ($i + 1) | from json)}
    let costs = ($raw | skip 7 | each {|line| verify ($line | from json)})
    assert (($costs | get domain | uniq | length) == 32)
    let data = (($raw | str join (char newline)) + (char newline))
    let sha = ($data | hash sha256)
    if $recorded {
        let decision = (open docs/research/roots-016.json)
        assert ($decision.change.plan_sha256 == (open --raw docs/research/roots-protocol.md | hash sha256))
        assert ($decision.evidence_sha256 == $sha) "changed recorded evidence"
    }
    mkdir $out
    $data | save --raw ($out|path join cases.ndjson)
    $costs | to tsv | save --raw ($out|path join costs.tsv)
    print $"verified=32 pairs=6 abandoned=1 close=($costs|where close|length) ready=($costs|where ready|length) capacity=($costs|where capacity|length) optimistic=($costs|where optimistic|length) cases_sha256=($sha)"
}
