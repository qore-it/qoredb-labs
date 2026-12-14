# Independent checks for the Select 024 install and recovery transcripts.
# The exercise rebuilds a routing table from the protected feed; this verifies
# the stored generation, the fenced gate state and the feed binding from files.
# All inputs are read-only; no path from DATA is returned.

use ./select-physical-files.nu [digest hex le]

export def sha [b: binary] { $b | hash sha256 }

export def basenames [dir: path] { ls $dir | get name | each {|p| $p | path basename } | sort }

export def install-checks [d: path, installed: record, recovery: record, magic: binary] {
    let ins = ($d | path join 'install')
    let hist = ($d | path join 'history' 'Corrections-Log')
    if $installed != $recovery { error make {msg: 'installed.out and recovery.out differ'} }
    if $installed.schema != 'qoredb-select/install/v1' or $installed.qualification_evidence != false { error make {msg: 'install header differs'} }
    if $installed.rebuild_check != 'from-protected-feed' { error make {msg: 'install rebuild premise differs'} }
    if $installed.blocked != ['partial' 'wrong_generation' 'corrupt_pending' 'unselected' 'withdrawn' 'snapshot'] { error make {msg: 'install control list differs'} }
    if $installed.current != 'Withdrawn' or $installed.backup != 'Expired' or $installed.exposures != 0 { error make {msg: 'install fence outcome differs'} }
    if $installed.signals != [9 9] { error make {msg: 'install kill signals differ'} }
    if $installed.pending_bytes != 4096 or $installed.pinned_controls != 48 { error make {msg: 'install sized constants differ'} }
    if $installed.source_index_bytes != 0 { error make {msg: 'install source carries an index'} }

    let source = (basenames ($ins | path join 'source'))
    let gen = (basenames ($ins | path join 'generation'))
    if $source != ['anchor.bin' 'feed.bin' 'records.bin'] { error make {msg: 'install source files differ'} }
    if $gen != ['anchor.bin' 'feed.bin' 'index.bin' 'records.bin' 'seal'] { error make {msg: 'install generation files differ'} }
    if ($ins | path join 'selected' | path exists) or ($ins | path join 'generation' 'pending' | path exists) { error make {msg: 'install left a pending or selected marker'} }

    let pin = $installed.anchor
    let authority = (sha (open --raw ($ins | path join 'source' 'anchor.bin')))
    if $authority != $pin or (sha (open --raw ($hist | path join 'anchor.bin'))) != $pin { error make {msg: 'install pin differs from the committed anchor'} }
    if (sha (open --raw ($ins | path join 'generation' 'anchor.bin'))) != $pin { error make {msg: 'generation anchor differs'} }
    if (sha (open --raw ($ins | path join 'generation' 'seal') | into binary)) != (sha ($pin | into binary)) { error make {msg: 'generation seal differs from the pin'} }
    for name in ['anchor.bin' 'feed.bin' 'records.bin'] {
        let a = (sha (open --raw ($ins | path join 'source' $name)))
        let b = (sha (open --raw ($ins | path join 'generation' $name)))
        let c = (sha (open --raw ($hist | path join $name)))
        if $a != $b or $b != $c { error make {msg: $"installed ($name) differs from its protected source"} }
    }
    let gen_index = (open --raw ($ins | path join 'generation' 'index.bin'))
    if (sha $gen_index) != $installed.map_sha256 or ($gen_index | bytes length) != $installed.map_bytes { error make {msg: 'generation map does not match the transcript'} }
    if (sha $gen_index) != (sha (open --raw ($hist | path join 'index.bin'))) { error make {msg: 'reconstructed map differs from the committed layout'} }
    if ($installed.map_bytes // 4096) + 5 > 80 { error make {msg: 'map does not fit one auxiliary stripe'} }

    let feed = (open --raw ($ins | path join 'generation' 'feed.bin'))
    if ($feed | bytes length) != 20480 { error make {msg: 'install feed size differs'} }
    mut used = 0
    for i in 0..639 {
        let word = ($feed | bytes at ($i * 32)..<($i * 32 + 32) | encode hex | str replace -a '0' '')
        if ($word | str length) > 0 {
            if $i >= 576 { error make {msg: 'install feed padding is not zero'} }
            let key = (le $feed ($i * 32) 4)
            if $key != ($i mod 16) + 1 { error make {msg: 'install feed keys are not ascending groups'} }
            $used += 1
        }
    }
    if $used != 576 { error make {msg: 'install feed fact count differs'} }
    let positions = ($used // 16)
    if $positions != $installed.feed_positions or $installed.feed_bytes != $used * 32 { error make {msg: 'install feed position count differs'} }
    if (sha (open --raw ($ins | path join 'generation' 'records.bin'))) != (sha (open --raw ($hist | path join 'records.bin'))) { error make {msg: 'installed records differ'} }
    if (open --raw ($ins | path join 'generation' 'records.bin') | bytes length) != $installed.record_bytes { error make {msg: 'install record bytes differ'} }

    let anchor = (open --raw ($ins | path join 'generation' 'anchor.bin'))
    if ($anchor | bytes length) != 640 { error make {msg: 'install anchor size differs'} }
    if (hex ($anchor | bytes at 0..<8)) != '53454c4543543234' { error make {msg: 'install anchor magic differs'} }
    if (le $anchor 8 8) != 4 or (le $anchor 24 8) != 7 { error make {msg: 'install anchor context differs'} }
    let ident = (digest $magic 'temporal-policy' [('Corrections' | into binary) ('Log' | into binary) (4 | into binary) $feed])
    if (hex ($anchor | bytes at 64..<96)) != $ident { error make {msg: 'install anchor identity differs from the feed'} }
    let bound = (digest $magic 'temporal-coverage' [($anchor | bytes at 0..<96) ($anchor | bytes at 128..<640)])
    if (hex ($anchor | bytes at 96..<128)) != $bound { error make {msg: 'install anchor bound differs'} }

    let now = (open --raw ($ins | path join 'current') | from json)
    let snap = (open --raw ($ins | path join 'snapshot') | from json)
    if $now.pin != $pin or $snap.pin != $pin { error make {msg: 'install fence pins differ'} }
    let gate = {|state, minimum| if $state.pin != $pin or $state.epoch < $minimum { 'Expired' } else if $state.granted != true { 'Withdrawn' } else if not (($ins | path join 'generation' 'seal' | path exists)) { 'Partial' } else if not (($ins | path join 'selected' | path exists)) { 'Unselected' } else { 'Ready' }}
    let current_state = (do $gate $now 5)
    let snapshot_state = (do $gate $snap 5)
    if $current_state != 'Withdrawn' or $snapshot_state != 'Expired' { error make {msg: 'install gate states differ'} }
    if $now.epoch != 5 or $now.granted != false or $snap.epoch != 4 { error make {msg: 'install fence records differ'} }
    {
        pin: $pin,
        map_bytes: $installed.map_bytes,
        feed_positions: $positions,
        record_bytes: $installed.record_bytes,
        sealed: (($gen | length) == 5),
        source_files: ($source | length),
        current: $current_state,
        snapshot: $snapshot_state,
        identity: $ident
    }
}
