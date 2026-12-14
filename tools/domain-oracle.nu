use std assert

export def effects [log:list --last-mixed:int = 72 --stride:int = 4] {
    assert ($stride > 0) "non-positive mixed position stride"
    mut records = []
    mut latest = {}
    mut inherited = {}
    for row in ($log | enumerate) {
        let s = $row.index + 1
        let req = $row.item.intent.request
        let branch = $req.base.branch
        let cut = $req.base.cut
        let mixed = $s >= 25 and $s <= $last_mixed
        let at = if $s in [4 5] {2} else if $s in 11..18 {10 + 4 * (($s - 11) // 4)
        } else if $mixed {24 + $stride * (($s - 25) // $stride)} else {$s - 1}
        assert ($req.id == 260000 + $s and $row.item.receipt.sequence == $s and $cut.through == $at)
        assert ($cut.checkpoint == $at + 2 and $cut.group == $at and $cut.epoch == 1)
        assert ($row.item.intent.actor == ([0 7 8] | get $branch))
        let verdict = match $s {
            12 | 16 => 'Conflict'
            13 | 18 => 'ReadOnly'
            14 | 17 => 'Exists'
            _ => {if $s in 11..18 or $mixed {'Committed'}}
        }
        assert ($row.item.verdict == $verdict) $"incorrect decision ($s)"
        if $s in [4 5] {
            let child = $s - 3
            assert ($req.action.Fork.child == $child and $req.action.Fork.owner == ([0 7 8] | get $child))
            for key in ($inherited | columns) {
                $latest = $latest | insert $"($child)/($key)" ($inherited | get $key)
            }
        }
        if $verdict not-in [null Committed] or 'Update' not-in ($req.action | columns) {
            assert ($row.item.receipt.events == 0)
            continue
        }
        let writes = $req.action.Update
        assert ($row.item.receipt.events == ($writes | length) and ($writes.key | uniq | length) == ($writes | length))
        mut changes = []
        for write in ($writes | enumerate) {
            let key = $write.item.key
            let label = $"($branch)/($key)"
            let id = {transaction:$s ordinal:$write.index}
            let previous = $latest | get -o $label
            let doc = {key:$key id:$id previous:$previous time:$write.item.time edit:$write.item.edit}
            $latest = $latest | upsert $label $id
            if $s <= 2 {$inherited = $inherited | upsert ($key | into string) $id}
            $changes = $changes | append $doc
        }
        $records = $records | append {branch:$branch position:$s request:$req.id changes:$changes}
    }
    $records
}

export def visible [records:list b:int cut:int policy:int] {
    $records | where {|r|$r.position <= $cut and ($r.branch == $b or ($r.branch == 0 and $r.position <= 2))} |
        each {|r|
            let changed = $r.changes | each {|v|
                if $policy >= 78 and $v.key == 31 {$v | update edit 'Erased'
                } else if $policy >= 74 and $policy < 77 and $v.key == 9 {$v | update edit 'Denied'
                } else {$v}
            }
            $r | update changes $changed
        }
}

export def pick [by_key:record key:int selector:string] {
    let rows = $by_key | get -o ($key | into string) | default []
    if ($rows | is-empty) {return null}
    if $selector == 'old' {return $rows.0}
    if $selector == 'latest' {return ($rows | get (($rows | length) - 1))}
    if $selector == 'early' {return null}
    let kept = if $selector in ['time' 'max'] {
        $rows | where {|v|$selector == max or $v.time <= 20} | sort-by time id.transaction
    } else {$rows | where id.transaction == ($selector | into int) and id.ordinal == 0}
    if not ($kept | is-empty) {$kept | get (($kept | length) - 1)}
}

export def results [by_key:record selector:string lo:int hi:int terms:list] {
    let rows = if $selector == all {$by_key | values | flatten} else {
        $by_key | columns | each {|key|pick $by_key ($key | into int) $selector}
    }
    let allowed = $rows | where {|v|($v.edit | describe) =~ '^record'}
    let range = {|v|$v.key >= $lo and $v.key < $hi}
    if ($terms | is-empty) {
        return ($allowed | where $range | where {|v|$selector == all or 'Delete' not-in ($v.edit | columns)} |
            sort-by key id.transaction id.ordinal | each {|v|{doc:$v score:null}})
    }
    let corpus = $allowed | where {|v|'Delete' not-in ($v.edit | columns)} | each {|v|
        let words = $v.edit | values | get 0 | str lowercase | split row ' ' | where $it != ''
        {doc:$v words:$words count:($words | length)}
    }
    if ($corpus | is-empty) {return []}
    let len = $corpus.count | math sum
    let n = $corpus | length
    $corpus | where {|v|do $range $v.doc} | where {|d|$terms | all {|t|$t in $d.words}} |
        each {|v|
            let num = 4 * $len * ($v.words | where {|w|$w in $terms} | length)
            let den = $num + $len + 3 * $n * $v.count
            {doc:$v.doc score:{numerator:$num denominator:$den} order:(0 - $num / $den)}
        } | sort-by order doc.key doc.id.transaction doc.id.ordinal | each {|hit|$hit | reject order}
}

def examine [r:record records:list] {
    let feed = visible $records $r.branch $r.cut $r.policy
    let by = $feed.changes | flatten | group-by key
    let points = [[k sel];[0 latest] [0 old] [0 time] [0 early] [0 max] [0 '6'] [0 '7'] [0 '10']
        [8 latest] [9 latest] [16 time] [31 latest] [230 latest]]
    let queries = [[sel lo hi terms];[latest 0 48 []] [time 0 48 []] [latest 0 48 [red]]
        [time 0 48 [red]] [latest 0 48 [red berry]] [all 0 48 [private]] [all 0 3 []] [latest 8 18 [red]]]
    let values = $points | each {|p|pick $by $p.k $p.sel | to json -r}
    let pages = $queries | each {|q|
        let items = results $by $q.sel $q.lo $q.hi $q.terms
        {raw:($items | to json -r) count:($items | length) pages:([1 ((($items | length) + 2) // 3)] | math max)}
    }
    let raw = [($feed | to json -r) ($values | str join) ($pages.raw | str join)] | str join
    let label = $"($r.branch)/($r.cut)/($r.policy)"
    assert ($r.deliveries == ($feed | length) and $r.feed_pages == ($r.cut + 2) // 3) $"feed ($label)"
    assert ($r.points == 13 and $r.ranges == 8 and $r.hits == ($pages.count | math sum)) $"queries ($label)"
    assert ($r.pages == ($pages.pages | math sum) and $r.digest == ($raw | hash sha256)) $"logical proof ($label)"
    $r.digest
}

export def bytes [v:record] {
    if 'Delete' in ($v.edit | columns) {0} else {$v.edit | values | get 0 | str length --utf-8-bytes}
}

export def inventory [log:list exams:list] {
    assert (($log | length) == 80 and ($exams | length) == 75)
    let records = effects $log
    let docs = $records.changes | flatten
    let sizes = $docs | each {|v|{value:(bytes $v) key:$v.key}}
    let total = $sizes.value | math sum
    let excluded = $sizes | where key == 31 | get value | math sum
    let decisions = $exams | par-each --threads 6 --keep-order {|r|examine $r $records}
    assert (($decisions | length) == 75)
    let orders = $records | where position in 25..72 | each {|r|$r.changes | each {|v|bytes $v} | math sum}
    {inventory:{positions:80 updates:($records | length) versions:($docs | length) deletes:($sizes | where value == 0 | length)
        retained_bytes:($total - $excluded) excluded_bytes:$excluded mutation_bytes:$total}
        groups:($orders | chunks 4 | each {|g|$g | math sum}) claims:($decisions | length)
        signatures:($decisions | str join | hash sha256)
        root_positions:($records | where branch == 0 and position <= 73 | get position)}
}
