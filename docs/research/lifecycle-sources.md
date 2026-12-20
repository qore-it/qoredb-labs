# D070 · What survives the loss of the serving state?

Primary-source review, 2026-12-20. The [experiment](lifecycle-protocol.md)
borrows mechanisms and failure cases, not measured prices.

| Source | Design consequence | What does not transfer |
|---|---|---|
| [Shawger et al., XLL, NSDI ’26 §§3.4.3, 4.2.3, 5.4](https://www.usenix.org/system/files/nsdi26-shawger.pdf) | Log offsets can substitute for a second log only while the referenced entries and a recoverable applied position survive. Count each installation and fence reclamation behind durable coverage. | Local crash tests and filesystem ordering assumptions do not establish independent site survival, intact prefixes, or a right to discard domain history. |
| [Ongaro and Ousterhout, Raft extended version §§7, 9.2](https://raft.github.io/raft.pdf) | Carry configuration and the exact covered position through replacement. Try reopening a voter eight and sixteen positions behind. | A state snapshot alone does not preserve all historical cuts, transaction retries and branch rights. Log compaction is not an indefinite-history contract. |
| [Kekatos et al., *Sound Distributed Runtime Verification under Incomplete Evidence*, §§3–6, preprint](https://arxiv.org/abs/2611.32868) | A later sequence can expose a gap, but not a last missing observation. Require two known members for each planned window, an explicit check before drain, and an independently checked end. | No conclusion about global silence, liveness or a malicious observer from local monotone counters. The planned terminal check is work too. |
| [Haeberlen et al., PeerReview §§3.4, 4.4, 4.7, 4.11, 5.2](https://www.sigops.org/s/conferences/sosp/2007/papers/sosp118-haeberlen.pdf) | Reconstruct observable behavior independently and test altered traces, not just signed or hashed summaries. | This is not a network of independent witnesses. A local trace cannot attest completeness of unobserved events, timings or device traffic. |

The new distinction from [D048](../architecture.md#d048--read-an-indexed-outcome-log-without-reinstalling-it)
and [D068](online-068.md) is that the **ordinary serving tiles** can
survive reopen without postings. Their version rows still name actual
documents. An authorization check and an exact scan must replace the
omitted information; an incomplete scan cannot prove a miss.
This does not eliminate the cost of serving installation or move the
majority application barrier.
