# Reconstruct the ordered answer transcript without consulting a store.

def __j [v: any] {
    let d = ($v | describe)
    if $d == 'nothing' { 'null'
    } else if $d == 'bool' { if $v { 'true' } else { 'false' }
    } else if $d == 'int' { $v | into string
    } else if $d == 'string' { $v | to json -r
    } else if ($d | str starts-with 'list') or ($d | str starts-with 'table') {
        '[' + (($v | each {|x| __j $x } ) | str join ',') + ']'
    } else if ($d | str starts-with 'record') {
        '{' + (($v | columns | sort | each {|k| ($k | to json -r) + ':' + (__j ($v | get $k)) }) | str join ',') + '}'
    } else {
        error make { msg: $"roots-answers: value type ($d) is outside the canonical schema" }
    }
}

def __fail [what: string] { error make { msg: $"roots-answers: ($what)" } }

# Struct declaration order, as serde Serialize writes it into tags and pins.
def __gap_raw [g: any] {
    if ($g | describe) == 'nothing' { 'null' } else { '{"start":' + ($g.start | into string) + ',"end":' + ($g.end | into string) + ',"checked_to":' + ($g.checked_to | into string) + '}' }
}

def __intent_raw [it: any] {
    let puts = ('[' + (($it.puts | each {|p| '{"key":' + ($p.key | into string) + ',"time":' + ($p.time | into string) + ',"value":' + ($p.value | to json -r) + '}' }) | str join ',') + ']')
    '{"domain":' + ($it.domain | to json -r) + ',"id":' + ($it.id | into string) + ',"gap":' + (__gap_raw $it.gap) + ',"puts":' + $puts + ',"erase":' + (if ($it.erase | describe) == 'nothing' { 'null' } else { $it.erase | into string }) + '}'
}

def __receipt_raw [r: any] {
    '{"slot":' + ($r.slot | into string) + ',"id":' + ($r.id | into string) + ',"verdict":"' + $r.verdict + '","events":' + ($r.events | into string) + '}'
}

# history/model.rs replay(), including the erase commit as the policy change.
def __replay [domain: string, through: int, reqs: list] {
    mut policy = 0
    mut erased: list = []
    mut vers = []
    mut evs = []
    mut commits = []
    mut recs = []
    for slot in 1..=$through {
        let it = ($reqs | get ($slot - 1))
        let puts = $it.puts
        let gap = $it.gap
        let erase = $it.erase
        let conflict = (if ($gap | describe) == 'nothing' { false } else {
            (($vers | where {|v| $v.key >= $gap.start and $v.key < $gap.end }) | length) > 0
        })
        let verdict = (if $policy > 0 { 'Policy' } else if $conflict { 'Conflict' } else if ($puts | length) == 0 and ($erase | describe) == 'nothing' { 'ReadOnly' } else { 'Commit' })
        if $verdict == 'Commit' and ($erase | describe) != 'nothing' {
            $policy = $slot
            $erased = [$erase]
        } else if $verdict == 'Commit' {
            let row = ($puts | enumerate | each {|p| { key: $p.item.key, slot: $slot, ordinal: $p.index, time: $p.item.time, text: $p.item.value } })
            $vers = $vers ++ $row
            $evs = $evs ++ [{ slot: $slot, changes: $row }]
            $commits = $commits ++ [$slot]
        }
        let count = (if $verdict == 'Commit' { ($puts | length) } else { 0 })
        $recs = $recs ++ [{ slot: $slot, id: $it.id, verdict: $verdict, events: $count }]
    }
    mut pins = [{ domain: $domain, through: 0, commitment: $domain, policy: $policy }]
    mut commitment = $domain
    for slot in 1..=$through {
        let it = ($reqs | get ($slot - 1))
        let rec = ($recs | get ($slot - 1))
        let chain = ('[' + ($commitment | to json -r) + ',' + ((__intent_raw $it | hash sha256) | to json -r) + ',' + (__receipt_raw $rec) + ']')
        $commitment = ($chain | hash sha256)
        $pins = $pins ++ [{ domain: $domain, through: $slot, commitment: $commitment, policy: $policy }]
    }
    let puts = (if ($evs | is-empty) { 0 } else { $evs | each {|e| $e.changes | length } | math sum })
    let payload = (if ($evs | is-empty) { 0 } else { $evs | each {|e| $e.changes | each {|v| $v.text | str length } | math sum } | math sum })
    let erased_v = (if ($erased | is-empty) { null } else { $erased | get 0 })
    { through: $through, policy: $policy, erased: $erased_v, vers: $vers, evs: $evs, commits: $commits, receipts: $recs, pins: $pins, puts: $puts, payload: $payload }
}

def __doc [v: any, erased: any] {
    { slot: $v.slot, ordinal: $v.ordinal, key: $v.key, time: $v.time, text: (if $erased == $v.key { null } else { $v.text }) }
}

# Latest viable version; effective ties select the last maximum, as Rust max_by_key does.
def __point [m: record, cut: int, key: int, eff: any] {
    let vs = ($m.vers | where {|v| $v.key == $key and $v.slot <= $cut })
    if ($vs | is-empty) {
        null
    } else {
        mut best: list = []
        for v in $vs {
            if ($eff | describe) == 'nothing' { $best = [$v]
            } else if $v.time <= $eff and (($best | is-empty) or ($v.time >= ($best | get 0).time)) { $best = [$v] }
        }
        if ($best | is-empty) { null } else { __doc ($best | get 0) $m.erased }
    }
}

def __range [m: record, cut: int, start: int, end: int, eff: any] {
    if $start >= $end { [] } else {
        mut out = []
        for k in ($m.vers | where {|v| $v.key >= $start and $v.key < $end } | get key | uniq | sort) {
            if $m.erased != $k {
                let d = (__point $m $cut $k $eff)
                if $d != null { $out = $out ++ [$d] }
            }
        }
        $out
    }
}

def __rank [m: record, cut: int, term: string, eff: any] {
    mut hits = []
    for k in ($m.vers | get key | uniq | sort) {
        if $m.erased != $k {
            let d = (__point $m $cut $k $eff)
            if $d != null and $d.text != null {
                let n = ($d.text | split row -r '\s+' | where {|t| $t != '' and $t == $term } | length)
                if $n > 0 { $hits = $hits ++ [[$n $d]] }
            }
        }
    }
    $hits | sort-by {|h| (($h | get 0) * -1000000) + (($h | get 1) | get key) }
}

def __feed [m: record, cut: int, after: int, limit: int] {
    $m.commits | where {|s| $s > $after and $s <= $cut } | first $limit | each {|s|
        { slot: $s, id: ($m.receipts | get ($s - 1)).id, changes: (($m.evs | where {|e| $e.slot == $s } | get 0).changes | each {|v| __doc $v $m.erased }) }
    }
}

export def answers [through:int, domain:string, reqs:list, recs_in:list, pins_in:list, audit:record, --reads:record] {
    if $through not-in [8 24 32] { __fail 'through out of range' }
    if ($reqs | length) < $through { __fail 'requests shorter than through' }
    let model = (__replay $domain $through $reqs)
    if ($recs_in | length) < $through { __fail 'receipts shorter than through' }
    for i in 0..<$through {
        if (__j ($recs_in | get $i)) != (__j ($model.receipts | get $i)) { __fail $"receipt ($i + 1) differs from replay" }
    }
    if ($pins_in | length) < ($through + 1) { __fail 'pins shorter than through plus one' }
    for i in 0..=$through {
        if (__j ($pins_in | get $i)) != (__j ($model.pins | get $i)) { __fail $"pin c($i) differs from replay" }
    }

    let point_cases = [{k: 0, e: null}, {k: 1, e: null}, {k: 1, e: 4}, {k: 1, e: 5}, {k: 1, e: 6}, {k: 1, e: 30}, {k: 7, e: null}, {k: 10, e: null}, {k: 10, e: 2}, {k: 11, e: null}, {k: 129, e: null}, {k: 129, e: 30}, {k: 5, e: null}, {k: 6, e: null}, {k: 3, e: null}, {k: 4, e: null}, {k: 8, e: null}, {k: 250, e: null}]
    let range_cases = [{s: 0, x: 1, e: null}, {s: 1, x: 2, e: null}, {s: 1, x: 2, e: 6}, {s: 3, x: 5, e: null}, {s: 5, x: 8, e: null}, {s: 5, x: 8, e: 9}, {s: 10, x: 12, e: null}, {s: 128, x: 130, e: null}, {s: 239, x: 242, e: null}]
    let rank_cases = [{t: 'red', e: null}, {t: 'red', e: 6}, {t: 'blue', e: null}, {t: 'Red', e: null}, {t: 're', e: null}, {t: 'x', e: null}]

    mut log = []
    mut points = 0
    mut ranges = 0
    mut ranks = 0
    mut feeds = 0
    mut retries = 0
    # First read and inherited fork point each resolve slot one.
    mut loads = [1 1]
    $log = $log ++ [(__j $through)]
    for cut in 0..=$through { $log = $log ++ [(__j ($model.pins | get $cut))] }
    for cut in 0..=$through {
        for p in $point_cases {
            let hit = (__point $model $cut $p.k $p.e)
            if $hit != null { $loads = $loads ++ [$hit.slot] }
            $log = $log ++ [(__j $hit)]
            $points += 1
        }
        for r in $range_cases {
            let rows = (__range $model $cut $r.s $r.x $r.e)
            $loads = $loads ++ ($rows | each {|x| $x.slot} | uniq)
            $log = $log ++ [(__j $rows)]
            $ranges += 1
        }
        for r in $rank_cases {
            let hits = (__rank $model $cut $r.t $r.e)
            $loads = $loads ++ ($hits | each {|x| $x.1.slot} | uniq)
            $log = $log ++ [(__j $hits)]
            $ranks += 1
        }
        let first = (__feed $model $cut 0 1)
        $loads = $loads ++ ($first | each {|x| $x.slot})
        $log = $log ++ [(__j $first)]
        $feeds = $feeds + 1
    }
    for cut in ([0 1 2 3 5 6 7 $through] | where {|c| $c <= $through } | uniq | sort) {
        mut after = 0
        loop {
            let page = (__feed $model $cut $after 8)
            $loads = $loads ++ ($page | each {|x| $x.slot})
            $log = $log ++ [(__j $page)]
            $feeds = $feeds + 1
            let nxt = (if ($page | length) == 0 { null } else { $page | last | get slot })
            if ($nxt != null) and ($nxt > $after) { $after = $nxt } else { break }
        }
    }
    let final = (__feed $model $through 1 3)
    $loads = $loads ++ ($final | each {|x| $x.slot})
    $log = $log ++ [(__j $final)]
    $feeds = $feeds + 1

    for slot in 1..=$through { $log = $log ++ [(__j ($model.receipts | get ($slot - 1)))]; $retries = $retries + 1 }
    if $through < ($reqs | length) {
        for idx in $through..<($reqs | length) { $log = $log ++ ['null']; $retries = $retries + 1 }
    }
    if ($reqs | length) > 0 {
        $log = $log ++ [(__j { err: 'Mismatch' }) 'null']
        $retries = $retries + 2
    }
    if $through < 255 { $log = $log ++ [(__j 'err')] }
    if $through >= 1 {
        $log = $log ++ [(__j { err: 'Stale' }) (__j { err: 'Stale' })]
        let rows = ($model.evs | where {|e| ($e.changes | length) > 0 })
        let fu = (if ($rows | is-empty) { 0 } else { ((($rows | get 0).changes | get 0).text | str length) })
        let forked = { slot: ($through + 1), ordinal: 0, key: 4, time: 59, text: ('k004 p000 ' | fill -w $fu -c 'x') }
        $log = $log ++ [
            (__j 'ok') 'null' 'null' (__j { err: 'Denied' })
            (__j $forked) (__j (__point $model 1 1 null)) 'null' 'null'
            (__j 'ok') (__j $forked) 'null' (__j { err: 'Denied' })
        ]
    }
    $log = $log ++ [(__j $through)]

    if $reads != null {
        let lengths = ($reqs | each {|x| __intent_raw $x | str length --utf-8-bytes})
        let bytes = ($loads | each {|n| $lengths | get ($n - 1)} | math sum)
        if ($loads | length) != $reads.bodies or $bytes != $reads.body_bytes {
            __fail $"expected ($loads|length) payload reads, ($bytes) bytes"
        }
    }
    let digest = (('[' + ($log | str join ',') + ']') | hash sha256)
    let computed = {
        points: $points, ranges: $ranges, ranks: $ranks, feeds: $feeds, retries: $retries,
        digest: $digest, expected_digest: $digest, mismatches: 0, first_mismatch: null,
        pins: ($through + 1), forks: (if $through >= 1 { 12 } else { 0 }), cuts: $through,
        input_len: ($reqs | length), puts: $model.puts, payload_bytes: $model.payload,
    }
    for f in ($computed | columns) {
        if not ($f in ($audit | columns)) { __fail $"audit lacks ($f)" }
        let want = (__j ($computed | get $f))
        let got = (__j ($audit | get $f))
        if $want != $got { __fail $"audit.($f) expected ($want) observed ($got)" }
    }
    null
}
