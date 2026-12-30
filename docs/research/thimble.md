# Thimble: what a smaller protected change buys

**Smaller writes recover some bandwidth, not enough to pay for
routing.** In the 2 PB screen, 24 of 348 geometries fit with
independent 8 B transfers. All 24 have leaves too small for even
one always-resident sorted route on [Cleft's](cleft.md) test.
This compares necessary duties on different inputs; [Clamp](clamp.md)
also constructs a single family forcing both.

[Protocol](thimble-protocol.md) · [Cost](../../crates/goals/tests/thimble/cost.rs) ·
[Transfer geometry](../../crates/goals/tests/thimble/touches.rs) ·
[Screen](../../crates/goals/tests/thimble/panel.rs) · [Replay](shuttle-replay.md)

## Do not price a changed slot as an entire new leaf

Keep [Slot's joint ledger](slot.md#charge-both-planes-once): 100 MB/s
useful input, 180,100 fresh checks/s, 200,000 successful points/s,
3×64 MB/s ranges, one hot day, movement, one missing home and two
cold sites, 20% reserve, monthly audit, seven-day replacement and
checked growth. Keep the extra [clock read and audit](clock-page.md).
Reassemble all 4,805 Folio control rows per scale. Keep 96 B per old
and new ordered answer including the full name and implicit position.
The hot and point planes do not get smaller. Rates are rounded up
once after taking the worst of five loss classes at a fixed layout.
No paid search stream is inferred from the declared 100 queries/s.

At each checkpoint try `b=4…32` slots, `d=1…6` steps, rows or
separate lanes. Choose a changed unit `g=8,16,32,64,512` B. Each
region starts aligned; include padding to the next unit **per leaf
and per lane**. Rows pack 24 B slots; separate lanes pack 16 B names
and 8 B ordinals. An interval of `k` slots starting at `j`, field
width `w`, touches

```
g (ceil((j+k)w/g) − floor(jw/g)) bytes.
```

31,320 actual byte-array cases checked this count, including 18 B
and 14 B sensitivities. Use the [reachable burst](pitch.md), not an
independent worst fill. With `v` arrivals at a working group, overwrite
the last `v` slots in each of `d` full leaves and append to slots
1 through `v` in its sibling, zero-based. Charge the exact two
last-group remainders. Full drain uses `T=108,924,480,000` arrivals.

* **Isolated:** pay each slot's touched units separately. Like
  [Line Share](line-share.md), count two copies and parity with
  readback plus an old parity read (seven transfers). No claim
  that a device can do this, particularly while a required role is
  missing. Extra reconstruction or a separate log can increase it.
* **Combined:** update the union of touched units per group once,
  even if that requires extra buffering. No combining between
  different owners or across protection groups. Don't infer a
  deadline guarantee from the union. The cheaper bulk variant even
  prices changed bytes as dense new symbols with free re-encoding.
* **Reads:** one target name lane (whole leaf for rows) per fresh
  check. In addition retrieve the displaced slot in each intervening
  leaf and each missing ordinal of a displaced name. Grant known
  extreme positions, vacant slots, and no other old input. On a
  combined change grant coalesced movement input. Charge exposed
  access per the membership code, not a theorem that a fixed trace
  realizes every worst-case read cost. [Clamp](clamp.md) drops all
  movement input and uses unamplified reads instead.

Test 31 point masks and 44 codes per receipt plane. With no hits
a uniform tape code minimizes tape cost simultaneously in all loss
classes (checked for both archive cuts). Deduplicate equal five-class
price vectors for the point and membership pair: 105 remain. Compare
with all 60,016 placements on the reference and example rows and use
the full menu when the tape is queried. The 2 PB replays reproduce
Line Share's 8,016,503,582 B/s aligned control and Ballast's
7,934,011,295 B/s dense 36/96 direct pair.

## Best price over the respective adverse populations

| Unit B | Isolated B/s | Cases fitting | Combined B/s | Isolated after one-copy Cleft screen |
|---:|---:|---:|---:|---:|
| 8 | 7,964,656,656 | 24 | 7,964,656,656 | 8,019,971,348 |
| 16 | 7,992,503,703 | 3 | 7,975,702,789 | 8,056,325,412 |
| 32 | 8,049,175,170 | 0 | 7,991,543,170 | 8,140,840,374 |
| 64 | 8,148,074,251 | 0 | 8,001,283,728 | 8,230,594,798 |
| 512 | 9,330,021,586 | 0 | 8,072,597,465 | 9,330,021,586 |

Those are minimum prices, not measured throughputs. On the 8 B grid
the unrestricted minimum is four slots, radius two, separate lanes.
All 192 choices not already excluded by Cleft's one-scope count
exceed 8 GB/s. No tested capacity escapes its four-copy bound. At
10 PB even one copy is excluded throughout this grid; proportional
bandwidth alone is not the required resource.

## Hold Shuttle's geometry fixed

For eight slots, radius two and 8 B units, each leaf is 192 B. The
two-slot carry changes 72 B per arrival including the new slot and
needs 32 B of extra old data beyond the 128 B name scan. The week
changes 7,842,562,560,000 B of membership data before protection.
Using point mask 30, membership triangle mask 1 and ten spokes
on tape costs **7,987,493,214 B/s**. The row layout costs
7,997,578,814. The separate-lane rate at 10 PB is 27,177,625,915.

| Change only the stated 2 PB assumption | B/s |
|---|---:|
| Dense first-slot control, no carry | 7,863,312,904 |
| Free movement input, still scan names | 7,981,730,014 |
| One more parity transfer per changed unit | 8,000,460,414 |
| Uncoded before-image write and readback | 8,013,427,614 |
| 1,801 retries and 1,801 independent position reads/s | 8,016,386,412 |
| Read each of the three touched leaves in full | 8,062,414,814 |
| Explicit descriptor and tape proofs | 8,496,350,268 |
| 16 B units, original duties | 8,020,631,614 |
| 32 B units, original duties | 8,150,303,614 |

The hit sensitivity adds one exposed leaf and up to four degraded
tape sectors per retry/position pair. An extra exposed access per
fresh check can cost at most 69 B, not 70, with placements reoptimized.
At fixed stock and reads each update transfer can cost at most 27 B
per changed slot; 28 costs 8,002,621,614. These ceilings cannot be
spent twice. A 12 B name and six-byte ordinal sensitivity costs
7,949,770,532; granting [Rivet](rivet.md)'s eight-byte opposite half
and six-byte ordinal gives 7,878,379,258, or 7,825,955,616 with 88 B
answers. Neither grant supplies the omitted bits, prevents sparse
prefixes, maintains replay or establishes a safe width transition.

The descriptor control charges scope, full cut, count, address and
two 32 B seals (91 B rounded per leaf), plus one 32 B seal per
512 B of tape. Store these with the index, update one descriptor per
touched leaf per arrival and charge new tape seals once per output
sector, all at the same isolated tariff. This adds 81,662,035,312,704 B
of old stock. It still ignores the cost to find, trust and atomically
replace those descriptors. The [file trial](shuttle.md) uses a
different, deliberately small complete selector and per-cell proofs.
Do not add the two. The base helper check covers at most 144 retained
receipt bytes per old name plus a sector; do not extend it to the
larger padded or metadata arms. Nothing here establishes simultaneous
link load, hardware protection, latency, search, recovery or deployment.
