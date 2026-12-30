# Delivery replay and compact reports

Reproduce the [selective delivery comparison](delivery.md) from the
[delivery protocol](selective-delivery-protocol.md), [takeover protocol](delivery-takeover-protocol.md)
and [admission protocol](delivery-admission-protocol.md). These are
Labs-only synthetic checks, not authorization to operate a service.

## Commands

From the Labs root; identical in Nushell and Bash. Keep stdout and stderr separate.

```sh
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test delivery --test delivery_codes --test delivery_cost --test delivery_remount --test delivery_admission --test selective -- --nocapture --test-threads 1
cargo test --locked --offline --release -p qoredb-goals -p qoredb-reference --test delivery --test delivery_codes --test delivery_cost --test delivery_remount --test delivery_admission --test selective -- --nocapture --test-threads 1
```

Require exit status zero and all suite tests to pass.

## Markers and exact hashing

From full stdout select complete lines beginning exactly with one marker followed by one space and compact JSON. Require exactly one matching line per emitted report. Strip the marker and one final LF; keep the JSON unchanged with no trailing LF. Reject zero or multiple matches, partial lines and extra bytes; never substring-match diagnostic prefixes. Hash exact compact JSON bytes with SHA-256; do not normalize, strip or re-encode. Goals tests embed their protocol with `include_bytes!`, so `protocol_sha256` hashes exact on-disk bytes including line endings; refuse stale or re-encoded bytes.

| Marker | Report schema | Protocol or suite |
|---|---|---|
| `QOREDB_DELIVERY_CUTS` | `qoredb-goals/delivery-cuts/v1` | [delivery](selective-delivery-protocol.md) |
| `QOREDB_DELIVERY_CODES` | `qoredb-goals/delivery-codes/v1` | [delivery](selective-delivery-protocol.md) |
| `QOREDB_DELIVERY_COST` | `qoredb-goals/delivery-cost/v1` | [delivery](selective-delivery-protocol.md) |
| `QOREDB_DELIVERY_REMOUNT` | `qoredb-goals/delivery-remount/v1` | [delivery-takeover-protocol](delivery-takeover-protocol.md) |
| `QOREDB_DELIVERY_ADMISSION` | `qoredb-goals/delivery-admission/v1` | [delivery-admission-protocol](delivery-admission-protocol.md) |
| `QOREDB_DELIVERY_STORE` | `qoredb-reference/selective-delivery/v1` | [delivery](selective-delivery-protocol.md) |

| Protocol | SHA-256 |
|---|---|
| Delivery | `a3f713060233cc6cc171ed92e86f6ecf0adf3f58fa6e1eb90346d7cf9b9b9777` |
| Takeover | `a99f932fe92079571f31724163c7ec41458848d6bd2622b7c7a19f01b8824cf5` |
| Admission | `27a8dd11cc408e7d8537f84dc2c7cf09248e6f926e88f33a9f47af126880551d` |

| Marker suffix | Compact report SHA-256 |
|---|---|
| CUTS | `ccdf2d9d21af105c0a00a68dba67c19577162af5b778fd5e290f8894e71c21a0` |
| CODES | `fa9746ba065364f3491d477bd0dd6ba45a694a2b4a9d0f4df0021e2387e035b9` |
| COST | `4181c1fbbc1b5ceafcfff289e8455899d32ad3ee19187e539a1ac7ac21d7fee7` |
| REMOUNT | `b17317f004a4efc41927f04c98526ad059cc235b2e795921c48fbe0b83eed0d8` |
| ADMISSION | `7e172f589a38ed9aa7354f5aa55aaf1510875f5cdc446935c8e379f9ab4eb98c` |
| STORE | `34a40859eca454a06b899dacb69623521a7992594429d4e10e16b21c3c062420` |

The delivery protocol has a dedicated `selective-` path, separate
from [D067](delivery-replay.md). Correcting that link alone in the
takeover protocol changed its original `d9c21a3c…` hash; the replay
matched the initial REMOUNT result except for `protocol_sha256`.

Sources: [delivery.rs](../../crates/goals/tests/delivery.rs), [delivery_codes.rs](../../crates/goals/tests/delivery_codes.rs), [delivery_cost.rs](../../crates/goals/tests/delivery_cost.rs), [delivery_remount.rs](../../crates/goals/tests/delivery_remount.rs), [delivery_admission.rs](../../crates/goals/tests/delivery_admission.rs), [failures.rs](../../crates/goals/tests/delivery/failures.rs), [model.rs](../../crates/goals/tests/delivery_cost/model.rs), [cow.rs](../../crates/goals/tests/delivery_cost/cow.rs), and the bounded model [synthesis/delivery.rs](../../crates/goals/src/synthesis/delivery.rs), [remount.rs](../../crates/goals/src/synthesis/delivery/remount.rs) and [takeover.rs](../../crates/goals/src/synthesis/delivery/takeover.rs).

## Bounds

* **CUTS**: three owners over four consecutive positions, every delivered local prefix and cumulative acknowledgement prefix, withheld/phase faults, stale generations, pins and revoked permission; recovery uses a verified checkpoint plus at most eight distinct selected positions and refuses a ninth or incomplete/stale recovery.
* **CODES**: fresh common grant before a late choice of one owner; P=4 with H=1,2,4 and all K caps, exact capped-rank codec, dirty-mask and full-vector controls; fixed-bit counts use exact integer arithmetic at P=256, H=8 and K=1,8,all. Scope is the stated clean-base, non-rollback, no-fallback model, not a universal directory or confirmed-base bound.
* **COST**: N=256,4096,65536; k=5 distinct owners per position; delays 0,1,8,50,never; hot ceiling 2,560 B = 65536−62464−512 and wire ceiling 2,745 B = 8096−5351; byte floors are 64 B common + 10 B per exception/confirmation, 8 B predecessor links, 32 B COW nodes and 8+32·log2(N) proof; 2 decimal PB projection at 472 B/value and 4 values/update. No RPC, timing, service or production cost is implied.
* **REMOUNT**: all sequences of nonempty destination sets `{A}`, `{B}`, `{A,B}` over nine positions, both stopped owners, independent prefixes, reserved budget and fetched union; `WIDTH=8` caps missing selected positions, refusing a ninth and wrong/foreign/missing or incomplete recovery material.
* **ADMISSION**: the same nine steps and stopped owners, group widths 1,2,4,8 over 64 positions, cumulative durable receipts clearing only the named owner through the named position, one early gap versus repeated slow-owner updates; no future knowledge, same eight-position maximum, and refusal stops a dependent suffix without erasing it.
* **STORE**: the [reference suite](../../crates/reference/tests/selective.rs)
  builds and reopens a disposable [branched history](../../crates/reference/tests/crossbar/history.rs).
  The [owner reader](../../crates/reference/tests/selective/projection.rs)
  partitions by stable key and branch name within a domain, not
  by the freshly generated store IDs. Actual identities bind the
  results but are not printed. No retained input is required.

## Synthetic and nonpromotion

Require `synthetic: true` and `qualification_evidence`, `promotion`,
`deployment_authorized` and `hardware_timing` false. Matching bytes
do not establish durability, field performance or live safety.
