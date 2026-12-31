# Loom: lower-bound retirement under a shared memory cap

Labs `78fcea9f`. [Landing](landing.md)'s synchronized closure
is too strong for shared publications. Let an oracle fold any
one key arena at any time without moving other arenas, events
or ordered answers. A fold clears that arena's diversion rules
but must rewrite at least its **original** base. What does even
this relaxation require at a balanced growing cut?

* Use [Apron](apron.md)'s old frame counts and weekly arrivals.
  Use `m=40,12000,2880000,8640000` at `h=16,24,32,40` respectively.
  Of `A=1801m` active arenas, `1351m` are in the first scope,
  `450m` in the other. Each has `floor(old_frames/m)` old names
  and gets `8640000/m` fresh names per day. Handle old remainders
  conservatively. Check prefix, suffix and position capacity and
  the interleaving. Bound intermittent bursts separately from
  long-run planning. No fixed rebase order or reserved private RAM.
* At each daily cut count one rule per diverted member since the
  last local fold. Allow a full day of global hot pending, but
  drain at the end. Never grant more than eight undecided positions.
  Relax within-day time, overlapping copies, generations and rounding
  in the oracle's favour. Compare saturated packed base cuts with
  a free pilot. Charge exact [Twine](twine-protocol.md) predicate
  bits and also actual origin/dispatch space as distinct cases.
  Make final occupancy and base growth visible. Don't price an
  ideal predicate as a whole directory.
* Determine the exact minimum number of folds in the relaxed daily
  problem. Check the algorithm against exhaustive finite schedules,
  including tight final drains and nonconstant limits. Provide a
  reproducible schedule or independently checkable lower certificate.
  Compare simultaneous and staggered work. Report a week and
  repeated weeks without silently resetting memory or new names.

Prediction: accumulated diversions force a paid reset for some
apparently attractive one-page designs even with perfect scheduling.
Stop on an unsupported lower bound or a violation; separate
history-dependent stress and provisioning from a universal claim.
Emit `QOREDB_LOOM` with schema, protocol SHA-256, synthetic true,
hardware_timing, promotion, qualification_evidence and
deployment_authorized false. Require identical compact report bytes.
