# Read closed generated stores after verify-wave. Count shared data blocks only once per history.
use std assert
use ./reflink-map.nu block-map

def bounded [argv: list] {
    let p = ^timeout -k 2s 30s ...$argv | complete
    assert ($p.exit_code == 0) $"($argv.0): ($p.stderr)"
    $p.stdout
}

def identity [file: path] {
    bounded [stat -c '%d:%i:%h:%s:%y:%z' -- $file] | str trim
}

def measure [source: path, dest: path, device: string, index: int, sample: record] {
    let name = 'history-' + ($index | fill -a r -w 3 -c '0')
    let history = $source | path join $name
    let files = $sample.totals | each {|v|
        assert ($v.member in [0 1]) "unexpected active voter"
        let dir = $history | path join ($v.member | into string)
        assert (($dir | path expand --strict) == $dir) "redirected voter"
        let names = ls -a $dir | get name | path basename | where $it =~ '^view($|-)'
        assert (($names | sort) == ($v.active_files.dir | sort)) "retained inventory changed"
        let current = if $sample.case.path == InlineSeal {
            'view'
        } else {
            let images = $sample.copies | where {|p|
                $p.member == $v.member and not $p.abandoned and $p.pin.through == $v.installed
            }
            assert (($images | length) == 1) "no unique serving catalog"
            'view-' + $images.0.catalog
        }
        assert ($current in $names) "missing serving catalog"
        $names | sort | each {|n|
            assert ($n =~ '^view(-[0-9a-f]{32})?$') "invalid catalog name"
            let file = $dir | path join $n store.qdb
            assert (($file | path type) == file and ($file | path expand --strict) == $file) "redirected store"
            let stamp = identity $file
            let fields = $stamp | split row ':'
            let bytes = $fields.3 | into int
            assert ($fields.0 == $device and $fields.2 == '1' and $bytes in 1..8388608) "invalid device, links or size"
            let log = $"($name)-($v.member)-($n).map"
            let text = bounded [filefrag -v $file]
            let blocks = block-map $text $bytes
            let digest = open --raw $file | hash sha256
            assert ((identity $file) == $stamp) "catalog changed during inspection"
            $text | save --raw ($dest | path join $log)
            {member: $v.member, name: $n, selected: ($n == $current), bytes: $bytes,
                sha256: $digest, map: $log, map_sha256: ($text | hash sha256), blocks: $blocks}
        }
    } | flatten
    let pages = $files.blocks | flatten
    let live = $files | where selected | get blocks | flatten
    let charged = ($pages | length) * 4096
    let distinct = ($pages | uniq | length) * 4096
    let serving = ($live | uniq | length) * 4096
    {index: $index, case: $sample.case, files: ($files | reject blocks),
        length_bytes: ($files.bytes | math sum), mapped_bytes: $charged,
        distinct_bytes: $distinct, duplicate_bytes: ($charged - $distinct),
        serving_bytes: $serving, extra_bytes: ($distinct - $serving)}
}

def main [trial: path, pin: string, work: path] {
    $env.LC_ALL = 'C'
    let source = $trial | path expand --strict
    let report = $source | path join report.json
    let raw = open --raw $report
    assert (($report | path type) == file and ($raw | hash sha256) == $pin) "wrong report pin"
    let data = $raw | from json
    assert ($data.schema == 'qoredb-reference/wave-order/v1' and
        $data.qualification == none and ($data.samples | length) == 200) "expected a complete generated wave trial"
    let device = bounded [stat -c '%d' -- $source] | str trim
    let parent = $work | path dirname | path expand --strict
    let dest = $parent | path join ($work | path basename)
    assert (not ($dest | str starts-with $"($source)/")) "work must be separate"
    bounded [mkdir -m 700 -- $dest] | ignore
    let cases = $data.samples | enumerate | par-each -k -t 6 {|s|
        measure $source $dest $device $s.index $s.item
    }
    assert (($cases | length) == 200 and ($cases.files | flatten | length) == 1280) "partial inventory"
    assert ((open --raw $report | hash sha256) == $pin) "report changed"
    let medians = $cases | group-by case.shape case.path | transpose shape paths | each {|shape|
        $shape.paths | transpose schedule rows | each {|p|
            assert (($p.rows | length) == 10) "unbalanced run"
            let bytes = $p.rows | reject index case files | math median
            {shape: $shape.shape, schedule: $p.schedule, bytes: $bytes}
        }
    } | flatten
    let result = {schema: 'qoredb-goals/wave-blocks/v1', report_sha256: $pin, qualification: none,
        block_bytes: 4096, medians: $medians, samples: $cases}
    $result | save ($dest | path join blocks.json)
    $medians
}
