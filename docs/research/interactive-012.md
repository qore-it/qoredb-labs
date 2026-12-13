# Interactive 012 — did a concurrent change invalidate what the client saw?

**An unrelated write need not cancel a transaction.** In the test,
two clients followed a pointer to the same document, then wrote
different keys. Both committed. An empty-range check followed by an
intervening insert, by contrast, forced an abort. The same key on a
private sibling did not conflict.

The three validators agreed across **324 interactive decisions**:
156 committed writes, 48 successful read-only results and 120 aborts.
The replacement reproduced the original outcomes, including aborts,
with its donor absent. These are bounded histories consistent with
the tested real-time serial order, **not a general proof of strict
serializability** or a throughput qualification.

[Protocol](interactive-protocol.md) · [model](../../tools/interactive-model.nu)
· [client API](../../crates/engine/src/quorum/service/interactive.rs)
· [scenario](../../crates/engine/tests/interactive.rs)
· [verifier](../../tools/interactive-evidence.nu) · [decision](interactive-012.json)

## Contract of this experiment

`Leader::begin` obtains a fresh majority pin for the authenticated
actor and branch on the Complete path. The opaque `Transaction` holds
the pin, request ID, observations, range boundaries, writes and
constraints. `Leader::point` and `Leader::range` record the selected
identities and effective times, including negative observations. The
application sees the answer **before** choosing the next read. The
service never reruns that choice with a different answer.

The profile is deliberately small:

- One branch, up to 32 observed key selections, latest or effective
  time. A half-open range covers at most 16 keys. A missing key
  contributes an absence witness. A delete marker is guarded even
  when omitted from the visible range. This enumerates a bounded key
  interval, not all historical versions and not a scalable general
  predicate index. A failed read invalidates the session.
- Reads precede the final write set. At most four distinct puts of
  up to 512 bytes each. Blind puts need no prior version equality.
  `insert` instead requires the key never to have been used in the
  branch's visible history, including tombstones. The ordinary branch
  API retains its own separate update rules.
- No cross-branch transaction, user-supplied read set, arbitrary SQL,
  read-your-own-writes, ranked predicate inside a transaction or
  general constraint language. Ranked pages and streams are checked
  **after** publication. This is a trusted in-process server interface,
  not authentication or a portable client token format.

`Leader::certify` takes up to four transactions. Retain the transaction
handle to retry a lost response. A repeated ID with a different actor,
pin, read shape, observed version, constraint or write is not the same
intent. Prior receipts are returned without new positions, including
when mixed with fresh requests. A blocked actor cannot retrieve them.
Malformed or unauthorized calls are refusals, not admitted aborts.

### Why this order explains the answers

The candidate serialization order is the durable position order.
Clients in a group all began before submission. A caller starting
after a previous reply observes at least that group's closed prefix.
The final three clients are deliberately nonoverlapping. They check
the prior write, make a dependent insert and read back the interval.

The [planner](../../crates/engine/src/handoff/branches/tx/plan.rs)
authenticates each original pin and considers earlier successful
writes in the proposed order. A changed policy aborts an older
attempt. Otherwise every observed selection must still agree at
close. For an effective-time read, a correction beyond the cutoff
cannot affect it. Within the cutoff, a later effective time wins;
ties use the later recorded version. An earlier abort contributes
no write. A read-only result is also checked at close. Rejecting
transactions can be conservative; serializability does not require
maximizing the number admitted.

Each new outcome has a position and a [bound receipt](../../crates/engine/src/handoff/branches/tx/receipt.rs).
The reference to the applied decision, receipt, retry identity and
the transaction's serving changes share one catalog update. Aborts
and read-only results advance the decision stream but produce zero
business versions and no update delivery. The feed can therefore
have gaps in visible positions without omitting any committed effects.

## Sharing durability without merging transactions

Each voter rechecks the proposed verdicts independently with the
ordered validator. One ledger commit stores the complete ordered
acceptance, including the intermediate heads. A second records the
learned certificates and advances the durable frontier for the group.
The heads form a hash chain with a distinct position per attempt.
Each serving projection is still installed in order. The caller
does not get success until a majority confirms all the corresponding
receipts. A replica that fails during application must reopen.

The [voter](../../crates/engine/src/quorum/replica/interactive.rs)
can recover an entire accepted group, not just its terminal command.
Follower catch-up cannot expose the first member of a checked group
as a complete learned batch. The eight-position takeover limit counts
local replay, gaps and **every pending position**. A four-decision
group after a gap of four recovered. A gap of five plus the same
group was refused. A restored old serving catalog replayed all four
positions from the ledger. Nonvoting replacement uses command replay;
materialized image export of checked commands is refused.

## What the test tried to break

Each of Serial, Ordered and Parallel ran with zero or eight cold
decisions and with two different interruptions. One measured release
run, 12 cells. Each cell seeded the parent and forked a sibling. The
test launched overlapping clients on scoped threads; submission order
was fixed, not a race to acquire a scheduler lock.

| Requests | Observation and expected consequence |
|---|---|
| 101–104 | Key 1 supplied the second key, 2. Different writes on one branch, a sibling write and a read-only attempt all succeeded. A separate stale-base ordinary writer rejected an unrelated key. |
| 105–108 | Insert 21, invalidate an earlier empty `[20,24)` observation, refuse a duplicate insert, allow 21 on the sibling. |
| 109–112 | Two writers read both on-duty flags. Only one may switch its flag off. A later reader of the aborted writer's key still succeeds; a reader of the changed key aborts. |
| 113–116 | Correct key 5 at effective time 20. The observation at 15 survives. The observations at 20 and latest change. |
| 117–120 | Erase after an old read. Refuse its stale view and record a policy abort. A same-time correction defeats a parent read but not the inherited sibling version. |
| 121–124 | One two-route write, one phantom, a uniqueness violation and a read-only result. Lose the response for all four together. |
| 125–127 | With the original donor absent, extend the sibling and verify two strictly later clients. |

At the early interruption all three voters accepted and the decision
messages were withheld. At the late one all three applied and their
replies were dropped. The old proposer could not continue serving.
Close the voter handles, remove voter 0's directory, reopen voters
1 and 2 and elect in term 2. The early case adopted all four
decisions; the late case did not vote again. A changed retry was
refused. Rebuild a nonvoter from stored commands, switch generations,
remove donor 1, then retry the first six groups in reverse order and
reverse their request order too.

One development run caught a real bug: an earlier same-key write
on a different branch was included in the validation overlay. That
could disagree with serial application. Both the dependency edges
and the prior-write list are now branch scoped. A dedicated test
checks identical keys on siblings in every mode.

## Did faster validation change end-to-end cost?

The finite model covers 4,096 four-client words with one observed
key and one blind put per client. A whole-branch guard allowed 7,680
of 16,384 decisions versus 11,600 with exact checks. The results
differed in 3,136 words. Sharing reduced modeled probes from 16,384
to 11,200. These counts are not a forecast for a customer workload.

All three implementations share the same group vote, durability,
current-policy checks, voter revalidation and ordered application.
Serial probes each attempt separately. Ordered reuses each distinct
`(branch, key, selector)` lookup. Parallel does the same reads, then
evaluates independent decisions on separate threads in dependency
levels. It does **not** parallelize the underlying branch store.

The comparison below uses the first five uninterrupted four-client
groups in each cell. Probe counts are **per cell**. Times sum those
five groups over all four cells per mode. Close starts at submission,
not at the first interactive read.

| Mode | Planner probes | Including voters and application | Planner ms | Close ms | Planner share |
|---|---:|---:|---:|---:|---:|
| Serial | 25 | 148 | 13.561 | 1,129.307 | 1.20% |
| Ordered | 16 | 139 | 10.581 | 1,152.157 | 0.92% |
| Parallel | 16 | 139 | 14.466 | 1,139.085 | 1.27% |

The first pass saved **36%** of probes. The three voters still made
48 checks when accepting the groups and 75 when applying them. The
overall reduction was **6.1%**. These are predicate probes, not all
storage reads. Even free planning would remove at most 1.27% of
aggregate close time here. Timing differences in a single local run
are not a reliable ranking.

The five closes exchanged 91,027–93,997 B of encoded peer requests
and replies per cell, excluding client reads. From the seed through
the fifth group, including the intervening erasure, the three ledgers
grew by 46,066–46,633 stored frame bytes and the serving copies by
169,903–173,218 B. These are not device writes or latency attribution.
The learner received 30,549–37,070 encoded bytes including windows and
rechecked 31 predicates. No whole-history scan is used to revalidate
a single selection; rebuilding from an empty base still traverses
the retained command history.

All 12 release cells met the synthetic time screens. Maximum healthy
close was **70.751 ms**, takeover **56.723 ms** and exclusive switch
**35.928 ms**. The interrupted close is not counted as a healthy one.
The checks after takeover and after replacement included 2,880 points,
204 query pages and 408 feed pages, in addition to the interactive
reads. This is generated data, in-process peers and separate local
directories. No power loss, machine independence, physical erasure,
unbounded predicates or multi-PB qualification follows.

## Decision and reproduction

Keep exact ordered validation as a control. Do not optimize the
dependency scheduler on this evidence. The [campaign](../campaign.md)
asks whether serving changes can be installed without a separate
durable projection publication for every attempt.

[Hekaton concurrency control](https://www.vldb.org/pvldb/vol5/p298_per-akelarson_vldb2012.pdf)
motivates explicit scan validation. [SSN](https://arxiv.org/html/1605.04292v5)
distinguishes relevant dependencies from blanket conflicts.
[Minerva](https://arxiv.org/html/2602.21566v2) motivates the grouped
conflict control, but an interactive caller's observed value cannot
be replaced by deterministic re-execution. [CV-rules](https://arxiv.org/abs/2606.25409)
motivates checking a proposed transaction order against the reads.
Real-time precedence is an additional requirement here.

In the project environment with core dumps disabled:

```nu
let w = (^mktemp -d /tmp/opencode/qoredb-interactive.XXXXXX | str trim)
nu tools/interactive-model.nu
cargo test -p qoredb --features quorum --offline --locked --lib -- --test-threads=1 quorum::tests::interactive handoff::branches::tx::
^timeout -k 10s 1200s cargo test -p qoredb --features quorum --release --offline --locked --test interactive o> ($w | path join run.log)
nu tools/interactive-evidence.nu ($w | path join run.log) ($w | path join checked)
```

Use `--recorded` only on the archived release run. The check binds
the frozen protocol and raw case bytes. It cannot authenticate the
host or prove correctness for other schedules.
