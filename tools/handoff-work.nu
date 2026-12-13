# Cross-check the application encoding against the three stores' durable counters.
use std assert

# Digests have fixed-width printable encodings. Only their lengths matter here.
const HASH = "0000000000000000000000000000000000000000000000000000000000000000"

def mutation [key:string, at:any, payload:string] {
    {entity:$key, event_time:$at, operation:{kind:put, payload:$payload}}
}

def catalog [config:record, pin:record, tail:int, phase:any, entries:list] {
    let root = {arm:$config.design, pin:$pin, last_left:$tail, phase:$phase}
    let fields = ($entries | append (mutation publication null ($root | to json -r)))
    let request = {request_id:$"publish/($pin.checkpoint)", mutations:$fields}
    {
        encoded:($request | to json -r | str length -b)
        logical:($fields | each {|m| $m.operation.payload | str length -b} | math sum)
        events:($fields | length)
    }
}

def owner-block [design:string, lane:int, items:list, tickets:list] {
    let keys = ($items | get changes | flatten | where {|c| ($c.key // 128) == $lane})
    if ($keys | is-empty) { return 0 }
    let local = if $design == "Frontier" {
        $tickets | where {|t| $t.keys | any {|k| ($k // 128) == $lane}}
    }
    {commitment:$HASH, lane:$lane, values:$keys, tickets:$local} | to json -r | str length -b
}

def batch [config:record, pin:record, previous:int, phase:any, g:record] {
    let tickets = ($g.items | enumerate | each {|e|
        {slot:$e.index, id:$e.item.id, guard:$e.item.guard, keys:($e.item.changes | get key)}
    })
    let a = (owner-block $config.design 0 $g.items $tickets)
    let b = (owner-block $config.design 1 $g.items $tickets)
    let seal = {
        domain:$pin.domain, arm:$config.design, epoch:$pin.epoch
        group:$g.number, first:$g.first, count:($g.items | length)
        previous:$HASH, previous_left:$previous, commitment:$HASH
        objects:[(if $a > 0 {$HASH}) (if $b > 0 {$HASH})]
        ordered:(if $config.design == "Batch" {$tickets})
    }
    mut entries = [(mutation $"seal/($g.number)" null ($seal | to json -r))]
    for item in $g.items {
        $entries = ($entries | append (mutation $"id/($item.id)" null ($g.number | into string)))
        for v in $item.changes {
            $entries = ($entries | append (mutation $"key/($v.key)" $v.time ($g.number | into string)))
        }
    }
    let tail = if $a > 0 { $g.number } else { $previous }
    let size = (catalog $config $pin $tail $phase $entries)
    $size | merge {a:$a, b:$b, tail:$tail}
}

def check-store [a:record, b:record, heads:int, events:int, logical:int] {
    assert ($a.store_id == $b.store_id and $a.recovery_mode == 'allocator_snapshot' and $b.recovery_mode == $a.recovery_mode)
    assert ($b.head - $a.head == $heads and $b.events - $a.events == $events)
    assert ($b.logical_payload_bytes - $a.logical_payload_bytes == $logical)
    assert ($b.stored_frame_bytes > $a.stored_frame_bytes)
    $b.stored_frame_bytes - $a.stored_frame_bytes
}

def analyze [row:record] {
    let t = $row.trace
    let config = $row.config
    let before = $t.footprint.0
    let after = $t.footprint.1
    let log = $row.timeline
    let n = $config.cold
    assert ($before.0.store_id == $row.pin.domain)
    assert (($before | get store_id | uniq | length) == 3)
    assert (($before | get head) == [($n + 5) 5 ($n + 4)])
    assert (($before | get events) == [(22 + 4 * $n + $config.idle) 5 ($n + 4)])
    assert (($t.offered_us | length) == 16)
    let times = ($log | where tag == timed)
    let jitter = ($t.offered_us | enumerate | each {|a|
        let expected = $t.start_us + 30000 * $a.index
        assert ($expected <= $a.item and $a.item <= ($times | get $a.index | get start_us))
        $a.item - $expected
    })
    let origin = {domain:$row.pin.domain, epoch:1, group:0, through:0, checkpoint:1, commitment:$HASH}
    let idle = (0..<$config.idle | each {|i| mutation $"idle/($i)" null "inactive"})
    let setup = (catalog $config $origin 0 Active $idle)
    assert ($setup.encoded == $log.0.work.catalog_bytes)
    mut p = $origin
    mut previous = 0
    mut initial = [$setup.logical 1 1]
    let earlier = (1..<$row.pin.group | each {|i|
        {number:$i, first:$i, items:[{id:$i, guard:null, changes:[{key:190,time:$i,value:$"cold-($i)"}]}]}
    })
    let groups = ($earlier | append $t.delivered)
    let commits = ($log | where {|e| $e.tag in [cold seed kill_Closed delete independent timed]})
    assert (($commits | length) == ($groups | length))
    mut migration = 0
    mut moved = 0
    mut logical = 0
    mut wrapped = 0
    mut a = 1
    mut b = 1
    for e in ($groups | enumerate) {
        let g = $e.item
        let i = $e.index - $n - 4
        if $i == 0 {
            assert ($initial == ($before | get logical_payload_bytes))
            $p.checkpoint += 1
            let copy = (catalog $config $p $previous {Copying:$previous} [])
            let w = ($log | where tag == copy | get 0.work)
            assert ($copy.encoded == $w.catalog_bytes and $w.copied_bytes == $migration)
            $logical += $copy.logical
            $wrapped += $copy.encoded
            $b += $migration
        }
        if $i == 1 {
            let w = ($log | where tag == kill_Fenced | get 0.work)
            assert ($moved == $w.copied_bytes)
            $b += $moved
            mut closing = 0
            for phase in [Ready Fenced Active] {
                $p.checkpoint += 1
                if $phase == Active { $p.epoch = 2 }
                let step = (catalog $config $p $previous $phase [])
                $logical += $step.logical
                $wrapped += $step.encoded
                if $phase == Active {
                    assert ($step.encoded == ($log | where tag == recover | get 2.work.catalog_bytes))
                } else { $closing += $step.encoded }
            }
            assert ($closing == $w.catalog_bytes)
        }
        $p.checkpoint += 1
        $p.group += 1
        $p.through += ($g.items | length)
        let phase = if $i == 0 {{Copying:$previous}} else { "Active" }
        let sizes = (batch $config $p $previous $phase $g)
        let w = ($commits | get $e.index | get work)
        assert ($sizes.encoded == $w.catalog_bytes) $"catalog bytes at ($g.number): ($sizes.encoded) vs ($w.catalog_bytes)"
        assert ($sizes.a + $sizes.b == $w.object_bytes)
        $previous = $sizes.tail
        if $i < 0 {
            $initial.0 += $sizes.logical
            $initial.1 += $sizes.a
            $initial.2 += $sizes.b
            $migration += $sizes.a
        } else {
            $logical += $sizes.logical
            $wrapped += $sizes.encoded
            $a += $sizes.a
            $b += $sizes.b
            $moved += $sizes.a
        }
    }
    let p_frames = (check-store $before.0 $after.0 20 100 $logical)
    let a_frames = (check-store $before.1 $after.1 2 2 $a)
    let b_frames = (check-store $before.2 $after.2 22 22 $b)
    let window = ($log | where {|e| $e.start_us >= $t.start_us and $e.end_us <= $t.end_us})
    assert (($window | get work.catalog_bytes | math sum) == $wrapped)
    let lag = $t.end_us - $t.start_us
    $config | merge {
        p_payload:$logical, p_encoded:$wrapped, owner_payload:($a + $b), all_payload:($logical + $a + $b)
        copy:($migration + $moved), read_objects:($window | get work.fetched_bytes | math sum)
        p_frames:$p_frames, owner_frames:($a_frames + $b_frames), frames:($p_frames + $a_frames + $b_frames)
        max_dispatch_lag_us:($jitter | math max), useful_per_s:(32000000 / ([$lag 480000] | math max))
        max_ack_us:$t.p99_us, service_us:$t.service_us, restart_us:$t.restart_us
        oldest_us:$t.oldest_us, peak_queue:$t.peak_queue, peak_lag:$t.peak_lag, drain_us:$t.drain_us, pass:$t.pass
    }
}

def main [evidence:path, output:path] {
    assert (not ($output | path exists)) "use a fresh output path"
    let rows = (open --raw $evidence | lines | each { from json })
    assert (($rows | length) == 8 and ($rows | get config | uniq | length) == 8)
    let checked = ($rows | each {|row| analyze $row} | sort-by cold idle design)
    $checked | to tsv | save $output
    $checked | select design cold idle p_payload owner_payload copy frames useful_per_s pass
}
