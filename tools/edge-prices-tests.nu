#!/usr/bin/env nu
# Usage: nu tools/edge-prices-tests.nu DATA
use std assert
use ./edge-prices.nu [prices]

const ORIGINAL = "49dd906c8a1ded57429550eedd8a85f62001edbb1962cbc2f64032914721c7b2"

def main [data:path] {
    let a = (prices $data)
    assert $a.ok
    assert ($a.prior.ok and $a.prior.rows == 40)
    assert ($a.edge.rows == 5760 and $a.edge.cases == 48 and $a.edge.masks == 7)
    assert ($a.edge.packs == 60 and $a.edge.failures == 0)
    assert (($a.edge.checks | values | all {|v| $v}))
    assert ($a.stats_ok and $a.edge.rows_sha256 == $ORIGINAL)
    print ({schema:"qoredb-edge/prices-tests/v1" ok:true rows:$a.edge.rows
        prior_rows:$a.prior.rows digest:$a.edge.rows_sha256} | to json -r)
}
