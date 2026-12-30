# Is the dispersion penalty just a bad ordering?

Follow-up to the [outage test](freeze-protocol.md). The consecutive
and bit-reversed traces are the same experiment under relabelling.
A selector that knows which of those traces it will face can change
the permutation. Do not infer an architectural limit from either.

* Keep **exactly** 40 distinct changes in each of 255 consecutive
  turns. Choose any 10,200 of 65,536 independently valued targets,
  change each once, in any balanced schedule. No extra filler, no
  unbounded decision widths. Other common scope and cut fields are
  fixed. Allow even a clairvoyant choice of header after the outage.
* Give the router the full 20,480 bits and 256 more information bits.
  Include any layout ID, learned selector, address permutation or
  other variable advice in that total. No hidden world-dependent state.
  Neither query target nor recorded pin is known at encoding time.
  Require one correct original holder for each. A cannot install
  suffix changes until after the tested loss. B may send any whole
  boundary answers to C, even in advance. Count every such answer.
* For each message count the number of targets it ever sends to C.
  Bound separately the possible changed sets and the assignment of
  first-change times within them. Verify inequalities with integer
  arithmetic, including an adjacent boundary, and cross-check the
  counting argument on small complete schedules. Ask if 10,200
  copies can possibly cover the whole family. If not, retain a
  conservative guaranteed lower bound rather than claiming optimality.
* Compare a known permutation on the easy traces with this adversarial
  bound. Do not generalize it to a pin-aware directory, relayed
  request, second contact, coded bases or delayed requalification.
  Stop optimizing the common message if it fails even offline.
