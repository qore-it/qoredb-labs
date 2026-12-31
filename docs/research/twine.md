# Twine: a fixed 17-bit page-local exclusion rule

Protocol: [twine-protocol.md](twine-protocol.md) and [needle-protocol.md](needle-protocol.md).
Test: [twine.rs](../../crates/goals/tests/twine.rs) with
[math.rs](../../crates/goals/tests/twine/math.rs),
[arena.rs](../../crates/goals/tests/twine/arena.rs),
[finite.rs](../../crates/goals/tests/twine/finite.rs) and
[growth.rs](../../crates/goals/tests/twine/growth.rs).

**A fixed predicate suffices for every active Twine geometry.** Treat the
exact suffix bytes as coefficients of a polynomial over `F_337`, first byte
most significant, evaluated by Horner from first to last. The rule is one
one-hot test `(a, P(a))`, packed as `337*a + value` in **17 bits**
(113,569 choices). The q-ary one-hot construction is the known disjunct
construction of Kautz & Singleton, *Nonrandom Binary Superimposed Codes*,
DOI [10.1109/TIT.1964.1053689](https://doi.org/10.1109/TIT.1964.1053689),
§III Theorem 5 and §V-B. This is not
a novelty claim.

For a page of `b` old polynomials and a new key, each old difference is a
nonzero polynomial of degree at most `d = suffix_bytes - 1`, so at most
`b*d` coordinates are blocked. Every tested active geometry satisfies
`b*d < 337`; therefore a first coordinate `a=0..336` exists and is unique
once chosen. The page holds up to `floor(504/(suffix_bytes+ordinal_bytes))`
slots in the 504 B slot area of a 512 B page (8 B header).
In Twine's geometry rows `page_bytes` counts the occupied slots
plus the header, **before** unused tail padding. [Needle](needle.md)
uses `page_bytes` for the full 512 B file, including padding.

| high bits | ordinal B | suffix B | degree d | slots b | b*d | headroom |
|---:|---:|---:|---:|---:|---:|---:|
| 16 | 6 | 14 | 13 | 25 | 325 | 12 |
| 16 | 8 | 14 | 13 | 22 | 286 | 51 |
| 24 | 6 | 13 | 12 | 26 | 312 | 25 |
| 24 | 8 | 13 | 12 | 24 | 288 | 49 |
| 32 | 6 | 12 | 11 | 28 | 308 | 29 |
| 32 | 8 | 12 | 11 | 25 | 275 | 62 |
| 40 | 6 | 11 | 10 | 29 | 290 | 47 |
| 40 | 8 | 11 | 10 | 26 | 260 | 77 |

## Hard inputs and controls

The two 24-high-bit hard inputs are byte-encodable and use disjoint
coordinate sets: one degree-12 member matches the zero new suffix only at
coordinate 0 (1 coordinate), and each coset member matches on a disjoint
12-coordinate coset of `x^12=r` over `F_337`. With 24 members, 277
coordinates are blocked and the first free coordinate is **38**
(38 failed earlier coordinates); with 26 members, 301 are blocked and the
first free is **54** (54 failed earlier). The usages are:

* `b=24, ordinal 8`: source reads are 312 suffix B, 504 slot B, one 512 B
  page; rule search made 482 comparisons (worst full scan 936).
* `b=26, ordinal 6`: source reads are 338 suffix B, 494 slot B, one 512 B
  page; rule search made 756 comparisons (worst full scan 1,430).

Controls on the same sorts of pages:

* **Equality:** exact suffix equality separates new from old using
  `8*s` bits (88..112 bits), versus 17 bits for the Twine predicate.
* **Single byte:** 13 old members can block every raw byte coordinate
  (13 failed coordinates, 12 choice bits); the polynomial rule succeeds at
  coordinate 1 on the same page.
* **Smaller field `q=251`:** 26 degree-10 members cover all 251
  coordinates and the rule fails after 251 failed coordinates (choice space
  63,001, 16 bits). The same bytes over `F_337` succeed at coordinate 1.
  In fact bytes 0 and 251 are identical modulo 251 at every
  coordinate, so even a single member can defeat that field.

## Composition and priority

The abstract model has immutable pages, a single mixed new pack per arena
batch, all rules from prior source pages pointing to that pack, and oldest
first rule matching at each node. Every input rule is constructed and checked
against the unmodified prior source before mutation; nonmembers may match
several rules. Exhaustive tiny histories use one base page, five degree-1
byte suffixes over `F_337`, all old-page subsets up to capacity 4 and all
ordered admission batch sequences: **3,165 histories**, 8,705 batch steps,
14,245 rule constructions, 12,574 source-member exclusions, 83,090 full-set
lookups (50,845 absent checks), max batch 5, max node rules 5 and max path
3 hops. Every lookup matched the complete installed set including absent
probes. Covered histories: 3,154 with repeated sources, 2,654 with destination packs
becoming sources, 1,140 unrelated-source histories (1,188 batches), 10,876
allowed nonmember multiple matches. All checks passed. The initial
subset has at most four keys; each later pack may receive up to
eight. For `k` remaining keys the independent count is `k!·2^(k−1)`:
permute the keys and choose which adjacent gaps end batches.

A finite wrong-priority witness uses `m=[0,0]`, `x1=[0,1]`, `x2=[1,0]`:
rules `(a=0,value=1)` -> N1 and `(a=1,value=1)` -> N2. `x1` is not a base
member but matches both rules. Oldest-first sends `x1` to N1 and finds it;
newest-first sends it to N2 and loses it. Codes are 1 and 338.

## A mixed pack can forget how the query reached it

Route work is not constant. A byte-encodable chain reaches **14 hops** for
14 suffix bytes (`d=13`) and **13 hops** for 13 suffix bytes (`d=12`), the
limit of `d+1` **distinct** constraint coordinates; all members were
found. At one source page, 8, 32 and 128 diversions (batches of eight sharing
mixed packs) make lookup of the last matching key check 8, 32 and 128 rules;
an absent key checks all 8, 32 and 128. This growth remains even granting
only one terminal pack read and resident intermediate rule metadata.

**The degree does not cap the number of hops.** With two new names
per pack and a 13-byte suffix, a miss can traverse **128** edges
using just coordinates zero and one. Write `[u,v]` for the suffix
with eleven zero bytes followed by `v−u,u`. It evaluates to `u` at
zero and `v` at one. Begin with `[251,251]`; query `[0,250]`.

* Pack 1 holds `[0,0]` and `[1,1]`. A zero or one at coordinate zero
  reaches it.
* For even pack `i=2k`, admit `[i−1,250]` through the preceding
  pack and `[1,128+k]` through pack 1. Their constants collide
  with resident keys there. The first rule continues the query
  using coordinate one. The second provides a different entrance.
* For odd pack `i=2k+1>1`, admit `[0,128+k]` through that entrance
  and `[i,i]` through the base. The preceding pack has no constant
  zero. Its new rule continues the query using coordinate zero again.

The probe visits every pack in order. Installing the queried name
afterwards extends that path by one. Every prior member still
answers. Earlier tests on the query need not hold for the next
admission witness: **different paths merged**. This is an abstract
growth challenge, not a claim that [Needle](needle-protocol.md)'s
bounded implementation admits this many rules without a fold.

## Limits

These are independent arithmetic and abstract composition controls, not a
production engine, physical page format, mount or durability trial, price,
hardware timing, qualification, promotion or deployment evidence. Source-read
bytes are reported separately from origin pointers, rule storage and other
arena state; see [Loom](loom.md) for the retirement cost. Tiny histories are
restricted to the stated universe, capacity and single base page. No claim
is made about other layers or unrelated systems. The test emits
deterministic compact `QOREDB_TWINE` JSON with the protocol SHA-256,
`synthetic:true`, `hardware_timing:false`, `qualification_evidence:false`,
`promotion:false` and `deployment_authorized:false`.
