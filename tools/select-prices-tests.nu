#!/usr/bin/env nu
use std assert
use ./select-prices.nu [prices]
use ./select-prices-model.nu [cd nm ilog2 popcount]
use ./select-prices-physical.nu [entry-shape segments-of cells-of pack-files regular-clock switches]

const ROWS_SHA = "d9b84ab9a2a0a9d8ed7a23032263ab287f9d5bf4f6e2ccf5f6c3d39a6721ec8a"

def mutate [data:path scratch:path index:int edit:closure] {
    let dir = $scratch | path join ($index | into string)
    mkdir $dir
    for name in [profile.frozen.json protocol.frozen.md cost.frozen.md physical.out
        canopy-price.out edge.json mix.json ledger.ndjson schedule.out canopy.out canopy cost.out verify.out] {
        ^ln -s ($data | path join $name) ($dir | path join $name)
    }
    let price = (open --raw ($data | path join 'price.out') | from json)
    let rows = ($price.rows | enumerate | each {|e|
        if $e.index == $index { do $edit $e.item } else { $e.item } })
    $price | update rows $rows | to json -r | save ($dir | path join 'price.out')
    $dir
}
def settles [dir: path] { try { (prices $dir) } catch { null } }

def main [source:path scratch:path] {
    let data = $source | path expand
    assert (not ($scratch | path exists)) 'fresh scratch required'
    mkdir $scratch
    let r = (prices $data)
    assert $r.ok
    assert ($r.qualification_evidence == false)
    assert ($r.bindings | reject hashes | values | all {|v| $v })
    assert ($r.checks | values | all {|v| $v })
    assert $r.physical.rows
    assert $r.physical.files
    assert $r.physical.blocked
    assert $r.physical.formula
    assert $r.prior.rows
    assert $r.prior.fields
    assert $r.select.rows
    assert $r.select.distinct
    assert $r.select.fields
    assert ($r.select.thresholds == [0 10_000 50_000 100_000 250_000 1_000_000])
    assert ($r.select.resident_gb == [8 32 128 512 2_048])
    assert (($r.select.pass_totals | length) == 6)
    assert ($r.prior.cases == 48)
    assert ($r.select.cases == 48)
    assert $r.frontier.ok

    let here = ($env.FILE_PWD | path join '..' 'docs' 'research')
    let pairs = [
        {doc: "select-plan.json", copy: "profile.frozen.json"}
        {doc: "select-protocol.md", copy: "protocol.frozen.md"}
        {doc: "select-cost.md", copy: "cost.frozen.md"}
    ]
    for pair in $pairs {
        assert ((open --raw ($here | path join $pair.doc) | hash sha256)
            == (open --raw ($data | path join $pair.copy) | hash sha256))
    }

    assert ((cells-of [3 6 9] [30 33 36] | length) == 7)
    assert ((segments-of [3 6 9] [30 33 36] | length) == 2)
    assert ((segments-of (1..9 | each {|p| 3 * $p }) (10..18 | each {|p| 3 * $p }) | length) == 2)
    assert ((switches Clock 0 0 | length) == 2)
    assert (((entry-shape Clock Log | get sizes) | first) == 128)
    assert (((entry-shape Corrections Log | get sizes) | first) == 288)
    assert ((pack-files Clock Log | get index) == 4096)
    assert (((pack-files Clock Flat | get sizes) | uniq) == [1760])
    assert ((pack-files Clock Flat | get occupancy) == [2 2 2 2 2 2 2 2])
    assert ((pack-files Clock Formula | get index) == 0)
    assert (((regular-clock) | length) == 0)
    assert ((cd 471859200 4160) == 113428)
    assert ((nm 4708 512) == 5120)
    assert ((ilog2 34722222) == 25)
    assert ((popcount 5523327942655) > 0)

    let bad_read = (settles (mutate $data $scratch 0 {|row| $row | update case190 ($row.case190 | update read ($row.case190.read + 1)) }))
    assert (($bad_read | is-empty) == false)
    assert ($bad_read.ok == false)
    assert (($bad_read.checks | get select) == false)
    assert (($bad_read.checks | get prior) == true)
    assert (($bad_read.checks | get bindings) == true)
    let bad_cap = (settles (mutate $data $scratch 7 {|row| $row | update ceilings ($row.ceilings | update 0 999_999) }))
    assert (($bad_cap | is-empty) == false)
    assert (($bad_cap.checks | get select) == false)
    let bad_mask = (settles (mutate $data $scratch 613 {|row| $row | update fixed ($row.fixed | update 2 0) }))
    assert (($bad_mask | is-empty) == false)
    assert (($bad_mask.checks | get select) == false)
    assert ($r.select.rows_sha256 == $ROWS_SHA)

    print ({schema: "qoredb-select/prices-tests/v1", ok: true mutations:3
        rows: $r.select.rows, prior_rows: $r.prior.rows
        pass_totals: $r.select.pass_totals, complete: $r.select.complete
        case190: $r.select.case190, rows_sha256: $r.select.rows_sha256} | to json -r)
}
