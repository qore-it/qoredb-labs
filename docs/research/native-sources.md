# D071 · Where can a read or a recovery start?

Targeted primary review, 2026-12-20. The [protocol](native-protocol.md)
tests a combination, not the novelty of any one ingredient. No source
timing or proof is a QoreDB result.

| Work | What to try | What not to assume |
|---|---|---|
| [Chen et al., Borges, SOSP ’26](https://doi.org/10.1145/3830418.3843906) | Couple a committed prefix with matching stream offsets. Bind a queryable index to the precise ordered change. | Shared-memory publication within a pod does not imply cross-site durability or give a reader permission to use a candidate. |
| [Luo et al., LazyLog, SOSP ’24](https://doi.org/10.1145/3694715.3695983) | Separate the work that can start with bytes from the work that needs a selected order. Test the next dependent read immediately. | Returning before the position is known moves waiting to the reader. Do not do this for QoreDB ACKs. |
| [Prasaad, Chandramouli and Kossmann, concurrent prefix recovery, SIGMOD ’19](https://doi.org/10.1145/3299869.3300090) | Search over which information actually needs checkpointing. Require an independently recoverable cut. | Per-session prefixes do not define the one domain order, or authorize loss of the client-visible tail. |
| [Riegger et al., MV-PBT, EDBT ’20](https://openproceedings.org/2020/conf/edbt/paper_108.pdf) | Keep visibility metadata near the route, so pruning does not require fetching all versions. | A candidate is neither a visible document nor a correct score. Movement and erasure are separate obligations. |
| [Yoo et al., RCC, preprint](https://arxiv.org/abs/2607.19697) | Keep speculative versions separate from exposure and count their failure paths. | Concurrent writers do not shorten a truly sequential caller. Cascading aborts and single-node evidence limit transfer. |

The [D070 review](lifecycle-sources.md) still governs log retention
and evidence loss. In particular, an applied in-memory pointer is
not a recovery anchor. Compare [D047](wave-order.md) and
[D048](file-order.md) at the same usable read coverage. D047 already
folds a previous proof into a successor; D048 already binds offsets
to outcomes. The separating question is whether the very same
protected bytes can support both responsibilities without another
owner/catalog installation or another eight positions of recovery.
