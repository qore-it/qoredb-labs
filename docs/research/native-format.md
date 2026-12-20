# D071 · Frozen candidate encoding and selection

The [plan](native-plan.json) fixes input, prices and caps. This defines
the distinguishing implementation before running `native-order`.
Labels are not a vote. The comparison accepts only selected inputs
from the prior independently checked Complete history.

* A file is three contiguous transitions followed by one terminal
  seal. Each transition starts with `Q71R`, a byte for the voter
  (0 or 1), a byte for the policy (0, 8, 12, 16 or 255), the LE
  u32 inner byte count, then 64 lowercase hex bytes of SHA-256 over
  the preceding complete transition, or 64 ASCII zeroes at genesis.
* The inner bytes are the exact [D048](file-order.md) directory and
  padded inputs. Its first page contains the complete order and
  request directory, predecessor page digest, prior pair when
  applicable, configuration, term, head, per-input checks and key
  routes. Rejected and read-only transactions retain their exact
  inputs and verdicts. Do not write another document copy.
* Follow with a key count byte and ascending `(key: u8, length:
  u16 BE)` entries for every committed document. Length counts
  tokens, including duplicates. These feed *global* statistics,
  not just candidate statistics. Then encode eight groups in
  position order. Each group stores a width byte, u16 BE count and
  deduplicated, sorted high bits of SHA-256 for its terms, packed
  most significant bit first, low end padded with zero bits to
  a byte. Split on ASCII whitespace and lowercase ASCII. Width 0
  carries no signatures. Empty groups have zero width. Append the
  64 lowercase hex digest bytes of everything in this transition so
  far. Check the **regenerated** bytes, not just this digest.
* The final 136 bytes are `Q71S`, voter, policy, bytes 0 and 1,
  digest of the last complete transition, and final selected head
  digest. Reopen only with the independent anchor. The bounded
  recovery diagnostic accepts an explicitly known durable byte
  boundary and a checked donor. It never scans to infer a committed
  length. A partial extension above that boundary is not a decision.

## Selection objective

0 means scan, 8/12/16 are fixed fingerprint widths. For policy 255,
choose one of these widths **per transaction** under a 1,536-byte
aggregate signature cap per voter per eight positions. For each
nonempty group estimate read cost in units of 1/65,536 B:

```
scan        = canonical input bytes × 65,536
fingerprint = canonical input bytes × distinct prefixes × 2^(16 − width)
```

This is a uniform-miss estimate, not a learned query distribution.
Minimize the sum, then total packed bytes, then the lexicographic
width vector. Drop dominated partial allocations after each group:
lower cost at no more bytes cannot get worse under the same suffix.
The verifier instead enumerates all legal vectors and also computes
the fewest candidate groups an oracle knowing the final query set
could attain at the same cap. The 16-bit arm has a larger budget.

The live overlay is opt-in, term-local and gated by the ordinary
current authorization path. It accelerates complete first pages of
latest text queries, points and Follow only within proven coverage.
Historical or paginated reads outside that coverage use the checked
branch store. An overwrite, branch change or policy transition
retires this bounded accelerator. The detached archive is a closed
replay tool; it has no current authority.
