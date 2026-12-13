use std assert

def bins [lengths:list<int> cohort:int] {
    let items = ($lengths | enumerate | where {|e| $e.index mod 4 == $cohort} | get item | sort --reverse)
    mut sizes = []
    for item in $items {
        assert ($item in 1..4096)
        let first = ($sizes | enumerate | where {|b| $b.item + $item <= 4096} | get index)
        if ($first | is-empty) {
            $sizes = $sizes | append $item
        } else {
            let i = $first.0
            $sizes = $sizes | update $i (($sizes | get $i) + $item)
        }
    }
    $sizes | length
}

def validate [file:path bytes:int sha:string] {
    let r = (^timeout -k 3s 30s sha256sum -- $file | complete)
    assert ($r.exit_code == 0 and ($r.stdout | split row ' ' | get 0) == $sha) $"hash mismatch ($file)"
    assert ((ls $file | get 0.size | into int) == $bytes)
}

export def verify-pages [r:record spec:record folder:path] {
    let modes = [Raw Single Packed Group4]
    let names = [
        wrong_cohort_authorization packet_payload_tamper packet_guard_digest_tamper
        packet_guard_identity_tamper locator_cohort_tamper locator_tag_tamper
        locator_packet_misplacement cross_page_locator_swap truncated_packet_file truncated_locator_file
    ]
    assert (($r.rows | length) == 16 and ($r.controls | length) == 160)
    assert ($r.verification.rejected_controls == 160 and $r.verification.exact_source_equality)
    assert ($r.verification.pages_read == 16384 and $r.verification.packets_read == ($r.rows | get reads | math sum))
    $r.rows | enumerate | each {|e|
        let row = $e.item
        assert ($row.mode == ($modes | get ($e.index mod 4)) and $row.shape == ($spec.shapes | get ($e.index // 4)))
        assert ($row.pages == 1024 and $row.verified_pages == 1024 and $row.packets in 1..1024)
        assert ($row.stored_bytes == 4160 * $row.packets + 16384)
        assert ($row.used_bytes + $row.tail_waste_bytes == $row.packets * 4096)
        assert ($row.guard_bytes == 64 * $row.packets and $row.locator_bytes == 16384)
        assert ($row.read_bytes_with_lookup == 4160 * $row.reads + 16384)
        assert ($row.read_bytes_separate_guard == 8256 * $row.reads + 16384)
        let tests = $r.controls | where {|t| $t.shape == $row.shape and $t.mode == $row.mode and $t.rejected}
        assert (($tests | get control) == $names)
        if $row.mode != "Group4" {assert ($row.reads == 1024)}
        if $row.mode in [Raw Single] {assert ($row.packets == 1024)}
        if $row.mode == "Packed" {
            let counts = 0..3 | each {|i| bins $row.lengths $i}
            let single = $r.rows | get ($e.index - 1)
            assert ($single.lengths == $row.lengths and ($row.lengths | length) == 1024)
            assert ($row.cohort_packets == $counts and ($counts | math sum) == $row.packets)
            assert (($row.lengths | math sum) == $row.used_bytes)
        }
        if $row.mode == "Group4" {
            let spans = $row.block_lengths | each {|k| ($k + 4095) // 4096}
            assert (($spans | length) == 256 and $row.block_packets == $spans)
            assert ($row.packets == ($spans | math sum) and $row.reads == $row.packets * 4)
            assert ($row.used_bytes == ($row.block_lengths | math sum))
        }
        let root = $folder | path join ($row.shape | str lowercase) ($row.mode | str lowercase)
        validate ($root | path join pages.bin) ($row.packets * 4160) $row.pages_file_sha256
        validate ($root | path join locators.bin) 16384 $row.locators_file_sha256
        $row | select shape mode pages packets used_bytes tail_waste_bytes reads stored_bytes
    }
}
