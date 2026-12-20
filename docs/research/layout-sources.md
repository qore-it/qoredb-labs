# D069 · What can actually be shared?

Targeted primary-source review on 2026-12-20 for the
[layout comparison](layout-protocol.md). No published performance
number or guarantee substitutes for the QoreDB test.

| Primary work | Consequence for the comparison | Boundary |
|---|---|---|
| [Pai, Druschel and Zwaenepoel, IO-Lite §§2.1–2.3, 2.9](https://www.usenix.org/conference/osdi-99/io-lite-unified-io-buffering-and-caching-system) | Keep immutable input ranges distinct from the mutable result directory. Tie evidence to content, length and ownership, not a reusable address. | Host-local reference counting and checksum reuse do not prove remote content, authorization or durable acceptance. |
| [Stamler et al., zIO §§3.1, 3.3](https://www.usenix.org/conference/osdi22/presentation/stamler) | Count the copy needed when an intermediate buffer cannot itself survive failure. Check exact readback after restart and include fallback costs. | No assumption of persistent memory, shared protection domains or free copying on reuse. |
| [Ongaro, *Consensus: Bridging Theory and Practice* §§4.1, 4.3, 6.4–6.4.1](https://web.stanford.edu/~ouster/cgi-bin/papers/OngaroPhD.pdf) | Require a new majority exchange after the caller arrives, at the selected applied head. Challenge an old leader and changed membership. | We retain QoreDB's own term, election and acceptance protocol. A fresh quorum alone does not check the actor or branch. No lease or bounded clock drift assumption. |
| [Panas, Ditto preprint §§2.1, 5](https://arxiv.org/abs/2610.00702) | Check configuration as well as position. A response from a former owner or a voter behind the intended cut cannot complete a new read. | A lease-free data path does not eliminate the cost of configuration changes or the need to wait for application. |

The proposed saving is not “zero copy.” Every receiving voter still
checks an independent copy. Only the canonical **input** portion can
be prepared by the issuer. A verdict is bound to the actual predecessor
by the accepting voter. The next caller must obtain a fresh answer;
sharing bytes gives that caller no rights.
