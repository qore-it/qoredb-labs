#!/usr/bin/env nu
use std assert

def span [r field] {
    let xs = ($r | get $field)
    [($xs | math min) ($xs | math max)]
}

def price [group] {
    let r = ($group | each {|c|
        $c | merge {
            floor_us:($c.floor_ns / 1000)
            budget_multiple:($c.floor_ns / (1000 * $c.budget_us))
            stage_total:($c.build_us + $c.stage_us + $c.verify_us)
            useful_bps:(1e9 * $c.width * $c.useful / $c.floor_ns)
        }
    })
    {
        mode:$r.0.mode n:($r | length)
        close:($r | where close == 'true' | length) ready:($r | where ready == 'true' | length)
        capacity:($r | where capacity == 'true' | length) optimistic:($r | where optimistic == 'true' | length)
        median_ack_us:($r | get ack_us | math median) ack_us:(span $r ack_us)
        ready_us:(span $r ready_us) open_us:(span $r open_us) seal_us:(span $r seal_us)
        stage_us:(span $r stage_total) first_us:(span $r first_us)
        actual_us:(span $r dependencies_us) kth_us:(span $r required_us)
        floor_us:(span $r floor_us) smallest_multiple:($r | get budget_multiple | math min)
        best_useful_bps:($r | get useful_bps | math max) witness_frames:(span $r witness_frames)
    }
}

def pair [r] {
    let f = ($r | where layout == Full | first)
    let t = ($r | where layout == Tail | first)
    assert (($r | length) == 2 and $f.body_bytes == $t.body_bytes and $f.index_bytes > $t.index_bytes)
    let saved = $f.pack_bytes - $t.pack_bytes
    assert ($t.last_data_bytes == $f.last_data_bytes)
    assert ($t.inspected - $f.inspected == 2 * ($t.last_data_bytes - $saved))
    {
        width:$f.width useful:$f.useful mode:$f.mode saved:$saved saved_fraction:($saved / $f.pack_bytes)
        ack_saved:($f.ack_us - $t.ack_us) ready_saved:($f.ready_us - $t.ready_us)
        full_apply:$f.restore_us tail_apply:$t.restore_us extra_read:($t.inspected - $f.inspected)
    }
}

def main [verified:path] {
    let data = (open ($verified | path join costs.tsv))
    assert (($data | length) == 32)
    let all = ($data | group-by mode | values | each {|r| price $r})
    let wide = ($data | where width == 32 | group-by mode | values | each {|r| price $r})
    let compared = ($data | group-by {|r| $"($r.mode)-($r.width)-($r.useful)"} | values | each {|r| pair $r})
    let shared = ($data | group-by {|r| $"($r.layout)-($r.width)-($r.useful)"} | values | each {|r|
        assert (($r | select index_bytes body_bytes inspected replayed | uniq | length) == 1)
        $r | first | select layout width useful body_bytes index_bytes inspected replayed
    })
    let totals = ([points ranges ranks feeds retries commands] | each {|name|
        {key:$name count:($data | get $name | math sum)}
    } | transpose -r -d)
    print ({all:$all wide:$wide layouts:$shared compared:$compared totals:$totals} | to nuon)
}
