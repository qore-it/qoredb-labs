#!/usr/bin/env nu
use std assert
use ingress-model-controls.nu model-controls
use ingress-checks.nu challenges

def main [data:path tmp:path --bins:path = 'target/release'] {
    let dir = $data | path expand
    let bin = $bins | path expand
    let other = challenges $dir $tmp $bin
    let checks = model-controls $dir $bin
    assert (($checks | length) > 0 and ($checks | uniq | length) == ($checks | length))
    let count = ($checks | length) + ($other.cpu | length) + ($other.history | length) + ($other.takeover | length)
    $other | merge {model:$checks count:$count} | to json -r
}
