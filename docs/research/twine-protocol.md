# Twine: an exclusion rule scoped to the page just checked

Labs `78fcea9f`. [Folio](folio.md) requires paid exclusion, not a
new merge schedule. [Run labels](run-labels.md) and [Prefix route](prefix-route.md)
can assign nonmembers arbitrarily but rebuilding a global classifier
touches old names. Try a one-sided separation test **after** routing
to the old page. It cannot certify absence by itself.

Represent the exact suffix bytes as successive coefficients of a
polynomial over integers modulo 337, first byte most significant.
Find the first coordinate `a=0..336` where the new value differs
from every old value, storing `337a+value`. Verify the finite degree,
alphabet and page occupancy bound for 16, 24, 32, 40 high bits,
6/8-byte ordinals and 504 B of slots within 512 B. Count choice
bits, failed earlier coordinates, and the cost of reading the source.
Compare equality, single-byte and smaller-field controls. Exhibit
hard inputs, including members differing in disjoint coordinates.
No randomness, prediction or cryptographic assumption is needed.

Check the compositional invariant independently of [Needle](needle-protocol.md):
exhaust small finite universes, old page populations and possible
admissions with unrelated sources, repeated sources and destinations
that become sources. Compare every result to the full installed set,
including every absent name. Find a failing neighbour for wrong
priority and show what happens to route work with many diversions.
Do not infer constant resident work from a single storage read.

Prediction: a fixed-length predicate suffices for these geometries;
an earlier match cannot be displaced. Stop on any old member lost,
ambiguous scoped identity, unpriced state or zero-error failure.
Emit `QOREDB_TWINE` with schema, protocol SHA-256, synthetic true,
hardware_timing, promotion, qualification_evidence and
deployment_authorized false; match raw compact bytes across profiles.
