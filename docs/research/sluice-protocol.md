# Sluice: price foreground service and the competing copy

Labs `6af248a6`, one new [100 GB generated history](breakwater-replay.md)
and the same ordinary, unpartitioned main store as [Capstan](capstan.md).
No text index, customer data, active service, deployment or P001
change. One large fixture, 1 TB available at entry, 450 GB scratch
limit and 512 GB reserve. Share two Labs build jobs with
[Quay](quay-protocol.md), one test thread per arm. No other planned
load or build while timing. One trusted Linux owner.

## Admission

Capstan slots needed 15.540 and 3.674 seconds of issued service
for 512 offers due 16 ms apart. A path through 8.192 s exists
only if at least 7.348 s of the slower case can be avoided. The
source and publication phases varied by 5.885 and 5.969 s.
These differences are not necessarily available or caused by
the transfer. Test the pressure assumption; do not tune the ring.

At the observed 26,844,598,272 B package size, 512 MiB/s takes
about 50 s versus the observed 23.5–33.6 s unrestricted transfers
for slots. Budget **60 seconds** for the checked restore, including
syncs, inspection and publication. This is a local deadline, not
a field SLO. A faster writer cannot claim a win by starving recovery.

## Fixed comparison

* Freshly restore the same verified pre-service package for each
  trial. Use the same two checked nine-slot files, protection,
  archive worker, request schedule, eight-operation ceiling and
  retained expected tip as Capstan. Do not change caller order
  or durability. Keep the final two protected records unapplied.
* Run in order **alone, unrestricted, paced, paced, unrestricted,
  alone**. Alone defers the transfer until after measuring the
  protected writer; this is a diagnostic control only. The other
  two start the same restore concurrently with the offers. Apply
  the identical progress probe. For paced only, space consecutive
  1 MiB buffer starts by at least 1/512 second, without accumulating
  catch-up credit across stalls. Do not insert a delay into the
  foreground. No device settings, cache flushes or performance claims.
* Keep all 512 original due times. Record issued, replied and
  applied by 8.192 s, late work, queue growth, scheduled and issued
  p99, sync and source costs, and actual completed restore writes
  by the offer deadline. Track the largest in-window gap between
  copy writes including edges. Bytes submitted are not durable
  until the real restore finishes. Include completion time.
* Use independent small controls for pacing arithmetic, partial
  buffers, interval inclusion and backlog counts. Exercise all modes
  in both profiles before scale. On the large panel remove the
  generated primary before recovery, verify the base, restore the
  overlay and check all suffix outcomes, retries, consumer ACK,
  pending token and feed. Verify both selection and recovery.
  Independently regenerate and audit every event on the **first**
  paced restore regardless of its time.

## Falsifier

Predict both paced runs will reply to 512 and apply 510 by the
deadline while writing at least **3 GiB** of the receiving file
within the window and finishing verified restore within 60 s.
Keep every failure. Require the same transfer conditions for
unrestricted. Alone cannot qualify for the combined result.
Report whether scheduled p99 and late replies improve versus
unrestricted in **both** orders. If alone also misses, concurrent
transfer is not necessary for that miss. Avoid causal attribution
to a device or scheduling source from these shared-host comparisons.
Stop on any mismatch, missing acknowledgement, uncharged dependency
or ninth outstanding change. Do not reschedule or alter the rate
after seeing results. No extrapolation to 1–10 TB.

Emit `QOREDB_SLUICE` identically on both small profiles and
`QOREDB_SLUICE_SCALE` after the release audit. Both compact JSON
reports include `protocol_sha256`, `synthetic:true` and false
`hardware_timing`, `promotion`, `qualification_evidence` and
`deployment_authorized`. Keep local timing and window verdicts
separate from the structural pins.
