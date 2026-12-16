use std assert
use ./reflink-map.nu *

def main [] {
    let raw = "File size of data is 12000 (3 blocks of 4096 bytes)
   0:        0..       0:   66656665..  66656665:      1:             shared
   1:        1..       1:   67088869..  67088869:      1:   66656666:
   2:        2..       2:   66656667..  66656667:      1:   67088870: last,shared,eof"
    let actual = block-map $raw 12000
    let old = [66656665 66656666 66656667]
    assert ($actual == [66656665 67088869 66656667])
    let short = "File size of small is 99 (1 block of 4096 bytes)
   0:   0.. 0: 421.. 421: 1: last,eof"
    assert ((block-map $short 99) == [421])
    assert (try { block-map ($short | str replace 'last,eof' 'last,unwritten,eof') 99 | ignore; false } catch { true })
    let one = compare-maps $old $actual 4096 4096 12000
    assert ($one.matches_model and $one.measured_changed == [1] and $one.distinct_bytes_with_snapshot == 16384)
    let two = compare-maps $old [33 34 66656667] 4095 2 12000
    assert ($two.matches_model and $two.measured_changed == [0 1])
    let large = compare-maps $old [33 34 35] 8192 1 12000
    assert (not $large.matches_model and $large.distinct_bytes_with_snapshot == 24576)
    for pair in [
        ["4096 bytes" "512 bytes"] ["shared" "unknown_loc"] ["last," ""] ["1..       1" "2..       2"]
        ["67088869" "66656665"] ["66656665.." "0.."] ["12000" "11999"] ["1:   66656666" "2:   66656666"]
    ] {
        let bad = $raw | str replace -a $pair.0 $pair.1
        assert (try { block-map $bad 12000 | ignore; false } catch { true }) $"accepted ($pair)"
    }
    for row in [[0 0] [0 12001] [4095 2] [11999 2] [-1 3]] {
        assert (try { compare-maps $old $actual $row.0 $row.1 12000 | ignore; false } catch { true })
    }
    assert (try { compare-maps $old [66656666 66656665 66656667] 0 1 12000 | ignore; false } catch { true })
}
