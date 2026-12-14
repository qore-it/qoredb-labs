use std assert
use weave-bind.nu [sha stage]
use weave-lines.nu history
use select-physical-files.nu [read-bin le hex wire-version]

def run-data [dir:path shape:string run:int] {
    let bytes = read-bin ($dir | path join feed $shape $"run($run).bin")
    assert (($bytes | bytes length) == 20480)
    assert (($bytes | bytes at 18432..) == (0..2047 | each {0x[00]} | bytes collect))
    let versions = 0..575 | each {|n|
        let start = 32 * $n
        let wire = $bytes | bytes at $start..<($start + 32)
        let key = $n mod 16
        let b = $n // 144
        let slot = ($n // 16) mod 9
        assert ((le $wire 0 4) == $key + 1 and (le $wire 22 1) == $b)
        assert ((le $wire 20 2) == $slot + (if $b == 0 {1} else {10}))
        let tomb = $shape == Corrections and $run == 1 and $b == 1 and $slot == 1
        assert ((le $wire 23 1) == (if $tomb {1} else {0}))
        {id:(wire-version $wire) time:(le $wire 12 8) predecessor:(le $wire 24 8)
            deleted:$tomb raw:($wire | bytes at 4..<12)}
    }
    assert (($versions.id | uniq | length) == 576)
    $versions
}

def path-data [shape:string path:int feed:list] {
    let clocks = history {shape:$shape path:$path runs:2}
    let b = $path mod 4
    let k = $path // 4
    let selected = $clocks | each {|t|
        let common = $t.p <= 9
        let carrier = if $common {0} else if $b == 0 {4} else {4 * ($t.band - 1) + $b}
        let index = $carrier * 144 + (($t.p - 1) mod 9) * 16 + $k
        let fact = $feed | get $index
        assert ($fact.time == $t.t)
        $fact | insert position $t.p
    }
    assert ($selected.predecessor == ([0] ++ ($selected.id | drop 1)))
    let bounds = $clocks.t | each {|t|[($t - 1) $t ($t + 1)]} | flatten | uniq | sort
    let tests = [-9223372036854775808] ++ $bounds ++ [9223372036854775807]
    let n = $selected | length
    let answers = 0..$n | each {|cut|
        let visible = $selected | where position <= $cut | sort-by time position
        let hits = $tests | each {|t|
            let eligible = $visible | where time <= $t
            if ($eligible | is-empty) { {value:0x[00 00 00 00 00 00 00 00] state:absent} } else {
                let win = $eligible | get (($eligible | length) - 1)
                {value:$win.raw state:(if $win.deleted {'deleted'} else {'live'})}
            }
        }
        {raw:($hits.value | bytes collect) live:($hits | where state == live | length)
            deleted:($hits | where state == deleted | length) absent:($hits | where state == absent | length)}
    }
    {requests:(($n + 1) * ($tests | length)) raw:($answers.raw | bytes collect) live:($answers.live | math sum)
        deleted:($answers.deleted | math sum) absent:($answers.absent | math sum)
        changes:($selected | where time < 7000021 | length)}
}

def generation [dir:path n:int] {
    let seal = open ($dir | path join generations $"($n).json")
    assert ($seal.generation == $n and ($seal.runs | length) == 4 * $n)
    let paths = $seal.files | transpose name hash
    assert (($paths | length) == 20 * $n + 32)
    for f in $paths {
        assert ($f.name =~ '^(runs|prefix/dirs|dirs|feed)/(Forward|Corrections|Weave|Ties)/[A-Za-z0-9.]+$')
        assert ((sha $dir $f.name) == $f.hash) $"changed ($f.name)"
    }
    for row in $seal.runs {
        let src = $dir | path join runs $row.shape
        assert ((hex (read-bin ($src | path join $"run($row.run).root"))) == $row.root)
        assert ((hex (read-bin ($src | path join $"run($row.run).id"))) == $row.id)
        assert ((sha $src $"run($row.run).records.bin") == $row.records_sha256)
        assert ((sha ($dir | path join feed $row.shape) $"run($row.run).bin") == $row.feed_sha256)
    }
    $seal.runs
}

export def physical [d:path] {
    let report = stage $d physical
    let dir = $d | path join physical
    assert ($report.ok and $report.page_fit.fit and $report.page_fit.entries == 2048)
    let first = generation $dir 1
    let second = generation $dir 2
    assert ($second == $report.runs and $first == ($second | where run == 0))
    let pin = open --raw ($dir | path join CURRENT) | from json
    assert ($pin.generation == 2 and $pin.pin == (sha $dir generations/2.json))
    let switched = open ($dir | path join staging interrupted.json)
    assert ($switched.old_pin == (sha $dir generations/1.json) and $switched.signal == 9 and $switched.reopened_old)
    assert ($switched.prefix_sha256 == (sha $dir staging/install.bin) and $switched.unselected_rejected)
    let geometry = (stage $d depth).rows | where runs == 2
    let checks = $report.grid.shapes | par-each --threads 4 --keep-order {|shape|
        let feed = (run-data $dir $shape 0) ++ (run-data $dir $shape 1)
        assert (($feed.id | uniq | length) == 1152)
        let paths = 0..63 | each {|i|path-data $shape $i $feed}
        let truth = $paths.raw | bytes collect | hash sha256
        let totals = $paths | select requests live deleted absent | math sum
        let cells = $report.cells | where shape == $shape
        assert ($cells.layout == [Ticks Marks Order Pruned])
        for r in $cells {
            let g = $geometry | where shape == $shape and layout == $r.layout | get 0
            let root = $dir | path join dirs $shape
            assert ((sha $root $"($r.layout).bytes") == $g.index_sha256)
            assert ((sha $root $"($r.layout).map") == $g.pointers_sha256)
            assert ($r.entry_total == $g.key_bytes and $r.directory_pages == $g.pages and $r.entry_bytes == $g.sizes)
            assert ($r.answers == $truth and ($r | select requests live deleted absent) == $totals)
            assert ($r.cold.directory_reads == $r.requests and $r.preloaded.directory_reads == 0)
            for io in [$r.cold $r.preloaded] {
                assert ($io.replay_reads == 0 and $io.data_reads == $r.live + $r.deleted)
                assert ($io.page_bytes == $r.live * 4096 and $io.data_bytes == $io.data_reads * 5120)
            }
            assert ($r.preloaded.resident_work > 0 and $r.preloaded.resident_work <= $r.requests * $g.work)
        }
        $totals | merge {shape:$shape changes:($paths.changes | math sum) sha256:$truth}
    }
    let controls = $report.controls
    assert ($controls.changes.effective_matches == ($checks.changes | math sum))
    assert ($controls.changes.transactions == 396 and $controls.changes.members == 6336)
    assert ($controls.changes.stable_retries == 72 and $controls.changes.denied == 288)
    assert ($controls.verified_records == 12800 and $controls.sibling_positions == 54)
    assert ($controls.rehashed_wrong > 0 and ($controls.rejected | uniq | length) == 12)
    assert (($checks | length) == 4 and ($report.cells | length) == 16)
    {ok:true histories:$checks controls:$controls totals:($report.cells | select requests live deleted absent | math sum)}
}
