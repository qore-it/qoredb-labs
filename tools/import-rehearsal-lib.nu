# Independent, bounded inventory and reconciliation for tools/import-rehearsal.nu.
# Nothing here calls the engine or the exporter: the source NDJSON is parsed by
# this file, and expected transactions/history are derived from those records.

export const PROFILE_SCHEMA = "qoredb.import-rehearsal-profile/v1"

export def byte-len [text: string] {
    $text | into binary | length
}

export def generated-id [namespace: string, chunk_index: int, physical_line: int] {
    $"($namespace)/($chunk_index)/($physical_line)"
}

def version [sequence: int, ordinal: int, mutation: record, predecessor: any, prior_live: any] {
    {
        id: {transaction: $sequence, ordinal: $ordinal}
        entity: $mutation.entity
        event_time: ($mutation | get -o event_time)
        predecessor: $predecessor
        prior_live: $prior_live
        operation: $mutation.operation
    }
}

# Build the pinned logical source inventory from chunk texts supplied by the caller.
# `chunks` is [{index, file, text}] in manifest order. The caller bounds total
# text (64 MiB rehearsal inventory limit), so this never holds a full dataset.
export def inventory [namespace: string, chunks: list<record>] {
    let state = ($chunks | reduce --fold {
        transactions: []
        entities: {}
        latest: {}
        live: {}
        logical: 0
        events: 0
        puts: 0
        deletes: 0
        restores: 0
        multi: 0
        blank: 0
        generated: 0
        explicit: 0
        physical_lines: 0
    } {|chunk, state|
        $chunk.text | lines | reduce --fold {state: $state, physical: 0} {|line, acc|
            let physical = $acc.physical + 1
            if (($line | str trim) == "") {
                {state: ($acc.state | update blank {|s| $s.blank + 1}), physical: $physical}
            } else {
                let row = ($line | from json)
                let sequence = ($acc.state.transactions | length) + 1
                let explicit = ($row | get -o request_id)
                let generated = ($explicit == null)
                let request_id = (if $generated {
                    generated-id $namespace $chunk.index $physical
                } else {
                    $explicit
                })
                let mutations = $row.mutations
                let built = ($mutations | reduce --fold {state: $acc.state, versions: []} {|mutation, b|
                    let ordinal = ($b.versions | length)
                    let entity = $mutation.entity
                    let kind = $mutation.operation.kind
                    let predecessor = ($b.state.latest | get -o $entity)
                    let prior_live = (if $kind == "delete" {
                        $b.state.latest | get -o $entity | if $in == null { null } else { $b.state.live | get -o $entity }
                    } else {
                        null
                    })
                    let payload = (if $kind in ["put" "restore"] {
                        byte-len ($mutation.operation | get -o payload | default "")
                    } else {
                        0
                    })
                    let id = {transaction: $sequence, ordinal: $ordinal}
                    let record = (version $sequence $ordinal $mutation $predecessor $prior_live)
                    let history = (($b.state.entities | get -o $entity | default []) | append $record)
                    {
                        state: ($b.state
                            | update logical {|r| $r.logical + $payload}
                            | update events {|r| $r.events + 1}
                            | update puts {|r| if $kind == "put" { $r.puts + 1 } else { $r.puts }}
                            | update deletes {|r| if $kind == "delete" { $r.deletes + 1 } else { $r.deletes }}
                            | update restores {|r| if $kind == "restore" { $r.restores + 1 } else { $r.restores }}
                            | update latest {|r| $r.latest | upsert $entity $id}
                            | update live {|r| if $kind == "delete" { $r.live } else { $r.live | upsert $entity $id }}
                            | update entities {|r| $r.entities | upsert $entity $history}
                        )
                        versions: ($b.versions | append $record)
                    }
                })
                {
                    state: ($built.state | update transactions {|r| $r.transactions | append {
                        sequence: $sequence
                        request_id: $request_id
                        generated: $generated
                        events: $built.versions
                    }})
                    physical: $physical
                }
            }
        } | get state
    })
    let entities = $state.entities
    let latest = ($entities | columns | reduce --fold {} {|entity, acc|
        $acc | upsert $entity ($entities | get -o $entity | last)
    })
    let live = ($latest | columns | where {|entity|
        ($latest | get -o $entity).operation.kind != "delete"
    } | each {|entity| $latest | get -o $entity} | sort-by entity)
    {
        transactions: $state.transactions
        entities: $entities
        latest: $latest
        live: $live
        counts: {
            transactions: ($state.transactions | length)
            events: $state.events
            entities: ($entities | columns | length)
            puts: $state.puts
            deletes: $state.deletes
            restores: $state.restores
            multi_mutation_transactions: ($state.transactions | where {|t| ($t.events | length) > 1} | length)
            blank_lines: $state.blank
            generated_ids: ($state.transactions | where generated | length)
            explicit_ids: ($state.transactions | where {|t| not $t.generated} | length)
            physical_lines: ($chunks | each {|c| $c.text | lines | length} | math sum)
        }
        bytes: {logical_payload: $state.logical}
    }
}

def canonical-id [id: any] {
    if $id == null { null } else { {transaction: $id.transaction, ordinal: $id.ordinal} }
}

def canonical-operation [operation: record] {
    if $operation.kind == "delete" {
        {kind: "delete", reason: $operation.reason}
    } else {
        {kind: $operation.kind, payload: $operation.payload}
    }
}

export def canonical-transaction [transaction: record] {
    {
        sequence: $transaction.sequence
        request_id: $transaction.request_id
        events: ($transaction.events | each {|v| {
            id: (canonical-id $v.id)
            entity: $v.entity
            event_time: ($v | get -o event_time)
            predecessor: (canonical-id ($v | get -o predecessor))
            prior_live: (canonical-id ($v | get -o prior_live))
            operation: (canonical-operation $v.operation)
        }})
    }
}

export def canonical-digest [transactions: list] {
    $transactions | to json --raw | hash sha256
}

export def check [name: string, ok: bool, detail: string] {
    {name: $name, ok: $ok, detail: $detail}
}

export def all-ok [checks: list] {
    ($checks | all {|c| $c.ok})
}

# Engine `event-time:T` returns the greatest (event_time, sequence, ordinal) at or
# before T, including tombstones. Derived here from the pinned versions only.
export def event-time-expected [versions: list, time: int] {
    let eligible = ($versions | where {|v| $v.event_time != null and $v.event_time <= $time})
    if ($eligible | is-empty) { return null }
    $eligible | sort-by {|v| [($v.event_time) ($v.id.transaction) ($v.id.ordinal)]} | last
}

def compare-entity [checks: list, entity: string, expected: record, observed: record] {
    let expected_versions = ($expected.entities | get -o $entity)
    let actual_versions = ($observed.history | get -o $entity | default [])
    let latest_expected = ($expected_versions | last)
    let oldest_expected = ($expected_versions | first)
    let latest_actual = ($observed.latest | get -o $entity | default {found: false, version: null})
    let oldest_actual = ($observed.oldest | get -o $entity | default {found: false, version: null})
    $checks
    | append (check $"history:($entity)" ($actual_versions == $expected_versions) $"versions expected ($expected_versions | length), observed ($actual_versions | length)")
    | append (check $"latest:($entity)" (($latest_actual.found == true) and ($latest_actual.version == $latest_expected)) "latest endpoint")
    | append (check $"oldest:($entity)" (($oldest_actual.found == true) and ($oldest_actual.version == $oldest_expected)) "oldest endpoint")
}

# `observed` is assembled by the rehearsal: status, import summaries, feed pages,
# audit totals, per-entity history/latest/oldest, range and event-time samples.
export def reconcile [expected: record, observed: record] {
    let actual = ($observed.feed | each {|t| canonical-transaction $t})
    let expected_transactions = ($expected.transactions | each {|t| canonical-transaction $t})
    let expected_ids = ($expected_transactions | get request_id)
    let actual_ids = ($actual | get request_id)
    let expected_sequences = (1..($expected.counts.transactions) | each {|n| $n})
    let empty_entities = ($expected.entities | columns | where {|e| ($expected.entities | get -o $e | length) == 0})
    let base = [
        (check "status_head" ($observed.status.head == $expected.counts.transactions) $"expected ($expected.counts.transactions), observed ($observed.status.head)")
        (check "status_events" ($observed.status.events == $expected.counts.events) $"expected ($expected.counts.events), observed ($observed.status.events)")
        (check "status_logical_payload" ($observed.status.logical_payload_bytes == $expected.bytes.logical_payload) $"expected ($expected.bytes.logical_payload), observed ($observed.status.logical_payload_bytes)")
        (check "status_frame_bytes_nonzero" ($observed.status.stored_frame_bytes > 0) $"observed ($observed.status.stored_frame_bytes)")
        (check "feed_count" (($actual | length) == $expected.counts.transactions) $"expected ($expected.counts.transactions), observed ($actual | length)")
        (check "feed_sequences" (($actual | get sequence) == $expected_sequences) "contiguous sequence 1..N")
        (check "feed_request_ids" ($actual_ids == $expected_ids) "stable request IDs in manifest order")
        (check "feed_unique_request_ids" (($actual_ids | uniq | length) == ($actual_ids | length)) "no duplicate request IDs")
        (check "feed_content" ($actual == $expected_transactions) "transactions, events, predecessors and prior-live values")
        (check "audit_totals" (($observed.audit.transactions == $expected.counts.transactions) and ($observed.audit.events == $expected.counts.events) and ($observed.audit.logical_payload_bytes == $expected.bytes.logical_payload)) $"transactions ($observed.audit.transactions), events ($observed.audit.events), payload ($observed.audit.logical_payload_bytes)")
        (check "audit_cut" (($observed.audit.cut == $expected.counts.transactions) and ($observed.audit.pages >= 1)) $"cut ($observed.audit.cut), pages ($observed.audit.pages)")
        (check "history_entities" (($observed.history | columns | sort) == ($expected.entities | columns | sort)) "same entity set")
        (check "history_no_empty_entities" (($empty_entities | length) == 0) "no entity has zero versions")
        (check "delete_shape" (($expected.counts.deletes > 0) and (($expected.transactions | each {|t| $t.events} | flatten | where {|v| $v.operation.kind == "delete"} | all {|v| $v.prior_live != null}))) "every tombstone names prior live content")
        (check "multi_mutation_shape" (($expected.counts.multi_mutation_transactions > 0) and (($expected.transactions | any {|t| ($t.events | length) > 1}))) "multi-mutation transaction present")
        (check "intra_history_shape" (($expected.entities | columns | where {|e| ($expected.entities | get -o $e | length) > 1} | length) > 0) "an entity has multiple versions")
    ]
    let entity_checks = ($expected.entities | columns | sort | reduce --fold [] {|entity, acc|
        compare-entity $acc $entity $expected $observed
    })
    let event_checks = ($observed.event_time | reduce --fold [] {|sample, acc|
        let actual = ($sample.actual | default {found: false, version: null})
        let expected_version = (event-time-expected ($expected.entities | get -o $sample.entity) $sample.time)
        let ok = if $expected_version == null {
            ($actual.found == false)
        } else {
            ($actual.found == true) and ($actual.version == $expected_version)
        }
        $acc | append (check $"event_time:($sample.entity)@($sample.time)" $ok "effective-time point")
    })
    let range_expected = ($expected.live)
    let live_checks = [
        (check "range_live_keys" (($observed.range | get entity) == ($range_expected | get entity)) "live keys in key order")
        (check "range_live_versions" ($observed.range == $range_expected) "latest live versions")
    ]
    $base | append $entity_checks | append $event_checks | append $live_checks
}
