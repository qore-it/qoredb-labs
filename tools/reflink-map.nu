use std assert

const ROW = '^\s*(\d+):\s*(\d+)\.\.\s*(\d+):\s*(\d+)\.\.\s*(\d+):\s*(\d+):(?:\s*\d+:)?\s*([a-z,]*)\s*$'

# Accept only a dense, settled map. Do not mistake unknown blocks for shared ones.
export def block-map [text: string, size: int] {
    assert ($size in 1..8388608) "invalid extent size"
    let n = ($size + 4095) // 4096
    let lines = $text | lines
    let header = $" is ($size) \(($n) block"
    assert ($lines | any {|line|
        (($line | str starts-with 'File size of ') and ($line | str contains $header) and
            ($line | str ends-with ' of 4096 bytes)'))
    }) "expected 4 KiB filefrag map with exact file size"
    let spans = $lines | where $it =~ '^\s*\d+:'
    mut blocks = []
    for span in ($spans | enumerate) {
        let fields = $span.item | parse --regex $ROW
        assert (($fields | length) == 1) "unrecognized extent line"
        let row = $fields.0 | values
        let a = $row | slice 0..5 | into int
        let flags = $row.6 | split row ',' | where $it != ''
        assert ($flags | all {|f| $f in [last shared eof]}) "unsupported or unsettled extent"
        assert ($a.0 == $span.index and $a.1 == ($blocks | length) and $a.2 < $n and
            $a.3 > 0 and $a.5 > 0 and $a.5 <= $n and $a.2 - $a.1 == $a.5 - 1 and
            $a.4 - $a.3 == $a.5 - 1) "discontinuous or inconsistent filefrag map"
        assert (('last' in $flags) == ($a.2 == $n - 1)) "misplaced final extent"
        $blocks = $blocks ++ ($a.3..$a.4 | each {|x| $x})
    }
    assert (($blocks | length) == $n and ($blocks | uniq | length) == $n) "missing or aliased data blocks"
    $blocks
}

export def compare-maps [held: list<int>, current: list<int>, offset: int, bytes: int, size: int] {
    assert ($size in 1..8388608 and $bytes in 1..$size and $offset >= 0 and
        $offset <= $size - $bytes) "piece outside file"
    let count = ($size + 4095) // 4096
    assert (($held | length) == $count and ($current | length) == $count) "block count changed"
    let changed = $current | enumerate | where {|r| ($held | get $r.index) != $r.item}
    assert ($changed | all {|r| $r.item not-in $held}) "unexpected remapped source block"
    let start = $offset // 4096
    let end = ($offset + $bytes - 1) // 4096
    let dirty = $start..$end | each {|i| $i}
    let actual = $changed | each {|r| $r.index}
    assert ($dirty | all {|i| $i in $actual}) "a rewritten block still aliases the snapshot"
    {
        block_bytes: 4096
        source_blocks: $count
        expected_changed: $dirty
        measured_changed: $actual
        matches_model: ($actual == $dirty)
        distinct_bytes_with_snapshot: (4096 * ($count + ($actual | length)))
    }
}
