# Does every stripe being replicated give a whole vote?

R1 and R3. [Common comparison](second-growth-protocol.md).
[Origin](origin-015.md) allows out-of-order persistence but requires
prefix closure. [D076](choice-076.md) changed what arrives before
choice. Instead **split the actual fresh vote**, with the same
irrevocable contents, into parallel lanes. Grant the joined log
the same striping and batched transfers. No new clock or external
decision witness. Keep three fenced sites, one unavailable, resident
predecessors and one window of at most eight new positions. Two
complete durable votes for the same attempt, then two matching
applications, remain mandatory for ACK. No effect is visible from
pieces alone. Recovery may have to re-adopt; it cannot serve a
possible choice directly.

1. Enumerate all partial arrival masks of at least three nonempty
   stripes at three sites, including all one-site losses, not just
   whole responder permutations. Test a quorum on each stripe
   against a quorum of complete voters. Distinguish an available
   full site from the union of fragments; show what an eligible
   surviving pair can actually recover. Include incomplete and
   rival attempts, order, parent and policy changes, stale messages,
   changed intent and a missing earlier position. Do not assume
   an intact site is proof of prior ACK. Name the assumptions
   needed for adoption in a later term.
2. Put real, different ordered outcomes into the stripes. Check a
   cross-owner range phantom and a repeated scoped request, lost
   ACK, non-write, changed retry and a pinned older reader against
   an independent ordered control. Omit a dependency or switch
   pieces between generations as a negative. A missing piece must
   never give partial application, a false negative or a ninth
   unresolved position.
3. Compare the bottleneck and total fresh bytes/starts of the joined
   vote and split vote with equal lanes, including binding metadata,
   application, assembly and any extra publication. Use D077's vote
   sizes and separate startup from transfer. Compare one serialized
   endpoint with genuinely independent lanes. Do not credit fast
   lanes against a control denied the same hardware. Quantify what
   still cannot be removed at zero byte cost.

Prediction: stripe majorities alone can leave no two complete
voters. Physical parallelism may reduce maximum bytes per lane but
not the last whole-window dependency. Stop on a stale answer,
partial application, missing acknowledgement evidence, another
unfunded barrier or equivalence to a striped joined log. This is a
finite feasibility test, not an election implementation.
