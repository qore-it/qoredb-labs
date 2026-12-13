# Independent branch/transaction model: selection, redaction and ordered decisions.
# Mirrors the slow Oracle, never the engine's index or planner.

export def fail [msg: string] {
    error make {msg: $msg}
}

export def expect [ok: bool, msg: string] {
    if not $ok { fail $msg }
}

export def hex [bytes: list] {
    let digits = ["0" "1" "2" "3" "4" "5" "6" "7" "8" "9" "a" "b" "c" "d" "e" "f"]
    $bytes | each {|b| [($digits | get ($b // 16)) ($digits | get ($b mod 16))] | str join } | str join
}

export def sha [text: string] {
    $text | hash sha256
}

export def select-tag [select: any] {
    if ($select | describe) == "string" { $select } else { $select | columns | first }
}

export def edit-text [edit: any] {
    if (not (($edit | describe) | str starts-with "record")) { return null }
    let tag = ($edit | columns | first)
    if $tag == "Put" or $tag == "Restore" { $edit | get $tag } else { null }
}

export def caps [branches: list, branch: int, through: int] {
    mut out = []
    mut b = $branch
    mut cap = $through
    loop {
        $out = ($out | append {branch: $b, cap: $cap})
        let node = ($branches | get $b)
        if $node.parent == null { break }
        $cap = ([$cap $node.base] | math min)
        $b = $node.parent
    }
    $out
}

export def visible-records [records: list, branches: list, branch: int, through: int] {
    let cs = (caps $branches $branch $through)
    $records | where {|r| $cs | any {|c| $c.branch == $r.branch and $r.position <= $c.cap}}
}

export def visible-docs [records: list, branches: list, branch: int, through: int] {
    visible-records $records $branches $branch $through | each {|r| $r.docs} | flatten
}

# Selected version for one key: latest record position, or greatest effective time then position.
export def select-doc [docs: list, key: int, select: any] {
    let kind = (select-tag $select)
    let cand = ($docs | where {|d| $d.key == $key})
    if $kind == "Latest" {
        $cand | sort-by {|d| $d.id.transaction} {|d| $d.id.ordinal} | last
    } else if $kind == "Effective" {
        let at = ($select | get Effective)
        $cand | where {|d| $d.time <= $at} | sort-by {|d| $d.time} {|d| $d.id.transaction} {|d| $d.id.ordinal} | last
    } else {
        null
    }
}

export def redact [doc: any, erase: list, deny: list] {
    if $doc == null { return null }
    if ($doc.key in $erase) {
        $doc | upsert edit "Erased"
    } else if ($doc.key in $deny) {
        $doc | upsert edit "Denied"
    } else {
        $doc
    }
}

# A point answer served at a pinned branch cut, after current policy redaction.
export def point-answer [records: list, branches: list, branch: int, through: int, key: int, select: any, erase: list, deny: list] {
    let doc = (select-doc (visible-docs $records $branches $branch $through) $key $select)
    redact $doc $erase $deny
}

# Half-open range answer (Latest), deleted versions omitted.
export def range-items [records: list, branches: list, branch: int, through: int, start: int, end: int, select: any, erase: list, deny: list] {
    let docs = (visible-docs $records $branches $branch $through)
    if $end <= $start { return [] }
    ($start..<($end) | each {|k|
        let doc = (select-doc $docs $k $select)
        if $doc == null { null } else { redact $doc $erase $deny }
    } | compact | where {|d| (not (($d.edit | describe) | str starts-with "record")) or (($d.edit | columns | first) != "Delete")})
}

# Latest allowed selected docs across visible keys, restricted to an optional range.
export def selected-docs [records: list, branches: list, branch: int, through: int, erase: list, deny: list] {
    let docs = (visible-docs $records $branches $branch $through)
    $docs | get key | uniq | each {|k|
        let doc = (select-doc $docs $k Latest)
        if $doc == null or ($k in $erase) or ($k in $deny) { null } else { $doc }
    } | compact
}

def tokens [text: string] {
    $text | split row --regex '\s+' | where {|t| $t != ""} | each {|t| $t | str lowercase}
}

export def text-match-count [records: list, branches: list, branch: int, through: int, start: int, end: int, erase: list, deny: list, text: string] {
    let terms = (tokens $text | uniq)
    selected-docs $records $branches $branch $through $erase $deny
    | where {|d| $d.key >= $start and $d.key < $end}
    | where {|d|
        let body = (edit-text $d.edit)
        if $body == null { false } else {
            let words = (tokens $body)
            $terms | all {|t| $words | any {|w| $w == $t}}
        }
    }
    | length
}

# Page count for one query: cursor steps of `limit` positions, minimum one page.
export def page-count [hits: int, limit: int] {
    if $hits <= 0 { 1 } else { ($hits + $limit - 1) // $limit }
}

export def feed-pages [through: int, limit: int] {
    if $through <= 0 { 1 } else { ($through + $limit - 1) // $limit }
}

# Feed delivery request ids visible from a branch cut (Update records only).
export def feed-ids [records: list, branches: list, branch: int, through: int] {
    visible-records $records $branches $branch $through | sort-by position | get request
}

# Select directly from the winning history before this position, without a batch overlay.
export def verdict [input: record, state: record, through: int] {
    let docs = (visible-docs $state.records $state.branches $input.base.branch $through)
    for w in $input.reads {
        expect ($w.key not-in $state.erase and $w.key not-in $state.deny) "unauthorized probe"
        let doc = (select-doc $docs $w.key $w.select)
        let selected = if $doc == null {null} else {[$doc.id $doc.time]}
        if $w.seen != $selected {return "Conflict"}
    }
    if ($docs | any {|d| $d.key in $input.unique}) {return "Exists"}
    if ($input.writes | is-empty) { "ReadOnly" } else { "Committed" }
}
