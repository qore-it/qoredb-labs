# Can a voter change without moving the history?

**Before the test.** Keep [all nine goals](../contract.md). This is a
Labs architecture and recovery test, not a new voting mode, device
benchmark, application interface or deployment. The physical gate
remains closed. Use generated decisions and previously verified,
closed input only.

## Competing architectures

* Replicated state owners coordinate each cross-owner transaction.
  Local reads are cheap; predicates across ranges, a stable feed and
  recovery across owner changes still need one closed history.
* Independent ordered lanes can merge immutable runs. Charge the
  evidence closing each gap: a silent lane and an empty lane are
  different. [Origin 015](origin-015.md) prevents crediting independent
  lanes with a recoverable global order just because each has a log.
* The [indexed append](protection-077.md) is the control. It installs
  the previous eight positions on a joining member **before** the first
  successor vote. Keep majority acceptance, subsequent matching majority
  application, fresh read and current-term fences, and the final seal.
* **Resident history:** keep the same indexed append and change who
  can address an already installed transaction. A voter owns its ballot,
  not a private copy of every predecessor. The two original accepting
  sites retain independently addressable immutable records, including
  the index and exact outcomes. Any eligible worker can directly read
  a surviving record. The next acceptance carries the preceding selection
  proof with it. A worker must not reinstall or replay that prefix.
  This changes a protected operation into a dependency on access to
  the original records. Give this option to the control too: there is
  no new consensus algorithm here.

The idea borrows from shared storage and from separating a reference
from its backing object. [Aurora](https://www.eecs.umich.edu/courses/cse584/static_files/papers/aurora-sigmod-18.pdf)
and [Lakebase](https://www.vldb.org/pvldb/vol19/p4385-pandis.pdf)
already separate database compute from persistent recovery. Price
remote access, not free compute replacement. [Scalog](https://www.usenix.org/system/files/nsdi20-paper-ding.pdf)
keeps an ordered cut above shards; [Mencius](https://www.usenix.org/legacy/events/osdi08/tech/full_papers/mao/mao.pdf)
requires closing skipped positions. Neither makes gaps negative facts.
The [earlier QoreDB mount](mount-order.md) required a supplied selection
and live checked holders. Test **which earlier selections survive a
sequence of different responding pairs**, not just one offline mount.

## Predictions and disqualifiers

1. In three successive eight-position windows, even **no single site
   holding the full chain** should permit an exact recovery from any
   two sites. Only the final window may need adoption. Vary all three
   response pairs independently, both values per window, each omitted
   response (absent, lower-term rival or matching late write), both
   final vote orders and each survivor pair. Interrupt before, between
   and after the final two acceptances, both applications and both
   terminal writes. Only a full durable record is present. Earlier
   windows were chosen and applied; the last is not assumed chosen.
   Fencing, legal ballots, full content validation and genuine prior
   application evidence are preconditions, not inferred from a hash.
2. Recovery gets **only** surviving records and proofs, never the
   producer's chosen sequence. A visible highest acceptance may require
   adoption in a new ballot, not permission to read or ACK. Follow
   certified parents, not a vote count or the newest local file.
   Reject a changed parent, wrong signer, split term, broken chain,
   missing bytes, unproved close or lost coverage. Do not waive the
   [eight-position union](causal-072.md) by calling a transfer a read:
   require the complete prior indexed records to stay installed and
   usable by each worker, including after loss. Test local-only access,
   loss of one remaining directed route and loss of a shared service.
   Count unavailability separately. Bound how required reach grows
   with membership; distinguish logical access from physical links.
3. Test the byte assumption against pinned [D071](native-format.md)
   files. Pay for full admission separately. Compare a directly read
   4,096 B directory to complete decoded records, check the extra
   payload needed for point reads and try broken or misdirected
   bytes. Count only what the directory answers. Never infer a
   complete, fresh or authorized view from that page.
4. Test the old absolute gate, not a relative saving. Reproduce the
   [D077](protection-077-protocol.md) outcome control on all 56 pinned
   [windows](intervals-078-rows.json), both callers and both losses,
   800 ms peak occupancy and four-context CPU. Remove only predecessor
   installation and its exact transfer and traversal. Retain the final
   seal every third and last decision, all fresh work and the original
   cold, hot, support, repair and reserve obligations. Do not pool
   partial fits. At a common 16 µs protected startup find the largest
   **additional** access latency affordable at every byte rate. Cross
   a directory, two serial directories, one directory plus a serial
   body fetch, and a full remote predecessor. A zero-latency test
   still pays each round, transfer, byte service and CPU.

Stop on any incorrect choice, hidden replay or lost acknowledged
history. If even zero access latency fails, stop that geometry. A
positive allowance is a necessary target for a matched deployment,
not evidence that a direct read, proof, cold placement or recovery
meets it. No new local timing trial or change to the engine.
