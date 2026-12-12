# CLI observation helpers for tools/import-rehearsal.nu. Every command returns
# raw stdout/stderr/exit and elapsed wall time; no whole-corpus accumulation.

use ./import-rehearsal-lib.nu *

export const CLAIM = "disposable synthetic or operator-approved-style rehearsal only; not a multi-PB capacity, retention, durability, production-SLO or device-I/O qualification"

export def refuse [class: string, message: string] {
    {command: "import-rehearsal", verdict: "refused", error: {class: $class, message: $message}, claim: $CLAIM} | to json --raw | print
    exit 1
}

export def require [condition: bool, class: string, message: string] {
    if not $condition { refuse $class $message }
}

export def json-or-null [text: string] {
    let raw = ($text | str trim)
    if $raw == "null" { null } else { $raw | from json }
}

export def parse-json [text: string, class: string, message: string] {
    try { $text | from json } catch {|e| refuse $class $message}
}

export def qcli [bin: path, args: list<any>] {
    let started = (date now)
    let outcome = (run-external $bin ...$args | complete)
    {
        exit: $outcome.exit_code
        stdout: $outcome.stdout
        stderr: $outcome.stderr
        ms: ((((date now) - $started) | into int) / 1000000)
    }
}

export def stat-file [path: path] {
    let raw = (^stat -c '%s %b %a' $path)
    let parts = ($raw | str trim | split row ' ')
    {size: ($parts.0 | into int), allocated: (($parts.1 | into int) * 512), mode: ($parts.2 | into int)}
}

export def point-observed [bin: path, store: string, entity: string, selector: string] {
    let result = (qcli $bin ["point" $store $entity "--selector" $selector])
    require ($result.exit == 0) "read_failed" $"point ($entity) ($selector) exited ($result.exit)"
    let value = (json-or-null $result.stdout)
    if $value == null { {found: false, version: null} } else { {found: true, version: $value} }
}

export def read-envelope [bin: path, base: list<any>] {
    mut items = []
    mut after: any = null
    mut pages = 0
    mut done = false
    while not $done {
        let args = if $after == null {
            ($base | append "--envelope")
        } else {
            ($base | append $"--after=($after)" | append "--envelope")
        }
        let result = (qcli $bin $args)
        require ($result.exit == 0) "read_failed" $"($base.0) exited ($result.exit)"
        let page = (parse-json $result.stdout "read_failed" $"($base.0) returned invalid JSON")
        $items = ($items | append $page.items)
        $pages = $pages + 1
        $after = $page.next
        if $after == null { $done = true }
        require ($pages <= 4096) "read_runaway" "page loop exceeded 4096 pages"
    }
    {items: $items, pages: $pages}
}

export def read-audit [bin: path, store: string, rows: int = 256] {
    mut totals = {transactions: 0, events: 0, logical_payload_bytes: 0, pages: 0, cut: 0}
    mut after: any = null
    mut done = false
    while not $done {
        let args = if $after == null {
            ["audit" $store "--rows" ($rows | into string)]
        } else {
            ["audit" $store $"--after=($after)" "--rows" ($rows | into string)]
        }
        let result = (qcli $bin $args)
        require ($result.exit == 0) "read_failed" $"audit exited ($result.exit)"
        let page = (parse-json $result.stdout "read_failed" "audit returned invalid JSON")
        $totals = {
            transactions: ($totals.transactions + $page.transactions)
            events: ($totals.events + $page.events)
            logical_payload_bytes: ($totals.logical_payload_bytes + $page.logical_payload_bytes)
            pages: ($totals.pages + 1)
            cut: $page.cut.sequence
        }
        $after = $page.next
        if $after == null { $done = true }
        require ($totals.pages <= 4096) "read_runaway" "audit loop exceeded 4096 pages"
    }
    $totals
}

export def read-points [bin: path, store: string, entities: list<string>] {
    let latest = ($entities | reduce --fold {} {|entity, acc|
        $acc | upsert $entity (point-observed $bin $store $entity "latest")
    })
    let oldest = ($entities | reduce --fold {} {|entity, acc|
        $acc | upsert $entity (point-observed $bin $store $entity "oldest")
    })
    {latest: $latest, oldest: $oldest}
}

export def event-time-samples [bin: path, store: string, inventory: record] {
    let entities = ($inventory.entities | columns | sort)
    let pairs = ($entities | reduce --fold [] {|entity, acc|
        let times = ($inventory.entities | get -o $entity | where {|v| $v.event_time != null} | get event_time | uniq | sort)
        if ($times | is-empty) {
            $acc
        } else {
            let low = ($times | first)
            let high = ($times | last)
            let middle = ($times | get (($times | length) // 2))
            $acc | append {entity: $entity, time: $low} | append {entity: $entity, time: $high} | append {entity: $entity, time: $middle}
        }
    })
    let below = ($pairs | where time > 0 | first)
    let probes = if $below == null { $pairs } else { $pairs | append {entity: $below.entity, time: ($below.time - 1)} }
    $probes | uniq | each {|probe|
        {entity: $probe.entity, time: $probe.time, actual: (point-observed $bin $store $probe.entity $"event-time:($probe.time)")}
    }
}

export def observed-state [bin: path, store: string, inventory: record] {
    let status = (parse-json (qcli $bin ["status" $store]).stdout "read_failed" "status returned invalid JSON")
    let feed = (read-envelope $bin ["feed" $store "--rows" "256"])
    let audit = (read-audit $bin $store)
    let entities = ($inventory.entities | columns | sort)
    let history = ($entities | reduce --fold {} {|entity, acc|
        let page = (read-envelope $bin ["history" $store $entity "--rows" "256"])
        $acc | upsert $entity $page.items
    })
    let points = (read-points $bin $store $entities)
    let range = (read-envelope $bin ["range" $store "--rows" "256"])
    let samples = (event-time-samples $bin $store $inventory)
    {
        status: $status
        feed: $feed.items
        feed_pages: $feed.pages
        audit: $audit
        history: $history
        latest: $points.latest
        oldest: $points.oldest
        range: $range.items
        event_time: $samples
    }
}

export def expected-check [name: string, ok: bool, detail: string] {
    check $name $ok $detail
}

# Atomically reserve a fresh private work directory (mkdir create-new semantics).
export def reserve-private-dir [path: path] {
    if ($path | path exists) {
        return {ok: false, class: "work_present", detail: $"work area already exists: ($path)"}
    }
    let made = (^mkdir -m 0700 $path | complete)
    if $made.exit_code == 0 {
        {ok: true, class: null, detail: null}
    } else {
        let detail = ($made.stderr | str trim)
        let class = (if ($detail | str contains "File exists") { "work_present" } else { "work_unavailable" })
        {ok: false, class: $class, detail: $detail}
    }
}

export def negative-import [qoredb: path, manifest: path, store: path, cursor: path, label: string] {
    let init = (qcli $qoredb ["init" $store "--cache-bytes" "1048576"])
    require ($init.exit == 0) "guard_setup" $"($label) init failed"
    let run = (qcli $qoredb ["import" $store $manifest $cursor "--start"])
    let refused = (try {
        let parsed = ($run.stdout | from json)
        {exit: $run.exit, verdict: $parsed.verdict, class: ($parsed.error | get -o class)}
    } catch {
        {exit: $run.exit, verdict: null, class: null}
    })
    let status = (try { json-or-null (qcli $qoredb ["status" $store]).stdout } catch { null })
    {label: $label, exit: $run.exit, verdict: $refused.verdict, class: $refused.class, head: ($status | get -o head)}
}
