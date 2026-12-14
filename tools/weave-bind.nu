use std assert

export def sha [d:path file:string] {open --raw ($d | path join $file) | hash sha256}
export def stage [d:path name:string] {open --raw ($d | path join $"($name).out") | from json}

export def bind [data:path] {
    let root = sha $data lines.sha256
    assert ($root == 'cb94d897365e6216f8300b9bc83c7f7aca7a51ff3179d0b0bd72917dd212d453')
    for list in [lines.sha256 diagnostic.sha256 frozen.sha256] {
        let entries = open --raw ($data | path join $list) | lines | parse '{digest}  {file}'
        for row in $entries {assert ((sha $data $row.file) == $row.digest) $"changed ($row.file)"}
    }
    let digests = [[name source file];[plan plan.json weave.json] [protocol protocol.md protocol.md]
        [cost cost.md cost.md] [choice choice.md choice.md] [lines lines.md lines.md]] | each {|v|
        let hash = sha $data $v.file
        assert ($hash == (sha docs/research $"weave-($v.source)"))
        {name:$v.name value:$hash}
    } | transpose -ird
    let spec = open docs/research/weave-plan.json
    let ticket = open ($data | path join admission.nuon)
    let archive = stage $data first-25
    let sources = open ($data | path join prior-art.nuon)
    assert ($ticket.verified and $ticket.files == 648 and $ticket.budget == 1125 and $ticket.slack == 274100)
    assert (($archive | length) == 25 and $ticket.observation == $archive.24.run_id)
    assert ($archive.24.note == (open docs/research/select-024.json))
    assert ($spec.select_sha256 == (sha $data select.json) and $spec.select_sha256 == $archive.24.note.evidence_sha256)
    assert ($spec.price_sha256 == (sha $data compact-price.out) and $spec.schedule_sha256 == (sha $data schedule.out))
    assert (($sources.sources.url | uniq | length) == 8)
    let original = open ($data | path join select.json)
    assert ($original.roots.compact-price == $spec.price_sha256)
    assert ($original.roots.compact == (sha $data compact.out))
    assert ($original.roots.audit-compact == (sha $data audit-compact.out))
    {root:$root plan:$spec sha:$digests previous:$archive.24.run_id
        predecessor_archive:$ticket.bundle sources:($sources.sources | length)}
}

export def require [v:record digests:record kind:string] {
    assert ($v.schema == $"qoredb-weave/($kind)/v1" and $v.qualification_evidence == false)
    assert ($v.plan_sha256 == $digests.plan and $v.protocol_sha256 == $digests.protocol and $v.cost_sha256 == $digests.cost)
}
