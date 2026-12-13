# Recreate the immutable bytes and every prefix commitment from the workload.
use std assert

def three [i] {$i | into string | fill -w 3 -a r -c '0'}

def text [key slot n] {
    let terms = if $key == 1 {
        match $slot {
            1 => 'red red red'
            5 => 'blue blue'
            6 => 'red'
            10 => 'red red'
        }
    } else if $key == 5 {'blue blue'} else if $key == 6 {'red'} else {''}
    let begin = ($"k(three $key) p(three $slot) ($terms)" | str trim)
    let pad = ('x' | fill -w ($n - ($begin | str length) - 1) -c 'x')
    $"($begin) ($pad)"
}

def request [cell domain s] {
    let keys = if $s == $cell.width {[]} else {
        match $s {
            1 => [1 129]
            2 => [10]
            3 => [11]
            4 => []
            5 => [1 140]
            6 => [1 141]
            7 => [7]
            8 => [6]
            9 => [5]
            10 => [1]
            11 => [129]
            30 => [240]
            31 => [241]
            _ => [($s + 28)]
        }
    }
    let gap = match $s {
        2 | 3 => {start:10 end:12 checked_to:12}
        4 => {start:5 end:6 checked_to:6}
        _ => null
    }
    let t = match $s {1 | 5 => 30, 6 => 5, 7 => 1, _ => $s}
    let puts = ($keys | each {|k| {key:$k time:$t value:(text $k $s $cell.useful)}})
    {domain:$domain id:(100 + $s) gap:$gap puts:$puts erase:(if $s == $cell.width {7} else {null})}
}

def span [offset raw] {
    {offset:$offset len:($raw | str length --utf-8-bytes) digest:($raw | hash sha256)}
}

def index-bytes [rows writes] {
    let keys = ($writes | group-by key | transpose key values | update key {into int} | sort-by key | each {|k|
        {k:($k.key | into string) postings:($k.values | select slot ordinal time)}
    } | transpose -r -d)
    let words = ($writes | each {|v|
        $v.value | split row ' ' | uniq -c | each {|w|
            {token:$w.value value:[$v.slot $v.ordinal $v.key $w.count]}
        }
    } | flatten)
    let terms = ($words | group-by token | transpose key postings | sort-by key | each {|w|
        {k:$w.key postings:($w.postings | get value)}
    } | transpose -r -d)
    let ids = ($rows | each {|r| {k:($r.receipt.id | into string) slot:$r.receipt.slot}} | transpose -r -d)
    {rows:$rows keys:$keys terms:$terms ids:$ids} | to json -r
}

export def assemble [c:record domain:string through:int] {
    assert ($domain =~ '^[0-9a-f]{64}$' and $through <= $c.width)
    let requests = (1..$c.width | each {|s| request $c $domain $s})
    let policy = if $through == $c.width {$through} else {0}
    mut pins = [{domain:$domain through:0 commitment:$domain policy:$policy}]
    mut seen = []
    mut segments = []
    mut body = ""
    mut receipts = []
    mut prior = $domain
    for group in ($requests | chunks 8) {
        let start = ($body | str length)
        mut tape = ""
        mut writes = []
        mut rows = []
        for x in $group {
            let slot = $x.id - 100
            let conflict = if $x.gap == null {false} else {
                assert ($x.gap.checked_to == $x.gap.end)
                $seen | any {|k| $k >= $x.gap.start and $k < $x.gap.end}
            }
            let verdict = if $conflict {"Conflict"} else if ($x.puts | is-empty) and $x.erase == null {"ReadOnly"} else {"Commit"}
            let count = if $conflict {0} else {($x.puts | length)}
            let receipt = {slot:$slot id:$x.id verdict:$verdict events:$count}
            if $count > 0 {
                $seen = ($seen | append ($x.puts | get key))
                $writes = ($writes | append ($x.puts | enumerate | each {|p|
                    $p.item | merge {slot:$slot ordinal:$p.index}
                }))
            }
            let line = ($x | to json -r)
            let row = (span ($start + ($tape | str length)) $line)
            $prior = ([$prior $row.digest $receipt] | to json -r | hash sha256)
            $rows = ($rows | append {receipt:$receipt body:$row commitment:$prior erase:$x.erase})
            $receipts = ($receipts | append $receipt)
            $pins = ($pins | append {domain:$domain through:$slot commitment:$prior policy:$policy})
            $tape += $line + (char newline)
        }
        let data = (span $start $tape)
        $body += $tape
        let end = ($receipts | length) == $c.width
        let metadata = if $end and $c.layout == Tail {""} else {index-bytes $rows $writes}
        let index = if $metadata == "" {null} else {span ($body | str length) $metadata}
        $body += $metadata
        $segments = ($segments | append {data:$data index:$index tip:$prior erased:(if $end {[$c.width 7]} else {null})})
    }
    let manifest = {domain:$domain layout:$c.layout width:$c.width segments:$segments}
    let description = ($manifest | to json -r)
    let tapes = ($segments | get data.len | math sum)
    {
        manifest:$manifest description:$description pack:($description | hash sha256) body:$body
        domain:$domain requests:$requests receipts:$receipts pins:($pins | slice 0..$through)
        body_bytes:$tapes index_bytes:(($body | str length) - $tapes)
    }
}

export def applied [m through copies] {
    let parts = ($m.segments | slice 0..<($through // 8))
    let indexes = ($parts | where {|s| $s.index != null})
    let bytes = if ($indexes | is-empty) {0} else {$indexes | get index.len | math sum}
    let replay = ($parts | where {|s| $s.index == null} | each {|s| $s.data.len} | append 0 | math sum)
    {indexes:($copies * ($indexes | length)) index_bytes:($copies * $bytes)
     replayed:(if $replay > 0 {8} else {0}) replay_bytes:($copies * $replay) bodies:0 body_bytes:0}
}

export def write-size [domain:string member:int manifest wave:int sealed] {
    let mark = if $manifest == null {null} else {
        {manifest:$manifest wave:$wave previous:(if $wave == 1 {0} else {511})}
    }
    let prior = if $sealed == null {$wave - 1} else {$wave}
    let payload = ({domain:$domain member:$member mark:$mark sealed:$sealed} | to json -r)
    let row = {entity:"selection/v1" event_time:null operation:{kind:"put" payload:$payload}}
    {request_id:$"expect/($prior)" mutations:[$row]} | to json -r | str length --utf-8-bytes
}
