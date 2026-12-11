# Generated import sizing rehearsal

## Decision and limits

Use one generated slice to decide whether to prepare a larger streaming test
or fix a measured blocker. No owner export is available. This test exercises
round-trip correctness and measures this fixture on shared storage. It does
not qualify representative capacity, performance, recovery, or device I/O.

- Three ordered chunks, 192 transactions each. The fixed workload includes
  hot and cold keys, histories, late and absent event times, put/delete/restore,
  grouped mutations and both explicit and generated request IDs. Payloads
  range from 512 B to 192 KiB, mixing repeated text with seeded pseudo-random
  text. No assertion is made that the mix reflects a customer's data.
- Expect 576 transactions, 618 events, 18 deletes, 18 restores, 42 multi-mutation
  transactions, 45 generated request IDs, and 32,102,400 logical payload bytes.
  Pause after 220 acknowledged transactions, inside the second chunk. Resume
  must commit the remaining 356 with zero replay.
- Admit no more than 48 MiB raw input and use the existing 300 s bounded
  launcher. Keep the tiny guard fixtures separate from the sizing input.
  Preserve default durability, audit and recovery settings.
- Proceed to planning a **128 MiB generated streaming test** only if the
  independent inventory, live and restored feeds agree, the archive checks
  the packet, the rehearsal reports no more than 120 s of wall time, and the
  generated export plus completed work/logs occupy at most 512 MiB allocated
  on scratch. The time and space thresholds are headroom for this exercise,
  not production SLOs or peak resource bounds. Otherwise address only the
  named failure before increasing size.

## Workflow check

Use this packet for one paired review by separate operators: runbook alone
versus the same runbook with `record-rehearsal`. Same inputs and decision,
independent reviews. Ask each whether to plan the next generated step, what
retained counts and restore check justify the decision, and whether product
qualification was earned. Score against the fixed cut and raw evidence.
Record elapsed reviewer time, corrective retries and false approvals. If the
reviewers are agents, report that time as agent elapsed time, not human active
time. One positive packet cannot establish false-approval rates or justify
promotion. Do not commission more cases for this slice.

## Observed rehearsal

The first run committed 220 + 356 transactions with zero replay, then failed
on the first non-null feed cursor: the runner had inferred a null-only
variable. The same code also JSON-encoded string range keys instead of
passing the raw key. Fixes cover feed, audit, history and range; a small
regression forces multiple pages of each. The failed logs were retained.

On a fresh work directory with the same sealed input, **119/119 checks
passed**. Expected, live and restored feeds matched (SHA-256
`b45376efe818b93edde972ab83724d4c9c3f0f8f0c0826f13bcca495bbd0f5b5`);
each observed store used four feed pages and four audit pages. The
32,183,621 raw input bytes became 32,102,400 retained logical bytes.
The report recorded 8.718 s; the enclosing wall time was 8.79 s. Completed
allocated scratch was 362,786,816 bytes across the export, work and logs.
The archive stored a checked `synthetic_approved_shape` observation, not
qualification evidence. These results admitted the [size ladder](scale-model.md).

To reproduce the input, run `rust-script tools/generated-import-slice.rs
FRESH_DIR` and use its `order.txt` with `qoredb-import-plan`, namespace
`generated-sizing-001`, and `--max-bytes 50331648`. The manifest hash for
this input was `8fa8f063f6a7fb9a3f6a5ea91779050f6ff4f403447fc2ea87b2af51a84b036f`.
Use the runbook's [synthetic approved-shaped profile](import-rehearsal.md#safe-defaults-and-authorization)
with caps of 576 transactions, 618 events, and 262,144 bytes per line. Seal
the generated source and run the bounded launcher with `--limit 220
--deadline-sec 300`, keeping its tiny guard fixtures at their default path.

## Workflow result

Both reviewers independently reached the correct planning decision and
declined product qualification. The runbook agent took 48.04 s and made
two corrective retries; the assisted agent took 39.77 s and made three.
These are agent elapsed times, not human active times. The manual reviewer
cross-checked an archive receipt, so this was not a clean runbook-only
comparison. Even without that overlap, 17% less elapsed time and more retries
would not meet the adoption rule. Keep the runbook as the default and the
receipt as an optional record. Do not repeat the review for a favorable number.
