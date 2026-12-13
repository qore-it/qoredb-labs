# Protection 011 — can repair catch independently arriving work?

Freeze before changing the engine or running the comparison. Use
generated data on one filesystem. This is a falsifier for a protection
path, not a throughput target for the product.

## Architecture admission

The [earlier experiment](live-010.md) let the next offer wait for
the learner. That cannot distinguish a fast repair from a stalled
application. Its four Replay cells installed 52 decisions, mean
12.382 ms each. Four per 125 ms allowance would occupy about 50 ms
at that mean, before control overhead or interference. That is a
plausible screen for overlap, not a capacity measurement.

[Model](../../tools/protection-model.nu) the three choices at 2 and
10 decimal PB first. Use 100 MB/s of 1,000 B decisions plus 64 B each,
four maintained histories, 30-day verification, daily relocation of
0.1% of one copy, 200 MB/s of query reads, a subscriber catching up
30 days in ten and the extra copy's ongoing input. Assume disjoint reads,
no compression, a 30 s interruption and 900 s to restore protection.
Compare 1 s vs 60 s starting lag. Price restoring the fourth reserve
after promotion separately from bringing the learner current: a bounded
450 GB unit or a whole history. Test 10 GB/s and 5 GB/s per logical PB,
20% reserve. Omit indexes, seeks, writes and contention only in this
optimistic planning screen. Do not add modeled savings to measured ones.

At 10 PB even the audit alone exceeds the fixed budget. A full
history refill cannot meet the deadline at either size. Only a bounded
loss and growing capacity warrant a prototype. At the periodic rate,
ordered work has 7.25 µs per decision; two independent streams allow
14.5 µs each but **do not** double ordered application capacity.
Compare independently durable pieces with the strongest batched
ordered control. Do not tune a sequential installer to close a
three-order-of-magnitude gap or train a scheduler to hide it.

## Paths and distinguishing prediction

All use three Complete voters, an initially identical protected base,
Batch/Roots, the same donor, placement labels, durable command evidence,
visibility, admission, call budgets and nonvoting learner. On every path
verify up to four complete ordered decisions, advance the durable
frontier together, then apply each projection in order. An interrupted
cohort cannot increase the existing eight-decision takeover bound.

- **Follow**: maintain the fourth copy continuously, with one grant
  each epoch, including before loss.
- **Periodic**: keep a less recent base. Advance through the first eight
  warm decisions in one periodic refresh before loss. No credit for
  skipping the intervening decisions. This is the batched control.
- **Striped**: same refresh and tail grants as Periodic. Persist the
  immutable commands in two independently written stores. Expose only
  the contiguous certified prefix after both required writes succeed.
  Do not count two directories as independent devices. Charge side
  stores, an ordered seal, verification and post-promotion lookup.

Follow should owe less at loss but pay more during healthy service.
Striping might reduce the size of the serialized ledger, not the
ordered projection work. Keep the simpler control unless a saving
survives counting all stores. Check failure before the ordered seal
and after it but before projection completion. Missing or substituted
storage, mixed cuts, reordered pieces and early voters must not serve.

## Single measured release schedule

Rotate Follow, Periodic, Striped left after each profile. Three profiles
times three paths. Per cell start from eight certified seed decisions
including sibling forks, different contents and an old pin. Pay for
creating and installing that base. Start two independent absolute
clocks, not a round trip per offer. There are 32 epochs of 125 ms.

| Profile | Offers per epoch, offsets in µs | Contract |
|---|---|---|
| Steady | 0, 62500 | Admit both |
| Burst | 0, 0 | Admit both |
| Overload | 0, 15625, …, 109375 | Reserve the first of every four; explicitly refuse the other six |

The synthetic service reserves two decisions and 2 MiB per epoch for
new work out of four decisions and 4 MiB of repair capacity. Budget one
1 MiB piece per accepted offer. Use a bounded nonblocking ingress queue.
Keep scheduled, emitted, admitted, refused, begun and finished work
distinct. Time offered latency **from the scheduled instant**, including
queueing, the application read needed to write, recovery and exact retry.
The offer producer must not wait for application or repair completion.

Repair grants start at epoch offset 100 ms. No banked grants. The
periodic refresh starts at epoch 3 and may use later pre-loss grants
only through the first eight warm decisions. After 16 admitted warm
decisions, remove voter 0 permanently. Suspend the learner for epochs
8–10 and reopen it; no simulated process-kill claim. Resume every
epoch from 11. Check authorization changes, a lost response, exact
and changed retries, cross-route updates, branch-private reads,
temporal selection, ranking and ordered delivery against logical replay.
Switch generations only at exact agreement. Require the replacement
and voter 2 to serve old and new cuts and write again without donor 1.

## Decision rules

Any safety failure rejects the path. Record performance misses, never
reroll them. Count recovery **before** any post-load drain. Observe the
clock at 4 s, require all 64 reserved operations completed by then,
no unexpected refusal, at most 250 ms scheduled-to-reply, no more
than 20 ms producer lateness and at least 20% unused time on both
the foreground and repair worker over the offered interval. Bound
confirmed protection debt at 20 decisions and 1.5 s oldest unconfirmed
age. Require debt ≤2 at six or more of the final eight epoch ends,
including the last. Report any backlog separately and finish it
before promotion; cap final drain plus exclusive switch at 2 s.
Report offered and accepted rates separately even under overload.

These are short, synthetic operating budgets. One cohort is not a
parallel serving engine. No evidence for an unlimited steady state,
real independent failure domains, physical purge or multi-PB operation
is implied. If ordered work remains binding, change the unit that
must serialize; do not tune grant frequencies to rescue this result.
