# How much freedom can an arrival tile buy?

Labs `4f6b2e64`, 2026-12-30. [Ferry](ferry-protocol.md) with all
placement and verification costs on one [Slot bill](slot.md).
[Select](select-024.md) needed a known volume. Here **pay for naming
the volume**: keep arrival order between tiles but allow arbitrary
internal page assignment with a relative offset. Unlike [Line
sharing](line-share.md), a whole new tile may be written sequentially.

Test a literal 32-name sector with no extra ordinal, one through
four bytes of relative ordinal and a whole day. A `j`-byte offset
identifies at most `2^(8j)` positions. Use the largest whole number
of pages within that limit; charge the day's partial final tile and
all sector rounding. The whole-day case needs five bytes. Compare
the routing bound **giving away** the page pilot inside each tile
with the additional cost of constructing and retaining a real route.
Test the codec and offset boundaries without allocating a PB history.

Keep 24 B permanent slots, 104 B immutable outcomes, one paid fresh
index probe per new name, 3× ranges, the separate temporal read and
audit, one hot day, 20% reserve, one home and two cold sites missing,
growth and target readback, audit and weekly repair. Test both 2
and 10 PB, with and without the extra temporal obligation. Reuse the
same [triangle/star menu](spoke.md) for every compatible control;
hold each placement fixed across all failures. Include old stock,
the coexistence of both generations, temporary input reads and
permanent output. Distinguish continuous renewal from synchronized
bursts: compare a smooth full-rate conversion with at least one
explicit calendar's peak duty. Do not infer instant settlement,
read-free input, hardware timings or external resources. State the
paid cost or separate upper allowance for the route, transitions,
seals, search and retry hits. Expose finite limits and growth rules.

Prediction: wider landing tiles trade additional traffic for less
age-routing information. A counterexample to literal staging need
not exclude them. Stop at the first unpriced binding dependency,
not a more favorable service point. Emit `QOREDB_LANDING` with
schema, `protocol_sha256`, `synthetic:true`, `hardware_timing`,
`qualification_evidence`, `promotion`, `deployment_authorized`
false, and compare compact bytes in both profiles. Local generated
models only; no promotion or production authority.
