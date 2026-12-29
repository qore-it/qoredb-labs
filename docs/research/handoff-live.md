# One bounded refresh can close a moving text index

**Decision: retain the mechanism for further Labs tests, not for
release.** The test worker reached full coverage during continued writes
in all four matched comparisons. The control reached it in none. The
result did not require pausing the generator or moving seconds of delay
into a client queue. It **did not** provide ranked search throughout
the initial backlog.

[Predeclared protocol](handoff-live-protocol.md) ·
[Build and replay](handoff-live-replay.md) ·
[Why the old worker can remain one behind](backfill-handoff.md)

## What changed

Both arms prepare outside the writer lock. A new publication can overtake
that preparation. The control installs the original safe prefix. When
the *entire* remaining suffix is at most 16 transactions, the challenger
can replace an overtaken preparation once under the writer lock, with
the same 8 MiB cap. Only the transactions actually analyzed are
installed. Once the last background batch covers the locked head,
[subsequent commits](../../crates/engine/src/search/index.rs) maintain
the index atomically. This is not a loop that holds the writer until
arbitrarily much work finishes.

The change and measurement hooks are confined to the
[engine test fixture](../../crates/engine/src/service/maintenance/handoff_lab.rs).
Both arms used that same optimized binary and the existing real server,
Unix clients, grouped publication and automatic 16-row/1 ms worker.
The regular CLI made and audited the disposable stores. No new
operator switch, production pin or service response field was introduced.

## Measurements

Each pair restored the same byte-checked seed: 4,096 transactions
indexed through 16. Eight writers offered 19,200 further transactions
over 32 s. Wave alternated between 800 and 400 arrivals/s; pairs put
two slots at each of 300 instants/s. F ran control first and R ran
refresh first. The table follows execution order. Times of first full
coverage are **observations** relative to the fixed start, not exact
switch times. The sampler aimed for 250 ms spacing.

| Run | Arm | First full (s) | Closing head | Refused / 64 current | Scheduled p99 (ms) | Unacked at 32 s | Max ACK gap (ms) |
|---|---|---:|---:|---:|---:|---:|---:|
| Wave F | Control | 32.208 | 23,296 | 50 | 21.200 | 1 | 28.996 |
| Wave F | Refresh | 5.760 | 7,591 | 11 | 12.472 | 3 | 17.579 |
| Pairs R | Refresh | 5.000 | 7,072 | 10 | 12.037 | 2 | 18.090 |
| Pairs R | Control | 32.250 | 23,296 | 49 | 13.458 | 2 | 26.431 |
| Pairs F | Control | 32.250 | 23,296 | 40 | 96.414 | 2 | 43.545 |
| Pairs F | Refresh | 4.756 | 6,860 | 9 | 13.149 | 4 | 18.656 |
| Wave R | Refresh | 5.268 | 7,200 | 10 | 13.254 | 2 | 20.473 |
| Wave R | Control | 32.250 | 23,296 | 44 | 16.301 | 3 | 13.594 |

Every scheduled slot was issued by the horizon. All arms met the
99% ACK and 100 ms scheduled p99 checks. The control still had 6–30
unindexed transactions at the last active observation. The refresh
arms stayed covered through subsequent publications and the first
post-horizon sample. Each needed **one** replacement.
In each refresh arm at least 15,693 further writes were both issued
after the first full-coverage sample and acknowledged before 32 s.
The event ledger records sequence positions and durations, not a
synchronized timestamp for the switch itself.

The 256 fresh ranked searches per policy split into 73 exact answers
and 183 refusals for the control, versus 216 and 40 for refresh.
All 216 searches pinned beyond the refreshed closing position used
the index. The other 40 were explicitly unavailable, not zero hits.
All 512 historical probes and 5,120 point probes succeeded on time.
Do not infer the instant of a path switch from a query's return time.

### Cost on the writer

`Select` includes the replacement analysis and disposal of the original.
`Closing hold` includes selection, installation and release. `Max hold`
is over **all** measured background installations in the process.
Wait to acquire the guard is distinct from holding it.

| Run | Discarded rows / bytes | Discarded analysis ms | Installed at close | Select ms | Closing hold ms | Max hold ms, control / refresh |
|---|---:|---:|---:|---:|---:|---:|
| Wave F | 6 / 372,766 | 0.656 | 12 | 1.401 | 4.328 | 11.957 / 5.638 |
| Pairs R | 10 / 422,590 | 0.827 | 16 | 1.994 | 6.494 | 10.012 / 6.494 |
| Pairs F | 6 / 134,760 | 0.275 | 14 | 1.058 | 3.463 | 21.534 / 5.962 |
| Wave R | 9 / 410,205 | 0.781 | 16 | 1.646 | 4.847 | 6.534 / 8.679 |

The control ran 2,575–3,134 background batches, waiting 15.54–19.28 s
for the writer and holding it for 7.60–10.65 s in total. Refresh ran
428–474 batches, waiting 2.01–2.98 s and holding it for 1.35–1.44 s.
After handoff, **foreground** publication paid the ongoing indexing
cost. These totals are not savings in end-to-end service time. The
refresh arms used more peak RSS (763–778 MB vs 713–728 MB); the largest
hold was higher in Wave R. No per-pair scheduled p99 rose, but the
control varied from 13.458 to 96.414 ms. Four short pairs on a shared
host cannot establish a general latency advantage.

## Evidence and limits

Each final history had 23,296 transactions, 46,592 events and
1,164,800,000 retained logical bytes. All 153,600 live offers committed
eventually, with 64 exact retries adding no new positions. Every closed
audit matched an independently generated feed in receipt order. The
fresh-store four-second smoke run exercised the harness, not the final
refresh, and did not count towards the results.

The comparison returned `useful_handoff` in each pair, never
`uninterrupted_reads`. The additional post-capture replay checked
every sample against background progress, bounded the queried pins
using publication and ACK clocks and rejected edited coverage, stale
pins and missing or inconsistent batch work. It reproduced all four
original verdicts byte-for-byte. Neither replay authenticates a host.

| Object | SHA-256 |
|---|---|
| Protocol | `e987a50041e9002a88a49bb42c26974bf3f38f00eb3963fc6be09c41badfddb4` |
| Offline CLI | `c2490d193deab7bd8e8dc03504617374c624faff5bb6aaf3275649093298033b` |
| Engine test fixture | `4713b51c621fdb7281b4a87a8441aa86978af9dfb3a156b942bee809831f7c02` |
| Measurement runner | `c1a695d2a16927bd98612159899c37d66e338fb9c2b6d9f6ef2637aabe40df35` |
| Additional replay | `ac581bb8416edadde0ed93334c16549ef555c965f1ee582f9bf2e5adf9895407` |
| Wave F | `e25f0f4aa84c3d935ebf272ed4ec88fef4eea911cd4d1034efbdd454874cf11d` |
| Pairs R | `290d66f1fe120d5db82f3f24b3945dc4cb697ebf8841b3bc3de50ebcc1b2fb20` |
| Pairs F | `2d2f1ab1686bcedfbdc1c8d935826ab1812ae06e2c51de69326713e1723018df` |
| Wave R | `26a3105ae29d81d577b2cc4dd5447d9af7733a5a4d63df4059cad32a83119007` |

The generator has artificial, low-vocabulary padding. It cannot expose
the worst cost of analyzing many terms under the publication lock. Test
that risk and the byte boundary before considering a source change.
Initial search availability remains a separate design problem. Nothing
here establishes a field SLO, recovery under power loss, or the multi-PB
operating envelope.
