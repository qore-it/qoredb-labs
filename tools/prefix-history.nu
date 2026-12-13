use std assert

def seal [value] {$value | to json -r | hash sha256}

def frames [dir:path layout:string] {
    if $layout == Log {
        let f = $dir | path join chain.jsonl
        if not ($f | path exists) {return []}
        return (open --raw $f | lines | each {|l| $l | from json})
    }
    let sub = $dir | path join (if $layout == Solo {"decisions"} else {"images"})
    if not ($sub | path exists) {return []}
    ls $sub | sort-by name | each {|r|open $r.name}
}

def state [pos:int hot:int] {
    let inserted = if $pos >= 2 {["idx:a"]} else {[]}
    let withdrawn = if $pos == 8 {["idx:a"]} else {[]}
    let current = if $pos >= 5 {$hot} else {10}
    let values = if $pos >= 2 {{hot:$current "idx:a":1 "meta:count":1}} else {{hot:$current}}
    {values:$values inserted:$inserted withdrawn:$withdrawn through:$pos}
}

def state-hash [pos:int hot:int] {
    let v = state $pos $hot
    seal [$v.values $v.inserted $v.withdrawn]
}

def check-order [seq:list r:record start:string] {
    let grouped = $r.layout != Solo
    let external = $r.workload != Program
    let cuts = if not $grouped {[1 2 3 4 5 6 7 8]} else if $external {[4 6 8]} else {[6 8]}
    let hot = if $r.workload == Right {23} else {17}
    let snap = state-hash 4 $hot
    let details = [
        'add:hot=10' 'insert:idx:a=1;meta:count=1' 'abort:stale-empty-range' 'read:hot=10'
        $"add:hot=($hot)" $"read:hot=($hot)" $"fork:snapshot@4=($snap)" 'withdraw:idx:a'
    ]
    let status = [applied applied aborted observed applied observed forked withdrawn]
    let feed = (1..8 | each {|p|{position:$p id:(10 + $p) status:($status | get ($p - 1)) detail:($details | get ($p - 1))}})
    let members = $seq | each {|x|$x.frame.members} | flatten
    assert (($members | length) == 8 and ($seq | length) == ($cuts | length))
    assert (($members | get position) == [1 2 3 4 5 6 7 8])
    assert (($members | get id) == [11 12 13 14 15 16 17 18])
    assert ($members.0.op.delta == 10 and $members.4.op.delta + 10 == $hot)
    assert ($members.1.op.range == $members.2.op.range and $members.1.op.observed_empty_at == 0 and $members.2.op.observed_empty_at == 0)
    assert ($members.6.op.from == 4 and $members.7.op.key == "idx:a")
    for x in $members {
        let key = if $external and $x.position >= 5 {"client"} else {"server"}
        let body = [$x.position $x.id $x.op] | to json -r
        assert ($x.auth == ($"qoredb-prefix/auth/v1\nqoredb-prefix/($key)/020\n($body)" | hash sha256))
    }
    mut prev = $start
    mut from = 0
    for v in ($seq | enumerate) {
        let f = $v.item.frame
        let to = $cuts | get $v.index
        assert ($f.layout == $r.layout and $f.policy == 2 and $f.generation == $v.index + 1)
        assert ($f.prev == $prev and $f.digest == (seal ($f | reject digest)))
        assert ($f.positions == (($from + 1)..$to | each {|p|$p}) and $f.coverage == $to)
        assert ($f.entries == ($feed | slice ($from..<$to)))
        assert ($f.members == ($members | slice ($from..<$to)))
        assert ($f.feed == (seal ($feed | slice (0..<$to))) and $f.state == (state-hash $to $hot))
        if $r.layout == Image {
            let im = $v.item.image
            assert ($im.ops == ($members | slice (0..<$to)) and $im.feed == ($feed | slice (0..<$to)))
            assert (($im | select values inserted withdrawn through) == (state $to $hot))
        }
        $prev = $f.digest
        $from = $to
    }
    assert ($r.prefix.protected_sha256 == (seal ($feed | slice 0..3)) and $r.prefix.protected_state_sha256 == $snap)
    assert ($r.prefix.server_shared_wave == ($grouped and not $external))
    assert ($r.recovered.feed_sha256 == (seal $feed) and $r.recovered.state_sha256 == (state-hash 8 $hot))
    assert ($r.client.continuation_auth_sha256 == (seal ($members | slice 4..7)))
    assert ($r.positions.private_branch_sha256 == $snap and $r.positions.aborts == 1 and $r.positions.reads == 2)
    {cuts:$cuts hot:$hot feed:$feed members:$members head:$prev}
}

def cell [root:path r:record] {
    let dir = $root | path join $"($r.layout)-($r.workload)-($r.stop)"
    let claim = $dir | path join case.json
    let config = open $claim
    let external = $r.workload != Program
    assert ($config.external == $external and $config.stop == $r.stop and $config.layout == $r.layout)
    assert ($r.case_sha256 == (open --raw $claim | hash sha256))
    assert ($config.base_sha256 == (open --raw ($dir | path join base root.json) | hash sha256))
    let list = frames ($dir | path join voters v0) $r.layout
    for other in [voters/v1 voters/v2 detached/voter-0] {
        assert ((frames ($dir | path join $other) $r.layout) == $list)
    }
    let o = check-order $list $r $config.base_sha256
    let target = if $r.layout == Solo {4} else if $external {1} else {0}
    let width = if $r.layout == Solo {1} else if $external {2} else {6}
    let before = if $external or $r.layout == Solo {4} else {0}
    let added = match $r.stop {Prepared => 0, Minority => 1, _ => 2}
    let prior = frames ($dir | path join detached voter-1) $r.layout
    let hidden = $target + (if $added == 2 {1} else {0})
    assert ($prior == ($list | slice (0..<$hidden)))
    assert ($r.cut.votes == $target * 3 + $added and $r.cut.signal == 9 and $r.cut.event == $r.stop)
    assert ($r.cut.accepted_through == $before and not $r.cut.client_reply_at_cut)
    let installed = $dir | path join installed
    let data = match $r.layout {
        Log => {open --raw ($installed | path join log.jsonl) | lines | each {|s|$s | from json}}
        Solo => {frames $installed Solo}
        Image => {[(open ($installed | path join image.json))]}
    }
    if $r.layout == Image {assert ($data.0 == ($list | last))} else {assert ($data == $list)}
    assert ((open ($installed | path join head.json)).digest == $o.head)
    assert ((open ($installed | path join state.json)) == (state 8 $o.hot))
    let first = open ($dir | path join quarantine recovery-1.json)
    let second = open ($dir | path join recovery.json)
    let extra = if $added == 0 {0} else {$width}
    let votes = $list | each {|v|$v.frame.digest}
    let witness = [[0 ($votes | slice (0..<($target + (if $added == 0 {0} else {1}))))] [2 ($votes | slice (0..<$target))]]
    assert ($first.adoption.observation == (seal $witness))
    assert ($first.adoption.positions == $extra and $r.uncertain_positions.cut == $extra)
    if $added != 0 {
        assert ($first.adoption.vote == ($votes | get $target) and $first.adoption.reconfirmed_on == 2)
    }
    assert ($first.replay.positions == $before + $extra and $second.replay.positions == 8)
    assert ($first.missing_voter == 1 and $second.missing_voter == 0)
    assert (not $second.sources.client_input and not $second.sources.submission and $second.adoption.positions == 0)
    for v in [[$first $r.takeover.first] [$second $r.takeover.second]] {
        let a = $v.0
        let b = $v.1
        assert ($b.voter_detached and $a.adoption == $b.adoption and $a.replay == $b.replay)
        assert ($a.accepted_votes >= 2 and $a.policy_denied and $a.applications == 1 and $a.install.through == 8)
        assert ($a.replay.positions <= 8 and $a.replay.feed_sha256 == $r.recovered.feed_sha256)
        assert ($a.scan.state_view_match and $a.scan.positions == 8 and $a.scan.prefix_feed == $r.prefix.protected_sha256)
        assert ($a.sources.generator == 0 and $a.sources.expected_paths_read == 0 and $a.sources.detached_paths_read == 0)
    }
    let reply = open ($dir | path join coordinator reply.json)
    assert ($reply.position == 5 and $reply.intent == 15 and $reply.detail == $o.feed.4.detail)
    for actor in [client coordinator-2] {
        assert ($reply == (open ($dir | path join quarantine $actor reply.json)))
    }
    let escaped = $dir | path join quarantine coordinator-1 reply.json
    assert (($escaped | path exists) == ($r.stop == Reply))
    if $r.stop == Reply {assert ((open $escaped) == $reply)}
    if $external {
        assert ($r.client.staged_scan.clean and not $r.client.choice_staged_before_ack)
        assert ($r.client.release.observation.detail == $o.feed.3.detail and $r.client.release.through == 4)
        assert ($r.client.release.feed_sha256 == $r.prefix.protected_sha256)
    }
    if $r.stop == Prepared {
        assert ($r.speculative.prepared and not $r.speculative.candidate_reused)
        if $external {assert $r.speculative.premature_refused} else {
            assert ($r.speculative.candidate_matched and $r.speculative.successor.revalidated)
        }
    }
    let w = $r.work
    assert ($w.publication_bytes == $w.frame_bytes + $w.install_bytes and $w.replay_total == $before + $extra + 8)
    assert ($w.candidate_bytes == $w.discarded_private_bytes)
    assert ($w.journal_bytes == (ls ($dir | path join quarantine coordinator-1 journal.jsonl) | get 0.size | into int))
    let planned = if not $external and $added == 0 {if $r.layout == Solo {2} else {8}} else {0}
    assert ($w.discarded_private_positions == $planned)
    $r | select layout workload stop | merge $w
}

export def verify-history [dir:path h:record] {
    let root = $dir | path join cases
    assert ($h.schema == 'qoredb-prefix/history/v1' and not $h.qualification_evidence and $h.cells == 45)
    assert ($h.controls_summary.all_refusals_held and ($h.rows | length) == 45)
    assert (($h.rows | group-by layout workload stop --to-table | length) == 45)
    for group in ($h.rows | group-by layout stop --to-table) {
        let c = $group.items | where workload != Program
        assert (($c | length) == 2 and $c.0.case_sha256 == $c.1.case_sha256)
        assert ($c.0.client.staged_scan == $c.1.client.staged_scan and $c.0.client.release == $c.1.client.release)
        assert ($c.0.recovered.feed_sha256 != $c.1.recovered.feed_sha256)
    }
    for group in ($h.rows | group-by layout workload --to-table) {
        let c = $group.items | where stop in [Minority Chosen]
        assert ($c.0.takeover.first.adoption == $c.1.takeover.first.adoption)
    }
    let costs = $h.rows | each {|r|cell $root $r}
    for key in [publication_bytes frame_bytes install_bytes manifest_bytes repair_bytes syncs writes journal_bytes discarded_private_positions] {
        assert (($costs | get $key | math sum) == ($h.counts | get $key))
    }
    assert (($costs | get replay_total | math sum) == $h.counts.replay_positions)
    assert ($h == (open ($root | path join report.json)))
    $costs
}
