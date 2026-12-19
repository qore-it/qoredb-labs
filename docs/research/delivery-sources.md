# D067 · Evidence for moving bodies separately from votes

Targeted primary-source review, 2026-12-19. These are mechanisms to
compare, not transferable device prices or proof of novelty.

| Source | What changes in the comparison | What we do not import |
|---|---|---|
| [Ongaro and Ousterhout, Raft, Fig. 2, §§5.3–5.4, 7](https://raft.github.io/raft.pdf) | Keep direct replication as the control. Check the exact predecessor, durable state before a success response and the recovery obligation for a lagging member. | A snapshot is not permission to truncate domain history or skip indexed outcomes. |
| [Danezis et al., Narwhal and Tusk, §§3.1, 3.3, 4.1–4.2](https://arxiv.org/html/2105.11827v4) | Separate small references and independent body storage. Bound outstanding retrieval and retain the source until the receiver is done. | We do not have a Byzantine availability certificate, an agreed garbage collection round or advance knowledge of the next caller input. |
| [Autobahn, §§5.1, 5.2, 5.5.2 and Appendix A.4](https://arxiv.org/html/2401.10369v4) | Distinguish an ordering vote from a vote backed by local data. Explicitly test missing data and gap-free recovery. | Off-path synchronization after consensus does not meet our majority application requirement before ACK. |
| [Sei Giga preprint, §3.2, Proposition 3.1, Assumption 3.2 and Corollary 3.3](https://arxiv.org/html/2505.14914v4) | Test retrieval after delay, cancellation and turnover. A holder at certification is not evidence of future availability. | No perpetual source, borrowed quorum size or timer-based release. This is a preprint, not an independent validation. |

In QoreDB, Offer is already separate from Publish and LearnRun.
The latter two name a retained survey and accepted run respectively;
neither sends the full input again. Fetch can remove a transfer only
at **Offer** and only for a destination that does not request the
body. Reuse the original quorum and [recovery checks](dispatch-replay.md).
An alternative that saves bytes by letting a voter certify an unseen
body would change the contract, not improve this control.

## Before execution

The [frozen model](delivery-protocol.md) strengthens D066's sustained
load. The original 20,480 B per decision included no second body or
complete inspection sequence. Budget Guarded:2 at each sustained
rate, not just two flights out and back. This matters at 12,563
decisions/s: the 800,000,000 ns service allowance gives **63,679 ns**
per decision before the other charges. Keep 450 GB in 900 s, the
replacement week and the audit month.

For late loss the two arms have the same body work: two source passes,
three copies, three checks and three decodes. Pull sends two more
requests and two more envelopes (416 B), and needs another round trip.
With one early loss it can instead save one copy of B less 208 bytes.
The same policy must survive both. A zero-cost chooser knowing the
failure schedule cannot add a time fit if push always fits early
whenever it fits late, and is always cheaper in the late case.
Check these implications against the CPU and cold constraints too.

At 100 Gbit/s with 500 ns one-way flight, 500 ns per round of work
and a 32 µs protected step, this row leaves **9,123 ns** for all
body passes on push and **7,589 ns** on late pull. Even at 32 B/ns
those eleven passes cost 7,040 ns. Test source creation and independent
decoding before assuming a transport could supply the balance.
