# QoreDB project instructions

## Stay on the campaign

Start with [the campaign](docs/campaign.md). Name the decision, the smallest
evidence that can change it, and the stopping rule. Reuse trustworthy results
and update the campaign when the decision changes. For scale decisions, model
first, test the assumption most likely to change the design, and preserve the
product contracts. Extrapolate for planning, not qualification. Don't spend
another run on a question the current evidence or an unbuilt topology can't answer.

## Jujutsu handoff

Use `jj` for version control. After completing a todo list that changed
repository files, finish the handoff before reporting completion:

1. Run the relevant checks and inspect `jj status` and `jj diff`. Keep
   unrelated work separate without discarding it.
2. Describe the completed change with `jj describe -m "<meaningful description>"`.
3. Run `jj new`, then use `jj status` to confirm the new working change is
   empty and its parent is the change just described.

Read-only tasks do not require a new change. Do not push unless asked.
