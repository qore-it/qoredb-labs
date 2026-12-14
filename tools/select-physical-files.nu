# Independent file-level checks for a Select 024 physical layout: stored
# manifests, canonical feed, routing index, sealed record tables, guards,
# anchor and fence. It compares bytes with the fixture; it does not reopen the
# Rust reader or decode the coded bodies.

use ./select-physical-fixture.nu *

export def magic [] { ([('qoredb-edge/v1' | into binary) (0x[00])] | bytes collect) }

export def le-at [b: binary] { $b | bytes reverse | encode hex | $"0x($in)" | into int }

export def le [b: binary, off: int, n: int] { le-at ($b | bytes at $off..<($off + $n)) }

export def hex [b: binary] { $b | encode hex | str lowercase }

export def digest [magic: binary, domain: string, parts: list<binary>] {
    let body = ($parts | each {|p| ([(($p | bytes length) | into binary) $p] | bytes collect) })
    ([$magic ($domain | into binary)] | append $body) | bytes collect | hash sha256
}

export def u64b [v: int] { $v | into binary }

export def u32b [v: int] { $v | into binary | bytes at 0..<4 }

export def u8b [v: int] { $v | into binary | bytes at 0..<1 }

export def ints-bin [xs: list<int>] { $xs | each {|v| $v | into binary | bytes at 0..<1 } | bytes collect }

export def read-bin [p: path] { open --raw $p | into binary }

export def wire-version [w: binary] { le $w 4 8 }

# Entry offsets follow pack(): an entry that would cross a 4 KiB page is
# pushed to the next page boundary.
export def entries [sizes: list<int>] {
    if ($sizes | length) == 0 { return {entries: [], end: 0} }
    mut off = 0
    mut out = []
    for k in 0..(($sizes | length) - 1) {
        let sz = ($sizes | get $k)
        if (($off mod 4096) + $sz) > 4096 { $off = (($off + 4095) // 4096) * 4096 }
        $out = ($out | append {k: $k, off: $off, size: $sz})
        $off = $off + $sz
    }
    {entries: $out, end: $off}
}

export def header-bytes [shape: string, layout: string, k: int] {
    ([ (u32b (label $shape $k)) (0..($BANDS - 1) | each {|b| u8b (ordinal $shape $layout $k $b)} | bytes collect) ] | bytes collect)
}

# Deep check of one stored layout. `wires` are the 576 canonical feed records.
export def case [data: path, shape: string, layout: string, row: record, magic: binary, wires: list<binary>, facts: list] {
    let dir = ($data | path join 'history' $"($shape)-($layout)")
    let names = (ls $dir | get name | each {|p| $p | path basename } | sort)
    if $names != ['anchor.bin' 'feed.bin' 'index.bin' 'records.bin'] { error make {msg: $"unexpected files in ($shape)-($layout)"} }
    let anchor = (read-bin ($dir | path join 'anchor.bin'))
    let feed = (read-bin ($dir | path join 'feed.bin'))
    let index = (read-bin ($dir | path join 'index.bin'))
    let recs = (read-bin ($dir | path join 'records.bin'))
    if ($anchor | bytes length) != $row.files.anchor { error make {msg: 'anchor size differs'} }
    if ($feed | bytes length) != $row.files.replay or ($feed | bytes length) != 20480 { error make {msg: 'feed size differs'} }
    if ($index | bytes length) != $row.files.index { error make {msg: 'index size differs'} }
    if ($recs | bytes length) != $row.files.records or ($recs | bytes length) != 8192000 { error make {msg: 'record file size differs'} }
    let stamps = ($row.files.manifest | transpose key value)
    for item in $stamps {
        let got = (read-bin ($dir | path join $item.key) | hash sha256)
        if $got != $item.value { error make {msg: $"manifest hash differs for ($item.key)"} }
    }
    let ipages = (($index | bytes length) // 4096)
    let ident = (digest $magic 'temporal-policy' [($shape | into binary) ($layout | into binary) (4 | into binary) $feed])
    let zero = ($feed | bytes at 18432..<20480 | encode hex | str replace -a '0' '')
    if ($zero | str length) != 0 { error make {msg: 'feed padding is not zero'} }

    # Index: header ordinals plus either the version list or the switch segments.
    let all = (entries $row.files.sizes)
    if $all.end > ($index | bytes length) or (($all.end + 4095) // 4096) * 4096 != ($index | bytes length) { error make {msg: 'index length and entry sizes disagree'} }
    let occupancy = ($all.entries | group-by {|e| $e.off // 4096 } | transpose page rows | get rows | each {|r| $r | length} | sort)
    if $occupancy != ($row.files.occupancy | sort) { error make {msg: 'index occupancy differs'} }
    mut pub_entries = 0
    mut pub_facts = 0
    mut longest = 0
    for e in $all.entries {
        let ent = ($index | bytes at $e.off..<($e.off + $e.size))
        let hdr = (header-bytes $shape $layout $e.k)
        if ($ent | bytes at 0..<8) != $hdr { error make {msg: $"wrong key entry header ($shape)-($layout) ($e.k)"} }
        $pub_entries += 1
        if $layout == 'Flat' {
            if (hex ($ent | bytes at 8..<32)) != '000000000000000000000000000000000000000000000000' { error make {msg: 'Flat key entry reserve is not zero'} }
            if $e.size != 32 + 36 * 48 { error make {msg: 'Flat key entry size differs'} }
            let ordered = (0..35 | each {|j|
                    let band = ($j // $VIEWS)
                    let slot = ($j mod $VIEWS)
                    let position = ($slot + 1 + (if $band == 0 { 0 } else { $VIEWS }))
                    {
                        wire: ($wires | get ($j * $KEYS + $e.k)),
                        ord: (ordinal $shape $layout $e.k $band),
                        slot: $slot,
                        effective: (effective $shape $e.k (if $band == 0 { 0 } else { $band - 1 }) $position),
                        band: $band,
                        position: $position
                    }
                } | sort-by effective band position)
            for j in 0..35 {
                let want = ($ordered | get $j)
                let at = (32 + $j * 48)
                if ($ent | bytes at $at..<($at + 32)) != $want.wire { error make {msg: 'Flat version order or bytes differ'} }
                let tail = ([ (u64b $want.ord) (u64b $want.slot) ] | bytes collect)
                if ($ent | bytes at ($at + 32)..<($at + 48)) != $tail { error make {msg: 'Flat locator differs'} }
                $pub_facts += 1
            }
            $longest = ([$longest 36] | math max)
        } else {
            mut cum = 32
            for branch in 0..($BRANCHES - 1) {
                let start = (le $ent (8 + $branch * 8) 4)
                let len = (le $ent (12 + $branch * 8) 4)
                if $start != $cum { error make {msg: 'switch segment start differs'} }
                let events = ($facts | where {|f| $f.k == $e.k and ($f.band == 0 or $f.band == $branch + 1) } | get effective | uniq | sort)
                mut prev = (-1)
                for j in 0..<($len) {
                    let so = ($start + $j * 16)
                    let fromb = ($ent | bytes at $so..<($so + 8))
                    let through = (le $ent ($so + 8) 4)
                    if (le $ent ($so + 12) 4) != 0 { error make {msg: 'segment padding differs'} }
                    if $through > $VIEWS { error make {msg: 'switch prefix length out of range'} }
                    if $j == 0 {
                        if (hex $fromb) != '0000000000000080' { error make {msg: 'first segment must start at the lower sentinel'} }
                    } else {
                        let from = (le-at $fromb)
                        if not ($events | any {|x| $x == $from }) { error make {msg: 'switch boundary is not a fixture event'} }
                        if $from <= $prev { error make {msg: 'switch boundaries are not increasing'} }
                        $prev = $from
                    }
                }
                $cum = $cum + $len * 16
                $longest = ([$longest $len] | math max)
            }
            if $cum != $e.size { error make {msg: 'switch entry size differs'} }
        }
    }
    if $longest != $row.files.longest { error make {msg: 'longest segment path differs'} }

    # Sealed records: the authenticated table repeats on all 25 pages of a star,
    # and its nine descriptors are the canonical versions for that band.
    mut stars = 0
    mut tables = 0
    mut seen = []
    for star in 0..($STARS - 1) {
        let base = ($star * 128000)
        let tab = ($recs | bytes at ($base + 64)..<($base + 416))
        if (hex ($tab | bytes at 0..<32)) != $ident { error make {msg: 'record table is not bound to the run identity'} }
        let k = (le $tab 32 8)
        let band = (le $tab 40 8)
        let ord = (le $tab 48 8)
        let views = (le $tab 56 8)
        if $views != $VIEWS or $ord != $star { error make {msg: 'record table header differs'} }
        if $ord != (ordinal $shape $layout $k $band) { error make {msg: 'record star ordinal differs'} }
        let want = (0..($VIEWS - 1) | each {|slot| $wires | get (($band * $VIEWS + $slot) * $KEYS + $k) } | bytes collect)
        if ($tab | bytes at 64..<352) != $want { error make {msg: 'record descriptors differ from the feed'} }
        for pg in 1..24 {
            if ($recs | bytes at ($base + $pg * 5120 + 64)..<($base + $pg * 5120 + 416)) != $tab { error make {msg: 'record table changes between pages'} }
            $tables += 1
        }
        $stars += 1
        $seen = ($seen | append $"($k):($band)")
    }
    if $stars != $STARS or ($seen | sort | uniq | length) != $STARS { error make {msg: 'record stars do not cover every band'} }

    # Every outer guard is the 64 B edge guard over its inner record.
    let zeros16 = (0x[00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00])
    mut guards = 0
    for i in 0..1599 {
        let head = ([($i | into binary) (5056 | into binary) $zeros16] | bytes collect)
        let payload = ($recs | bytes at ($i * 5120 + 64)..<($i * 5120 + 5120))
        let want = ([$head ((digest $magic 'guard' [$head $payload]) | decode hex)] | bytes collect)
        if ($recs | bytes at ($i * 5120)..<($i * 5120 + 64)) != $want { error make {msg: 'record guard differs'} }
        $guards += 1
    }

    # Anchor: trusted header, pointer table, page hashes and bound.
    let ptr = (($all.entries | length) * 16)
    let want_len = (128 + $ptr + ($ipages + 5) * 32)
    if ($anchor | bytes length) != $want_len { error make {msg: 'anchor length differs'} }
    if ($anchor | bytes at 0..<8 | encode hex) != '53454C4543543234' { error make {msg: 'anchor magic differs'} }
    if (le $anchor 8 8) != 4 or (le $anchor 16 8) != ($index | bytes length) or (le $anchor 24 8) != 7 { error make {msg: 'anchor header differs'} }
    let pid = (hex ($anchor | bytes at 64..<96))
    if $pid != $ident { error make {msg: 'anchor identity differs'} }
    mut ptrs = 0
    for e in $all.entries {
        let at = (128 + $e.k * 16)
        if (le $anchor $at 4) != (label $shape $e.k) or (le $anchor ($at + 4) 4) != $e.off or (le $anchor ($at + 8) 4) != $e.size or (le $anchor ($at + 12) 4) != $e.k {
            error make {msg: 'anchor pointer differs from the index'}
        }
        $ptrs += 1
    }
    mut pages = 0
    for i in 0..<($ipages) {
        let h = (digest $magic 'auxiliary' [($index | bytes at ($i * 4096)..<(($i + 1) * 4096))])
        if (hex ($anchor | bytes at (128 + $ptr + $i * 32)..<(128 + $ptr + $i * 32 + 32))) != $h { error make {msg: 'index page hash differs'} }
        $pages += 1
    }
    for i in 0..4 {
        let h = (digest $magic 'auxiliary' [($feed | bytes at ($i * 4096)..<(($i + 1) * 4096))])
        let at = (128 + $ptr + ($ipages + $i) * 32)
        if (hex ($anchor | bytes at $at..<($at + 32))) != $h { error make {msg: 'feed page hash differs'} }
        $pages += 1
    }
    let bound = (digest $magic 'temporal-coverage' [($anchor | bytes at 0..<96) ($anchor | bytes at 128..<($anchor | bytes length))])
    if (hex ($anchor | bytes at 96..<128)) != $bound { error make {msg: 'anchor bound differs'} }
    let fence = (digest $magic 'pinned' [$anchor])
    if (($fence | decode hex) != (ints-bin $row.files.fence.anchor)) { error make {msg: 'fence anchor differs'} }
    if $row.files.fence.tenant != 7 or $row.files.fence.epoch != 4 or $row.files.fence.branches != 7 or $row.files.fence.purged != null {
        error make {msg: 'fence context differs'}
    }

    {
        files: 4,
        hashes: 4,
        feed_positions: (($feed | bytes at 0..<18432 | bytes length) // (32 * $KEYS)),
        index_entries: $pub_entries,
        index_facts: $pub_facts,
        record_tables: $tables,
        stars: $stars,
        guards: $guards,
        anchor_pages: $pages,
        anchor_pointers: $ptrs,
        identity: $ident,
        longest: $longest
    }
}

# Canonical feed for a shape: 576 facts, fixture fields and predecessor chain.
export def canonical-feed [data: path, shape: string, layout: string, facts: list, magic: binary] {
    let dir = ($data | path join 'history' $"($shape)-($layout)")
    let raw = (read-bin ($dir | path join 'feed.bin'))
    if ($raw | bytes length) != 20480 { error make {msg: 'feed size differs'} }
    let wires = (0..575 | each {|i| $raw | bytes at ($i * 32)..<($i * 32 + 32) })
    mut preds = 0
    mut fields = 0
    mut versions = []
    for i in 0..575 {
        let w = ($wires | get $i)
        let k = ($i mod $KEYS)
        let want = ($facts | get $i)
        if (le $w 0 4) != $want.key or (le $w 12 8) != $want.effective or (le $w 20 2) != $want.position or (le $w 22 1) != $want.band or (le $w 23 1) != (if $want.deleted { 1 } else { 0 }) {
            error make {msg: $"feed fact ($i) differs from the fixture"}
        }
        $fields += 1
        let slot = ($i // $KEYS mod $VIEWS)
        let band = ($i // ($VIEWS * $KEYS))
        let prior = (if $slot > 0 { wire-version ($wires | get ($i - $KEYS)) } else if $band == 0 { 0 } else { wire-version ($wires | get (8 * $KEYS + $k)) })
        if (le $w 24 8) != $prior { error make {msg: 'feed predecessor chain differs'} }
        $preds += 1
        $versions = ($versions | append (le $w 4 8))
    }
    if ($versions | uniq | length) != 576 { error make {msg: 'feed versions are not distinct'} }
    {wires: $wires, versions: $versions, fields: $fields, predecessors: $preds}
}
