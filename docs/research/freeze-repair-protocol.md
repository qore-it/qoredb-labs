# Serving again is not restored redundancy

The [first-change experiment](freeze-protocol.md) tests the split
state after B becomes unavailable. Copying C's suffix to A can make
A complete, but withdrawing an old serving grant does **not** make
it safe to delete the only other suffix, or protect the prefix.

Keep B unavailable. As a separate check require a verified complete
prefix **and** suffix on both A and C before switching to a new
redundant placement. Treat them as independent locations in the
model only. Transfer both missing directions, verify the resulting
files and identities, retain both copies and reissue the grant.
Withhold either transfer and substitute the original file for its
replacement. Require refusal of premature handback, continued exact
split reads before withdrawal and refusal of the old grant afterwards.
Compare every answer from A alone and C alone against the same oracle.
Do not issue new acknowledgements on the strength of a split read.

Count prefix and suffix bytes sent, written and checked, including
the duplicated boundary values. For two complete uncoded surviving
copies with no additional location, contrast perfect reuse of every
early copy with the actual whole-file rewrite. Test whether changing
the switch times can reduce the necessary total movement, or merely
move it earlier. A returning intact B, a different failure contract
or shared/coded content is a different model. No live replacement,
physical independence or recovery latency is established.
