use std assert

def mutate [doc field:string value] {
    let key = $field | split row '.' | each {|s| if $s =~ '^\d+$' {$s | into int} else {$s}} | into cell-path
    assert (($doc | get $key) != $value) $"ineffective change to ($field)"
    $doc | update $key $value | to json -r
}

def refused [args:list<string> expected:string] {
    let r = (^timeout -k 5s 180s ...$args | complete)
    assert ($r.exit_code == 1 and not ($r.stderr | str contains 'panicked')) $"wrong rejection: ($r.exit_code) ($r.stderr)"
    let text = if ($r.stdout | is-empty) {$r.stderr} else {
        let result = $r.stdout | from json
        assert ($result.ok == false)
        $result.error
    }
    assert ($text | str contains $expected) $"expected ($expected), got ($text)"
}

def chrono [data:path tmp:path bin:path] {
    let doc = open --raw ($data | path join probe.out) | from json
    let path = $tmp | path join changed.json
    let edits = [
        [name field value reason];
        [advance rows.4.lanes.0.0.starts.1 1 'piece access']
        [omission rows.4.lanes.1.2.starts [] 'piece access']
        [stamp rows.5.lanes.1.0.finish_ns 1 'before its last']
        [reduction rows.6.level_ns.1.1 0 'backwards']
        [issuance rows.4.issuer_ns 0 'before its root']
        [owner rows.5.compare_ns.0 1 'an owner compared']
        [central rows.6.joined_ns 0 'issuer compared']
        [free_setup rows.5.arm_ns 0 'preparation stamps']
        [binding rows.7.bind_ns.1 910000000 'binding stamp']
        [free_resident rows.4.resident_prepare_ns 0 'preparation stamps']
        [reserve rows.6.local_debit_ns 0 'debit']
        [projection rows.5.roots.2.count 0 'root']
        [warmup rows.4.warmup true 'warmup']
        [scope qualification_evidence true 'qualification']
    ]
    $edits | each {|c|
        mutate $doc $c.field $c.value | save --raw -f $path
        refused [($bin | path join ingress-probe) verify $path] $c.reason
        $c.name
    }
}

def restart [data:path tmp:path exe:path] {
    let source = $data | path join recovery cases case-028
    let archive = $tmp | path join original
    mkdir $archive
    cp -r ($source | path join C) $archive
    let target = $archive | path join C target
    for file in [cleanup.json accept2.json rebind2.json] {rm ($target | path join $file)}
    mv ($target | path join retired_pin.json) ($target | path join pin.json)
    mkdir ($archive | path join vD)
    let baseline = $tmp | path join reference
    cp -r $archive $baseline
    let ok = (^timeout -k 5s 180s $exe recover $baseline 2 | complete)
    assert ($ok.exit_code == 0) $ok.stderr
    assert (($ok.stdout | from json) == (open ($source | path join recovery2.json)))
    let cases = [
        [name file field value reason];
        [revoke case.json authorized_actors [1] 'grant differs']
        [stale case.json current_epoch 6 'grant differs']
        [private protected.json authorized true 'protected prior evidence']
        [wrong_receipt prior_reply.json root_sha256 'foreign' 'prior reply']
        [old_order target/accept.json order 1 'surviving acceptance']
        [hidden_accept protected.json target.accepted false 'protected prior evidence']
        [changed_retry target/accept.json activation.retry 'other' 'surviving acceptance']
        [pin_index target/pin.json index_sha256 'wrong' 'wrong projection']
        [pin_version target/pin.json generation 20 'changed_generation']
        [wrong_owner target/accept.json owner 1 'surviving acceptance']
        [reply target/reply.json answer.count 0 'reachable reply changed']
        [body target/frame.json body_sha256 'wrong' 'disagrees with its bytes']
        [early protected.json target.accept_sha256 'wrong' 'protected frame commitments']
        [lost target/packets/02.bin '-' null 'packet count']
    ]
    $cases | each {|c|
        let scratch = $tmp | path join $c.name
        cp -r $archive $scratch
        let input = $scratch | path join C $c.file
        if $c.field == '-' {rm $input} else {
            mutate (open $input) $c.field $c.value | save --raw -f $input
        }
        refused [$exe recover $scratch 2] $c.reason
        assert (not ($scratch | path join recovery2.json | path exists))
        assert (not ($scratch | path join vD target accept2.json | path exists))
        $c.name
    }
}

def disk [data:path tmp:path exe:path] {
    let scratch = $tmp | path join study
    cp -r ($data | path join recovery) $scratch
    let cases = [
        [name file field value reason];
        [counts report.json counts.syncs 0 'reconstructed matrix']
        [row report.json rows.0.work.bytes 0 'work changed']
        [pair report.json comparisons.1.one_both_answer_identical false 'reconstructed matrix']
        [phase cases/case-000/transcript.json phase.observed 'other' 'transcript or work changed']
        [quorum cases/case-004/vD/target/accept2.json owner 0 'case files changed']
        [original retired/case-008/issuer/target_reply.json generation 33 'retired files changed']
        [posting cases/case-007/C/target/packets/00.bin '-' null 'case files changed']
    ]
    let trials = $cases | each {|c|
        let path = $scratch | path join $c.file
        let bytes = open --raw $path
        if $c.field == '-' {0x[00] | save --raw -f $path} else {
            mutate ($bytes | from json) $c.field $c.value | save --raw -f $path
        }
        refused [$exe verify $scratch] $c.reason
        $bytes | save --raw -f $path
        $c.name
    }
    let clean = (^timeout -k 5s 180s $exe verify $scratch | complete)
    assert ($clean.exit_code == 0 and ($clean.stdout | from json).ok)
    refused [$exe $scratch] 'refusing to reuse'
    $trials | append fresh
}

export def challenges [data:path tmp:path bin:path] {
    assert (not ($tmp | path exists)) 'fresh scratch required'
    mkdir $tmp
    let exe = $bin | path join ingress-recovery
    let cpu = chrono $data $tmp $bin
    let takeover = restart $data $tmp $exe
    let history = disk $data $tmp $exe
    {cpu:$cpu takeover:$takeover history:$history}
}
