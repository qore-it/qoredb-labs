# Keel: first next-generation engine milestone

Labs `c24a3e8c`. Build a callable Rust engine, not another replay-only
reader or a mode switch on P001. Use the existing Labs library and
locked dependencies. The existing one-file `Store` remains the
independent transaction control. One trusted Linux owner, exclusive
writer, generated data only, sync-honoring local filesystems. No
production selection, network services or provider actions.

**Difference.** [Rollover](rollover.md) kept stable cursors but scanned
257 segments for a late retry. [Needle](needle.md) shared new outputs
but kept a live gate. [Selvedge](selvedge.md) excluded rewriting
every old member with the routing rules at its tested prices.
Change the placement and read dependency: pack up to eight decisions
and their actual events together, and install checked, independently
replaceable paths from names to positions, positions to packs, and
entity versions to positions. Pay for exact keys, path reads, copies,
readback, journal and cleanup. Do not assume one storage read.
Shadow paging, [persistent trees](anchor-rank.md) and stable logical
addresses are controls, not novelty claims.

**Distinguishing prediction.** Old retry and state references can
survive a format and storage move without rewriting either index,
changing the logical identity or scanning the history. Replacing
the placement path should not require retaining every preceding
physical generation for a lagging consumer. An eight-record group
can replace eight separate data publications by one, not remove
the per-decision checks. The 2 PB 8 GB/s and 2,048 GB limits
remain gates: even a conditional 31.46 MB/s margin buys only about
175 additional B per arrival before other duties. Measure bytes and
expose any gap, not a speedup inferred from grouping.

* Exercise real file-backed creation, exclusive open, durable
  publication, bounded restart and exact replay after losing all
  process state. Require one checked authority for visibility of
  outcomes, guards, mutations and whole events. Order read-only
  outcomes and conflicts without advancing business feeds. Reject
  changed intents, cross-domain pins, mixed partial visibility,
  invalid mutations and excess groups before exposure.
* Compare point, range/absence and stale-write conditions, deletion,
  branch inheritance and divergence, retried decisions and ordered
  feed against the ordinary engine. Include multi-event transactions,
  nonwrites, writes within a group and replay with different page
  sizes. Keep tombstones and the order of late events explicit.
* Interrupt staging and selection in real child processes. Verify
  whole old or new state, exact retry after lost ACK, refusal on bad
  required evidence, and cleanup of interrupted local replacement.
  Withhold one payload copy and then both. Verify repeated growth,
  two encodings, retirement, branch pins, a serialized consumer
  position and recovery without scanning all decision files.
* Keep hot authority and an additional checked payload copy on
  synchronous paths. Test a separate local online file placement,
  not a simulated S3 or RustFS service. Explain how NVMe, EBS/SSD
  and online objects fit and what is unverified. Count finite
  counters, per-operation bounds, persistent growth, metadata,
  paid retirement and missing physical independence.

Stop on a stale answer, replay gap, partial group, ninth decision,
silent coverage loss or unsafe reclamation. A missing guarantee
limits the profile. Do not tune for speed or select this engine
for production from synthetic results. Emit `QOREDB_KEEL` with
schema, protocol SHA-256, `synthetic:true` and false `hardware_timing`,
`qualification_evidence`, `promotion`, `deployment_authorized`.
Compare compact report bytes across debug and release. Random store
identities, physical attempt names and timing must not enter the pin.
