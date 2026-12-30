# Welt: the cut costs more than the remaining allowance

**Even arbitrary bit packing does not fund a separate full minimum
on each move in this model.** With one fixed line budget per leaf
and seven transfers per isolated change, the most favorable 2 PB
screen costs **8,001,853,641 B/s**. The best geometry uses 31 high
bits and 97-bit suffixes. At most 91 bits per changed boundary fit,
even before charging the old route itself. If only future busy leaves
pay for extra lines or an old parity read is avoided, the exclusion
can disappear. That is a different assumption, not a solution.

[Plan](welt-protocol.md) · [Derivation and finite cases](welt-finite.md) ·
[Price test](../../crates/goals/tests/notch/welt.rs) · [Replay](spool-replay.md)

## Giving the unvisited slot its due

In [Notch](notch.md) only slots 1 through `b−1` change in a complete
working path. A clever designer could hide fragments of slot zero
among the rest. [Heddle](heddle.md)'s equal-visit inequality would
charge those fragments even when they are never rewritten.

Let `g=64` bits, `s=128−h` name bits, `o=48` or `64` position bits.
Use any `L≥ceil(b(s+o)/g)` aligned lines per leaf, with `U` lines
holding name bits. Positions, names and padding may be fragmented
arbitrarily, but bits do not overlap and their placement is fixed
for the week. Every fresh miss reads all `U` lines. Updating a slot
touches each line holding any part of it. Let `v=b−1` and let `J`
count these touches for **only** the `v` visited slots.

Each visited slot touches at least `t=ceil((s+o)/g)` lines and
`k=ceil(s/g)` name lines. A position-only line with one visited slot
needs at least `g−o` padding or unvisited bits; one with none
needs `g≥2(g−o)`. Give away **all** slack and the full unvisited
ordinal, no matter where those bits actually lie. Hence when `o<g`:

```
credit = floor((gL − b(s+o) + o)/(g−o))
E = max(0, 2(L−U) − credit − v(t−k))
J ≥ vt + E.
```

For `o=g` use `E=0`. The [finite test](welt-finite.md) found no
violations over 232,920 rotations of 78,918 small placements.
Without the unvisited credit a feasible four-touch example would
be incorrectly charged six. Conversely a lower bound of two need
not imply an attainable two-touch arrangement.

## Which price is being bounded?

Use the [same old stock and weekly burst](fret.md), preserving
time, loss, reserve, audit and growth duties. Give away route storage
and location costs beyond the exact resident information test.
Ignore old movement input, lookups on retries, proof, directory
publication and search. Allow the best old and new protection tariffs
independently; all fresh target scans are direct. Do not include
the more expensive exposed-read bill again.

Let `F` count complete paths across both scopes, `T` the weekly
arrival count and `U₀=ceil(bs/g)`. Grant `U₀` and minimum slot
cost even to partial last groups. Pay for extra incidence on **only
the target** of each full path, not the other `d` leaves. Added to
the fixed service, old leaf stock, and retained and new tape fees:

```
scan lines      = FvU + (T−Fv) U₀
changed lines   = T(d+1)t + FE
weekly bits     = g · (scan lines + c · changed lines) + c · Tds
```

`c=7` means two copies and parity, readback of all three and an old
parity read. The last term is **only** the literal changed suffix
of each new minimum, without rounding even to a byte. The rule here
publishes the `d` changed minima separately on every insertion; it
does not let a cut replace a member, share its change or wait for a
later update. Any such change requires a different bill.

For each `L` minimize `vU+cE` from `U₀` until `E` reaches zero:
more scan lines cannot help. Increase `L` from the minimum through
the first value where even `U₀` gives `E=0`. Larger leaves increase
stock without decreasing this lower screen. Doubling the minimum
line count always suffices here. This eliminates all larger uniform
budgets, not just the ones explicitly scored.

## What would overturn it?

At 2 PB 15,577 of 23,790 geometries remain after the exact-minimum
RAM screen. At 10 PB there are none on this grid, so no rate is
inferred there. Test 267,837 line budgets and position choices at
2 PB with bit fields and 269,206 with byte-rounded suffixes.

| Assumptions, 2 PB | Minimum B/s |
|---|---:|
| No separate cut, arbitrary bit fields | 7,971,281,666 |
| Literal cut, arbitrary bit fields | 8,001,853,641 |
| Cut also rounded to whole 8 B lines | 8,011,624,066 |
| Literal cut, whole-byte suffixes | 8,004,296,250 |
| Literal cut, 64-bit positions | 8,014,235,336 |
| Literal cut, arbitrary bits, parity read waived | 7,983,901,530 |
| Literal cut, arbitrary bits, last day hot | 7,969,963,996 |
| Only complete targets pay extra padding, arbitrary bits | 7,997,832,980 |
| Same concession, whole-byte suffixes | 8,000,945,699 |

At `h=31,b=29,d=2` and `o=48`, 66 lines leave 19 padding bits.
With 44 name lines the credit is four incidences and `E=12`.
The best uniform allowance is 91 bits per cut: 7,999,962,591 B/s.
At 92 bits even that geometry costs 8,000,277,766. This is a
maximum across all uniform points, not an instruction to truncate
IDs. Whole-byte members leave at most 82 bits of cut budget.

The selective padding relaxation grants 72 lines to complete
targets only and charges 66 elsewhere at that same geometry.
Even an omniscient controller must still show a real encoding,
find the targets, get additional space to them before the burst,
protect it and cover the resulting lookup. The final-hot-day
concession waives all extra incidence because even one omission can
break a complete group; it is not sustainable relief. None of these
comparisons rules out an implicit boundary, a different scan or
coalesced renewal. Stop optimizing padding alone under the uniform
rule. No hardware or release evidence.
