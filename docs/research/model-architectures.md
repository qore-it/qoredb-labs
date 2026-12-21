# Model architectures, recursive reasoning, and where they can touch QoreDB

**Evidence checked:** 2026-12-11. This literature review did not train or
benchmark the proposed model families on QoreDB.
**Related:** [self-improvement](self-improvement.md),
[goal framework](../goal-framework.md) and [storage policy](../storage-policy.md).

The [master roadmap](../roadmap.md#development-tracks) separates research
methods from runtime optimisation. For the compression predictor's later
transfer test and the decision to retain the rule, see
[Domain 026](domain-026.md#transfer-of-the-learned-policy).

## Subsequent experiment: offline proposal generation

[D074](tournament-074.md) trained an eight-hidden-unit, fixed-point
autoregressive network to emit program instructions from a grammar.
Its input is the partial program and token position. Signed development
rewards update both weight layers. The network neither chooses live
storage actions nor scores its own proposals. It contributed two
unique structural signatures on this finite task set, but did not
outperform the constructive heuristic. This does not establish a
benefit for any language-model family below. The original review
and comparison table describe the earlier baseline.

[D075](obligations-075.md) exhausted a different, smaller grammar of
442 admissible recipes. There was no discovery gain available from
training on that same set. This says nothing about learned invention
in a larger language. Charge cold compilation and fallback even if a
learned generator proposes a compact runtime representation.

## 0. Coverage and verdict

The earlier note covered Titans, TTT and MIRAS along with agent memory and
evolution. This note adds RWKV-7, Mamba/Mamba-2, TRM/STRM and the independent
Mamba-2–TRM hybrid.

None is a default for QoreDB. The near-term runtime baseline is the
deterministic compression rule and the opt-in, Burn-trained linear
challenger in `crates/storage-ml`. The framework baseline is verified tasks
and costed comparisons in `crates/goals`.

## 1. Update-locus map

The systems are not interchangeable. What actually changes at inference or across runs is the first question to ask.

| Item | What changes | Locus | Persistence | Evidence status |
|---|---|---|---|---|
| **RWKV-7** | Fixed-size recurrent state updated per token by a generalized delta rule with vector gating and in-context learning rate | Inference state | One sequence/context; state may be saved but is not durable learning | Paper + official code + released weights; no QoreDB evidence |
| **Mamba / Mamba-2** | Selective SSM state; Mamba-2 uses state-space duality for a faster core | Inference state | One sequence | Papers, official code and a controlled 8B comparison |
| **Titans** | Neural long-term-memory weights updated by surprise-weighted gradient during a sequence | Parametric test-time memory | One sequence/context | Preprint; architecture-scale LM evidence only |
| **MIRAS** | A design space for associative memory, attentional bias, retention and online memory learning | Test-time state update | One sequence | Preprint; sequence-model research |
| **TRM** | Recursive latent/answer updates through one tiny network, trained with deep supervision | Iterative latent solving | One inference episode; weights frozen | Paper + code (repo archived); independent critiques |
| **STRM** | Single state with multi-timescale exponential averages; slow-channel readout | Iterative latent solving | One inference episode; weights frozen | Nov-2026 preprint and author code; no independent replication found |
| **Mamba-2–TRM hybrid** | Replaces TRM's Transformer blocks with Mamba-2 + attention or MLP-t operators | Iterative latent solving | One inference episode; weights frozen | ICLR-2026 workshop paper; no official code found |
| **MemRL / Memento / ALMA** | Episodic values, skills, or memory-design code | Durable external memory | Durable | Covered in [self-improvement](self-improvement.md); not re-reviewed here |
| **DGM / SICA / ADRS** | Agent code, or evaluator code, or DB component code | Durable code/weights/evaluator | Durable | Covered in [self-improvement](self-improvement.md); benchmark-bound |
| **`storage-ml`** | Offline-trained linear LZ4 savings predictor; fixed artifact at serving | Durable artifact, not runtime learning | Durable | Implemented, opt-in and screening-only |
| **`crates/goals`** | No model update; holds evidence, holdout, cost and promotion decisions | Independent framework | Durable archive | Implemented; no scheduler |

## 2. What each line actually shows

### 2.1 RWKV-7 "Goose"

**Primary:** *RWKV-7 "Goose" with Expressive Dynamic State Evolution*, Bo Peng et al., arXiv:2503.14456 (v1 18 Mar 2025; v2 30 Mar 2025). Official repo: `github.com/BlinkDL/RWKV-LM`.

RWKV-7 is an attention-free RNN with fixed state and constant computation
per recurrent token step with respect to context length. The paper evaluates
general-purpose language models from 0.19B to 2.9B parameters. Its generalized
delta rule changes the recurrent memory during inference, not the base model
weights. A saved state is not evidence of learning that transfers across tasks.

The paper evaluates base models, not a tuned QoreDB assistant. Prompt and
kernel-precision sensitivity are reported limitations.

### 2.2 Mamba and Mamba-2

**Primary:** *Mamba: Linear-Time Sequence Modeling with Selective State Spaces*, Gu & Dao, arXiv:2312.00752 (v2 31 May 2024); *Transformers are SSMs: Generalized Models and Efficient Algorithms Through Structured State Space Duality*, Dao & Gu, arXiv:2405.21060 (ICML 2024). Official repo: `github.com/state-spaces/mamba`.

Mamba replaces attention with a selective SSM and reports linear scaling, 5× inference throughput over Transformers, and a 3B model that beats same-size Transformers and matches 2× Transformers on language. Mamba-2's SSD framework yields a core layer 2–8× faster than Mamba while remaining competitive. These are real architecture results with code.

The controlled 8B comparison, *An Empirical Study of Mamba-based Language
Models* (arXiv:2406.07887), shares authors with the architecture papers.
It reports that **pure SSMs match or exceed Transformers on many tasks but
lag on copying, in-context learning and long-context reasoning**. Its
Mamba-2 hybrid includes attention. "Attention-free" is an architecture
property, not a universal win.

### 2.3 Titans and MIRAS

**Primary:** *Titans: Learning to Memorize at Test Time*, arXiv:2501.00663 (31 Dec 2024); *It's All Connected: A Journey Through Test-Time Memorization, Attentional Bias, Retention, and Online Optimization* (MIRAS), arXiv:2504.13173 (17 Apr 2025).

Titans adds a neural long-term-memory module that learns during the sequence using surprise-weighted gradients, with decay/retention, plus attention as short-term memory. The paper reports 170M–760M-parameter language models, needle-in-a-haystack beyond 2M context, BABILong, time series and DNA. MIRAS generalises the design space (associative-memory architecture, attentional-bias objective, retention gate, memory-learning algorithm) and introduces Moneta/Yaad/Memora.

Both are **sequence-model research**. The memory is built from the sequence being processed; the papers do not demonstrate persistence across independent deployments or tasks, nor agent, code or database evidence. The detailed numbers are in [self-improvement §3.2](self-improvement.md#32-titans-and-miras).

### 2.4 TRM: recursive reasoning with a tiny network

**Primary:** *Less is More: Recursive Reasoning with Tiny Networks*, Alexia Jolicoeur-Martineau, arXiv:2510.04871 (6 Oct 2025). Code: `github.com/SamsungSAILMontreal/TinyRecursiveModels` (archived/read-only as of 2026-12-11).

TRM uses one 2-layer network with two states: a latent reasoning state `z` and an answer state `y`. It recursively updates `z` from `(x, y, z)`, then updates `y` from `(y, z)`, for up to 42 recursions on Sudoku, trained with deep supervision on roughly 1,000 examples plus 1,000 augmentations. The abstract reports **45% test accuracy on ARC-AGI-1 and 8% on ARC-AGI-2 with 7M parameters**; the results table gives 44.6%/7.8% for the attention variant, versus 40.3%/5.0% for the 27M HRM.

Two independent checks temper the headline. *Tiny Recursive Models on ARC-AGI-1: Inductive Biases, Identity Conditioning, and Test-Time Compute*, arXiv:2512.11847 (v2 8 Jan 2026), finds that a 1000-sample augmentation/voting pipeline adds about **11 Pass@1 points**, that replacing the puzzle ID with a blank or random token yields **zero accuracy**, and that most final accuracy is reached at the **first recursion step** with saturation after few latent updates — "shallow effective recursion." *Pretraining and Test-Time Training Budgets Matter for ARC*, arXiv:2610.13660 (BNAIC/BeNeLearn 2026), shows pass@2 rises with test-time-training budget and that TRM benefits much more from pretraining; architecture comparisons must be budget-matched.

**Verdict:** TRM is a real, parameter-efficient puzzle architecture. The 7M figure is not the cost of inference: tens of recursions (42 on Sudoku), heavy augmentation and, on ARC, 1000-sample voting are part of the reported result. It is not evidence of deep general reasoning, language ability, or database policy.

### 2.5 STRM: a simpler single-state TRM

**Primary:** *Simpler Tiny Recursive Models*, Torben Glass, Zhengxi Zhang, Paul Swoboda, arXiv:2611.23677 (18 Nov 2026). Code: `github.com/pawelswoboda/STRM` (created 12 Nov 2026; README uses the working title *Flat Recursive Reasoning*).

`STRM` here is the model in *Simpler Tiny Recursive Models* (Glass et al.); it is not a standard family and should not be expanded by guesswork. It is a single-state simplification of TRM, not an extension. It replaces TRM's two-state nested recursion with one state updated by a bank of parameter-free exponential moving averages at multiple timescales, reads out only the slow channels, and jitters the rate during training. At equal parameters and compute it reports +3.8 points on Sudoku-Extreme, +8.4 on PPBench, parity on Maze-Hard, and 50.0%/8.3% on ARC-AGI-1/2 versus TRM's 44.6%/7.8%.

The author repository exists, but the paper text still says code will be
released on acceptance. No independent replication was found. The result
is evidence about these puzzle benchmarks, not a new capability class.
More test-time segments improved reported accuracy, so cost still matters.

### 2.6 The Mamba-2–TRM hybrid

**Primary:** *Tiny Recursive Reasoning with Mamba-2 Attention Hybrid*, Wenlong Wang and Fergal Reid (Intercom), arXiv:2602.12078 (v1 12 Feb 2026; v2 13 Mar 2026). Published at the **ICLR 2026 Latent & Implicit Thinking Workshop**.

This is an **independent combination, not an official TRM variant**. It
keeps TRM's recursive schedule and replaces its blocks with either Mamba-2
plus attention (`TR-mamba2attn`) or Mamba-2 plus a transposed MLP
(`TR-mamba2mlpt`). Both provide bidirectional mixing; the main ARC result
uses the attention variant, not pure Mamba.

Reported: ARC-AGI-1 pass@2 **45.88% vs 43.88% (+2.0)**, pass@100 +4.75, pass@1 −0.25. But Sudoku is worse (66.5% vs 72.2% for attention; MLP-t reaches 87.4%), and Maze is 80.6% vs 60.8% with high checkpoint variance and the authors calling it preliminary. No official code was found in the paper or an exact-title repository search on 2026-12-11. This is a task-dependent operator study, not evidence that Mamba-2 improves recursive reasoning generally.

## 3. Three different claims, three different tests

| Claim | Question | What changes | Evidence in this review |
|---|---|---|---|
| **Recursive reasoning** | Can more computation on the same input improve the answer? | Latent state and/or answer; weights frozen | TRM/STRM/hybrid: puzzle-only; "deep" recursion is contested; gains depend on augmentation, voting and budget |
| **Continual learning** | Does experience persist across tasks or episodes? | Durable memory or weights | Titans/MIRAS/RWKV states are sequence/context-scoped; none of the reviewed architecture papers evaluates durable weight-level retention across tasks; MemRL/Memento are external memory, not weight CL |
| **Recursive self-improvement** | Does the improver itself improve across generations? | Code, evaluator, meta-policy | Only the coding-agent line in [self-improvement](self-improvement.md) (DGM/SICA/ADRS); benchmark-bound, expensive, safety-gated; no architecture paper here is RSI |

TRM and STRM **improve an answer**, not the learner. RWKV-7 and Mamba **change how a sequence is processed**, not how the model is improved. Titans/MIRAS **change memory during a sequence**, not across a product lifetime. None of these is recursive self-improvement.

The only deliberately evaluated **meta-policy/architecture updates** in this review are the ALMA/MemEvolve memory-design locus and the DGM/SICA/ADRS code/evaluator locus in [self-improvement](self-improvement.md); they are not implied by the architecture papers above.

## 4. Cost, scope, and evidence quality

**Parameters are not cost.** TRM's 7M parameters sit inside tens of recursions (42 on Sudoku), 1,000 augmentations per example and, on ARC, a 1000-sample voting pipeline; the official code README reports about 18 hours on one L40S for the smallest Sudoku experiment. The Mamba-2 hybrid's pass@K numbers come from an ARC pipeline with roughly 880 augmentations per test input. RWKV-7's constant per-token cost is real, but the model is 2.9B parameters and trained on 3.1T tokens. Mamba is linear-time, but the 8B study shows pure SSMs still lose on copying and in-context recall. Cost must be measured on the actual task, at equal budget.

**Puzzle benchmarks are not language benchmarks.** TRM/STRM/hybrid evidence is ARC-AGI, Sudoku-Extreme, Maze-Hard and PPBench: small, fixed, supervised, deterministic puzzle tasks. None of these papers evaluates language modelling, tool use, code, databases or storage. RWKV-7/Mamba/Titans/MIRAS are language/sequence models, but their evidence is language modelling and long-context recall, not database workloads. Neither group supports a claim about engine behaviour.

**A prototype is not an independently supported result.** TRM has public
code and independent analyses that qualify the headline. STRM has author
code and no independent replication found. The Mamba-2–TRM hybrid has a
workshop paper and no official code found.

## 5. Practical decision table: runtime Burn versus external framework agent

The two surfaces answer different questions. The runtime lane is a **bounded actor** with a finite action set, a known envelope and a deterministic fallback. The framework lane is an **open-ended research agent** that proposes changes but cannot certify them.

| Decision | Runtime Burn lane | External framework agent lane |
|---|---|---|
| **Problem shape** | One engine component; repeated numeric decision; known feature envelope; deterministic fallback | Multi-step research, code/docs changes, tools, unknown scope |
| **Required baseline** | EMA / linear / heuristic on the same features and cost | No-memory, similarity retrieval, or fixed prompt; the strongest simple gate |
| **Labels and oracle** | Programmatic labels from engine outcomes; exact oracle; no human judgment in the loop | Verified task labels and an independent verifier; controlled comparison |
| **Memory form** | Fixed artifact; no online weight updates at serving; versioned and rollbackable | Episodic/retrieval first; skills and prompts diffable; weights last |
| **Safety authority** | **No learned safety authority**; cannot weaken durability, ACK, integrity or on-disk format | No engine merge and no evaluator edit; sandbox and human gate |
| **Cost and latency** | Measure feature extraction and policy overhead on the serving CPU; start in shadow mode | Measure time and spend per independently accepted outcome |
| **Reversibility** | Versioned artifact, fail-closed load, instant fallback to the rule | Archive, diff, rollback, kill switch |
| **When sequence memory helps** | Only when ordering/long-range dependence is measured; a sequence model beats EMA/linear **and** a small GRU/attention baseline at equal parameter/compute on a sealed replay, with state reset per episode | Only after retrieval/skills/prompts saturate; never as the first move |
| **Kill test** | No gain over baseline, drift, unsafe action, or out-of-envelope input | No gain on sealed tasks, cost over cap, no transfer, or evaluator drift |
| **First comparisons** | **Rule vs linear/EMA**, not RWKV/Mamba/Titans | **Retrieval + verified tasks**, not weight training or self-evolution |

The current `storage-ml` crate trains a linear LZ4 savings predictor offline
with Burn and serves a finite dot product. A frame outside the learned
envelope uses the deterministic rule instead of an extrapolated prediction.
This is a **runtime decision**, not runtime learning.

The external lane must use the shipped `crates/goals` contract, not a second ledger: a model nominates; an audited runner supplies evidence; a verifier decides; holdouts are fresh per round; cost per independently accepted outcome is charged; rejected rounds are archived; there is no scheduler. **Do not train or evolve weights** unless a weight update beats retrieval, skills and prompt changes on a sealed holdout at lower cost, with the verifier and provenance controls already required by F0.

## 6. What would justify an experiment?

- **Recursive reasoning:** compare extra iterations with independent attempts
  at equal inference cost on a frozen verified task. Use a stopped or ablated
  solver to isolate the benefit of recursion.
- **Continual learning:** test whether retaining state across episodes
  improves unseen later tasks without regressing older tasks. Compare with
  reset state and retrieval. For runtime sequence policies, first test whether
  shuffling telemetry removes the gain over a rule or EMA.
- **Recursive self-improvement:** change the proposal or learning method
  itself, then compare several rounds against a fixed method with fresh
  holdouts and a frozen verifier. Keep each proposed method and its evidence
  versioned and reversible.

## 7. Source register

arXiv metadata and source repositories were checked on 2026-12-11. Reported
benchmark figures are from the cited papers, not QoreDB measurements.

| Source | Stable link | Verified | Status / scope |
|---|---|---|---|
| RWKV-7 "Goose" | https://arxiv.org/abs/2503.14456 | v1 18 Mar 2025; v2 30 Mar 2025 | arXiv preprint; 0.19B–2.9B LM, constant-state RNN |
| RWKV-LM repository | https://github.com/BlinkDL/RWKV-LM | active 2026-12-11 | Official code/weights; RWKV-8 is a design note |
| Mamba | https://arxiv.org/abs/2312.00752 | v2 31 May 2024 | arXiv preprint; selective SSM |
| Mamba-2 | https://arxiv.org/abs/2405.21060 | ICML 2024 | Peer-reviewed; SSD/Mamba-2 |
| Mamba 8B empirical study | https://arxiv.org/abs/2406.07887 | 12 Jun 2024 | NVIDIA controlled 8B comparison; overlapping authors |
| Mamba repository | https://github.com/state-spaces/mamba | active 2026-12-11 | Official code |
| Titans | https://arxiv.org/abs/2501.00663 | 31 Dec 2024 | arXiv preprint; test-time neural memory |
| MIRAS | https://arxiv.org/abs/2504.13173 | 17 Apr 2025 | arXiv preprint; memory design space |
| TRM | https://arxiv.org/abs/2510.04871 | 6 Oct 2025 | arXiv preprint; 7M puzzle solver |
| TRM repository | https://github.com/SamsungSAILMontreal/TinyRecursiveModels | archived/read-only 2026-12-11 | Official code; temporary archive notice |
| TRM independent analysis | https://arxiv.org/abs/2512.11847 | v2 8 Jan 2026 | Technical note; voting/ID/shallow-recursion critique |
| TRM budget study | https://arxiv.org/abs/2610.13660 | 9 Oct 2026 | BNAIC/BeNeLearn 2026; equal-budget comparison |
| STRM | https://arxiv.org/abs/2611.23677 | 18 Nov 2026 | arXiv preprint; single-state TRM variant |
| STRM repository | https://github.com/pawelswoboda/STRM | created 12 Nov 2026 | Author code; no independent replication |
| Mamba-2–TRM hybrid | https://arxiv.org/abs/2602.12078 | v1 12 Feb 2026; v2 13 Mar 2026 | ICLR 2026 workshop; no official code found |
| Sibling research note | [self-improvement.md](self-improvement.md) | evidence cut-off 2026-12-11 | Agentic loci, F0–F4/D0–D3, verifier evidence |
| Goal framework | [goal-framework.md](../goal-framework.md) | current | `crates/goals` roles, holdout, promotion, no scheduler |
| Storage policy | [storage-policy.md](../storage-policy.md) | current | Offline linear LZ4 policy; fail-closed serving |
