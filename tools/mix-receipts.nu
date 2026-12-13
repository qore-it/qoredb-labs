use std assert

def u32 [n:int] {$n | into binary -e little | bytes at 0..<4}

# Reconstruct typed owner commitments, not their printed JSON representation.
def frame [small bulk gen] {
    let context = (bytes build 0x[6d69782d30313700] (u32 $small) (u32 $bulk) (u32 $gen))
    let large = ('.' | fill -w 100000 -c '.' | into binary)
    let hashes = (0..<($small + $bulk) | each {|id|
        let role = if $id >= $small {4} else {$id mod 4}
        let key = if $role == 4 {$id} else {2 * ($id // 4) + (if $role in [1 2] {1} else {0})}
        let bytes = match $role {3 => 0, 4 => 100000, _ => 1000}
        let labels = match $role {
            0 => 0x[0101]
            1 => 0x[0201]
            2 => 0x[0202]
            3 => 0x[0303]
            4 => 0x[0401]
        }
        let hits = 1 + (($id + $gen) mod 13)
        let posting = if $role in [0 1 4] {
            [$id $key $bytes $hits] | each {|v| $v | into binary -e little} | bytes collect
        } else {0x[]}
        let body = if $bytes != 0 {
            let marks = ('#' | fill -w $hits -c '#' | into binary)
            bytes build (u32 $id) (u32 $gen) $marks ($large | bytes at (8 + $hits)..<$bytes)
        } else {0x[]}
        bytes build $context (u32 $id) (u32 $key) (u32 $bytes) $labels $posting $body | hash sha256 -b
    })
    $hashes | bytes collect | hash sha256
}

export def check-gate [data spec digest] {
    assert ($data.schema == "qoredb-mix/gate/v1" and $data.qualification_evidence == false)
    assert ($data.plan_sha256 == $digest and $data.repeats == $spec.cpu_frames and $data.warmup == 0)
    assert (($data.mixes | length) == 3)
    for m in ($data.mixes | enumerate) {
        let c = $m.item
        assert ([$c.small $c.bulk] == ($spec.mixes | get $m.index))
        assert ($c.attempted == 750 * $c.small + 100000 * $c.bulk and $c.useful == 1000000)
        assert ($c.receipt_bytes == 66 * ($c.small + $c.bulk))
        assert ($c.rejections == [body absent-posting false-commit generation position intent duplicate-owner missing-owner-row reordered-receipt matching-wrong-seals])
        assert (($c.samples | length) == $data.repeats + 1)
        for trial in ($c.samples | enumerate) {
            let t = $trial.item
            assert ($t.generation == $trial.index and $t.content_first == (($trial.index mod 2) == 1))
            assert (($t.owners_ns | length) == 2)
            for n in [$t.issue_ns ...$t.owners_ns $t.content_ns $t.receipt_ns] {
                assert (($n | describe) == int and $n > 0)
            }
            let shared = $t.issue_ns + ($t.owners_ns | math sum)
            assert ($t.content_total_ns == $shared + $t.content_ns)
            assert ($t.receipt_total_ns == $shared + $t.receipt_ns)
            assert ($t.commitments == (frame $c.small $c.bulk $trial.index)) "content or coverage changed"
        }
    }
}
