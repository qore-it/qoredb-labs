# Has this already been tried?

> **Archive lookup.** The search commands still read the historical
> catalog. The recording and review rules below explain the old findings;
> they are not a workflow for new product decisions.

Ask in Labs, for example: **“What ruled out whole-run receipt compaction,
and what would have to change?”** The lookup works across sessions and
all [seven tracks](research-tracks.md). It reads the public checkout
on every invocation. No server, model, chat history, index rebuild or
private archive is required.

From the Labs root, the commands below work in both Nushell and Bash:

```sh
cargo findings
cargo findings "retry misses"
cargo findings --track R5 --goal G07 --status pivot
cargo findings --id folio
cargo findings --review whole-run-receipt-compaction
cargo findings --docs "one behind"
cargo findings --status blocked --all --json
cargo findings --check
```

The review example **should exit 3**. The strongest tested whole-run
schedule already exceeded the weekly margin even with free merge inputs.
Try a different update unit or a paid way to exclude runs, not another
schedule over the same choices.

## Before starting an experiment

1. Read `cargo findings` for active plans. Search the mechanism, the
   binding constraint and the strongest control by several names, first
   **without** track filters. Then narrow by `--track`, `--goal`,
   `--status`, `--family` or `--id`. Filters intersect. Read the
   original reports, not just their summaries.
2. Use `--docs` for a second pass over the README and public Markdown
   under `docs/`, including the chronological verification record,
   unstructured studies, protocols, old counterexamples and earlier
   campaign entries. Matches are passages with path and line, **not**
   necessarily completed experiments. For a scoped design archive also
   follow [the existing decision workflow](goal-framework.md#architecture-decision-memory)
   in its permitted environment. Do not import private material here.
3. Use `--review FAMILY` across all tracks. A family is a stable slug
   naming the mechanism, not a track, person, release or parameter value.
   The command recognises IDs, titles and aliases and returns all
   records from matching families. If there is no exact identity it
   also flags related text matches. **3** means stop and inspect;
   **1** means invalid input or incomplete catalog. **0** with no
   match is not proof that an idea is new. Check narrower terms,
   published work and neighbouring families.
4. Reuse a result if the question is already answered. If another
   track has a plan, coordinate with its owner. Reopen only when a
   concrete new fact, mechanism, workload or failure assumption
   addresses the recorded `reopen_if` and could change the outcome.
   State where the cost moves, the required gain, the prediction and
   the stopping rule. A different name, model, team, date or fresh
   run of the old fixture is not such a change.

For elapsed-time decisions, check [host conditions](shared-host.md)
in the original evidence. Mark a comparison with uncontrolled
activity as attribution-limited, even when its raw pass or fail
was clear. Keep useful controls discoverable. [Examples](research/host-retrospective.md)
separate timing uncertainty from correctness and work bounds.

Search matches all supplied words, ignoring case and punctuation, with
a [small explicit vocabulary](../crates/goals/src/bin/findings/search.rs)
for variants such as retries/idempotency. Exact IDs and aliases rank
above mentions in report text. No scoring bonus for success. Text
defaults to six matches; use `--all`, `--limit N` or `--json` (all
by default). Reviews are never truncated. `--id` gives full text,
control, source and prior links. A family head is the latest linked
record, not a scientific endorsement.

## One file per new experiment

Before starting, add `docs/research/<id>-protocol.md` and a single
object in `docs/findings/<id>.json`. Example format only, **not** a
scheduled experiment:

```json
{
  "id": "page-local-receipts",
  "family": "whole-run-receipt-compaction",
  "title": "Replace individual receipt pages instead of entire cohorts",
  "tracks": ["R2", "R6"],
  "goals": ["G01", "G03", "G08"],
  "terms": ["retry directory", "negative coverage", "partial merge"],
  "control": "Folio's optimal whole-run schedule under the same outage",
  "prior": ["folio"],
  "changed_context": "The earlier bound assumes indivisible cohorts. Here a verified replacement may share unchanged pages; charge the new page map and old pins.",
  "plan": "docs/research/page-local-receipts-protocol.md",
  "disposition": "planned"
}
```

Use a new lowercase hyphenated ID. Always supply `prior` (empty only
for a new family with no relevant predecessor). Cite the current
same-family head, including **all** original heads if several were
imported, plus related findings from other families. `changed_context`
must identify what actually changed, not just copy the old reopening
test. Use the same family even across tracks. Run
`cargo findings --check` before execution. Plans are visible to others **in this
checkout**; separate workspaces need to share plans before dispatch.
This is not a distributed lock.

Close the same card in the same change as the evidence. Keep the
plan and prior links. Replace `planned` with `pivot`, `equivalent`,
`blocked`, `refine` or `control` (a retained baseline). Include:

* `finding`: decisive result, workload, evidence type, limits and
  counterexample, including a failed or inconclusive result.
* `reopen_if`: a specific condition that could change the decision.
* `source`: path to the distinct public Markdown report. Alternatively
  use `docs/research/<id>.json` for a published `qoredb-goals/design/v1`
  note. In that case omit `finding` and `reopen_if` on the card; the
  CLI reads them from the note and checks the control, disposition
  and frozen plan digest. It does not verify private evidence bytes.

Add a `##` section at the **top** of [verification.md](verification.md)
above the history boundary, with a standalone `Findings: page-local-receipts`
line (comma-separated IDs for joint work). Non-research entries use
`Infrastructure: <reason>` instead. Keep one integrator for shared
files. Refresh campaign and roadmap decisions as applicable. Run
`cargo findings --check` and query the ID before handoff. A cancelled
plan should be closed as `blocked` with the reason, not erased.

## What is covered

The initial catalog has **148 records**: 50 existing public design
notes read directly, 59 earlier architecture sections, 25 early
experiments and method studies, and 14 later records from D078 through
Folio. [Design labels](findings/designs.json) add search vocabulary
and track/goal associations, not a second copy of the evidence.
Keep the four historical arrays and the design label list for that
migration only. Later records use individual files. Historical labels
and reopening summaries are navigation aids; original evidence wins.

Numbers overlap. `D018` can find both the ordinary publication
architecture and the unrelated repair study. Use `--id arch-d018`
or `--id repair-018` to disambiguate. Architecture D060–D077 shares
the corresponding research records, with both locations attached.
Track `R4` is not methods study `R04`.

The [checker](../crates/goals/src/bin/findings/lineage.rs) rejects
unknown IDs, missing sources, incomplete verification links, reused
plans, competing or stale same-family histories and cyclic citations.
It checks structure, not the truth of a changed assumption or the
equivalence of every paraphrase. The operator must compare mechanisms.
No public result supplies permission, a qualification verdict, fresh
holdout labels or a production decision.
