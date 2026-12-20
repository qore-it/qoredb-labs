# D072 · What does the new responder know?

Primary sources reviewed 2026-12-20 for the [causal study](causal-protocol.md).
No published timing or safety proof transfers to this experiment.

| Work | Mechanism to test | Boundary |
|---|---|---|
| [Howard, Malkhi and Spiegelman, *Flexible Paxos*, OPODIS 2016 §§3, 5, 7](https://drops.dagstuhl.de/entities/document/10.4230/LIPIcs.OPODIS.2016.25) | Check the intersection of a recovery quorum with a prior acceptance quorum. Vary their responders, not just which reply disappears. | Intersection supplies a witness, not completeness of the witness's bytes. No reduction of QoreDB's majority requirement. |
| [Lamport, Malkhi and Zhou, *Vertical Paxos and Primary-Backup Replication*, PODC 2009 §§2–4](https://lamport.azurewebsites.net/pubs/vertical-paxos.pdf) | Separate finishing state transfer from enabling the new voter. Crash on either side of completion; compare activating before versus after transfer. | D072 has no configuration master. It rotates two responders within the **same** configuration of three; it does not replace a member. |
| [Ongaro and Ousterhout, *In Search of an Understandable Consensus Algorithm*, USENIX ATC 2014 §§5.4, 6](https://raft.github.io/raft.pdf) | Challenge a lone prior-term rival and the loss of the common voter. Never promote an old acceptance just by counting copies. | A change in membership would need its own safe transition. No joint-consensus or new leader-completeness proof is claimed. |
| [Kang et al., *HotStuff-1*, SIGMOD 2025 §3 and appendix A](https://doi.org/10.1145/3725308) | Separate reversible preparation from externally visible work. Keep speculative inputs private; test mismatched continuations and abandoned evidence. | Different fault model and quorum sizes. Only input features can move early here, not verdicts, user results or authority. |

The [D071 counterexamples](native-071.md) assumed a fixed pair.
With a change from AB to BC, A can retain an older acceptance for
one continuation while B and C accept another. If B disappears,
seeing two *different* values at A and C is not a majority for
either. The original term and selected prefix must travel with the
value, and C must have the preceding eight positions before it can
take on the next eight.
