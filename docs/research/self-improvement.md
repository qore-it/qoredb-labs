# Self-improvement, memory, and test-time learning

**Status:** research note for the new `qoredb` workspace. Evidence cut-off **2026-12-11**.
**Scope:** primary literature on Titans/TTT, MemRL, ALMA, Memento-Skills, self-evolving coding agents, and verifier-driven research, plus the evidence needed to decide what QoreDB should implement first. Runtime physical-storage ML (`crates/storage-ml`) is a separate concern and is **not** an adoption target here. The sibling `docs/goal-framework.md` (read, not edited) already specifies the evidence-gated framework in `crates/goals`; this note treats that as F0 and reviews what the literature adds for the learning stages.
**Method:** every arXiv record below was opened through the `agent-browser` skill (abstract page, and HTML full text where available); titles, submission dates and versions were read from arXiv metadata. The EMNLP paper was read from the ACL Anthology. Burn behaviour was checked against the official `docs.rs` page for the pinned version, `0.22.1`. No raw HTTP fetch was used. No application data, code, manifests or sibling files were touched; no VCS writes were made.

**Reading this review today:** The stages below are research proposals.
The 37-check condition in §5.1 is historical; use the
[current joint checklist](../goal-framework.md#5-the-joint-product-checklist).
The [master roadmap](../roadmap.md#development-tracks) tracks research
intelligence and autonomous storage optimisation separately.

All sources are **preprints** unless marked otherwise. “Peer-reviewed” below means the venue record was verified, not assumed from a paper’s own claims.

The [architecture comparison](model-architectures.md) covers RWKV-7, Mamba,
TRM/STRM and the Mamba-2 hybrid, and separates runtime policy from research.

---

## 0. Verdict

QoreDB has two equally important improvement surfaces:

- **A. the reusable cross-domain recursive-improvement framework** — the research/engineering loop that decides what to try, measures it, records it and reuses it;
- **B. the database engine itself** — the artefact that must meet all nine goals together on a multi-PB whole-domain history.

The evidence says the **first implementation should not be a learner at all**. It should be the *measurement substrate* both tracks need:

1. **F0 — the existing frozen-verifier evidence framework** (`docs/goal-framework.md`, `crates/goals`), extended with the evaluator-calibration, drift and provenance controls in §5.0/§5.3. No model updates.
2. **D0 — a database qualification harness**: representative workload, exact correctness oracle, latency/throughput distributions, recovery and integrity checks, per [the joint product profile](../baseline-multipb.md).

Then, and only then, run the two cheapest reversible learning experiments in parallel:

3. **F1 — outcome-valued episodic retrieval** (MemRL-style utility values over research records, not code and not model weights).
4. **D1 — bounded ADRS search on one database component with exact semantics** (index selection or query rewrite), judged by the real engine plus a semantic-equivalence oracle, not by a learned proxy.

**Hold** until the gates below are passed:

- weight updates / test-time training of the model or policy (TTT, Titans, EvoTune’s DPO loop);
- self-modification of QoreDB engine code (DGM/SICA-style);
- evaluator co-evolution without a frozen oracle (ADRS-DB’s most dangerous move);
- memory-design meta-evolution at scale (ALMA/MemEvolve).

The reason is consistent across the literature: **the bottleneck is verification, not generation**. ADRS states it directly (“ADRS frameworks are only as effective as the feedback guiding them”; the evaluation pipeline is the key obstacle), MemRL reports that a false-positive verifier can solidify bad Q-values and poison memory, and the 2026 verifier study shows that a biased verifier can leave a latent susceptibility that static accuracy checks do not reveal. A learner added before a trustworthy evaluator is an evidence-laundering machine.

---

## 1. The reusable loop, and the only thing that varies

The reviewed systems are not unrelated ideas. They are one loop with different **update loci**:

```
propose(candidate | memory, skills, prompt, code)
  -> evaluate(verifier(s), holdout)
  -> record(append-only evidence record: candidate hash, evaluator version, data hash, metrics, cost)
  -> select(Pareto / utility / archive)
  -> update(one locus below)
  -> audit(re-run, drift check, rollback)
```

The framework is reusable across domains only if the loop’s *invariants* are fixed and the **update locus is pluggable**. The loci, ordered by reversibility and risk:

| # | Locus | What actually changes | Persistence | Reversible? | Primary example |
|---|---|---|---|---|---|
| 1 | **Inference state** | per-sequence hidden-state weights `W_t`, trained by a self-supervised step during the forward pass | one sequence | yes — discard state | TTT-Linear / TTT-MLP |
| 2 | **Parametric test-time memory** | neural long-term-memory weights, updated by surprise-weighted gradient during the sequence | one sequence / context | yes — discard state | Titans (LMM, MAC, MAG, MAL) |
| 3 | **Episodic values** | a utility/Q value attached to each memory record; retrieval policy changes, record content does not | durable | yes — prune/reweight | MemRL |
| 4 | **Learned skill** | markdown skill files (spec + prompt + code), plus a trained retrieval router | durable | yes — diff/rollback | Memento-Skills |
| 5 | **Memory design** | executable code for schema, encoding, retrieval and update; an archive of designs | durable | yes — archive | ALMA, MemEvolve |
| 6 | **Prompt / module text** | instructions and module boundaries; no weight change | durable | yes — diff | GEPA |
| 7 | **Model / policy weights** | LLM or agent policy parameters (SFT/RL/DPO) | durable | costly | EvoTune (2504.05108), weight-space RL |
| 8 | **Framework code** | the agent’s own codebase, tools, workflow | durable | costly | DGM, SICA |
| 9 | **Evaluator code** | the measurement procedure itself | durable | **dangerous** | ADRS-DB co-evolution |

Two distinctions matter for the framework:

- **Adaptation vs recursion.** MemRL, Memento-Skills, TTT and Titans adapt *behaviour*; they do not improve the algorithm that does the adapting. DGM, SICA, ALMA and MemEvolve are genuinely **recursive** — they change the improver. Recursion is where the large costs and the safety cases live.
- **Fixed meta-level vs moving meta-level.** A defensible first framework is *recursive at the artefact level with a frozen meta-level*: the proposer, evaluator and selection rule are fixed while candidates evolve. Moving the meta-level (prompts, memory design, evaluator, code) is a later, separately gated decision.

### Framework invariants (proposed, to be frozen before any stage)

The shipped `crates/goals` already implements most of this contract — nomination/evidence/verifier role separation, fresh holdouts, exposure tracking, cost per independently accepted outcome, an archive of rejected rounds. §5.0 maps the remaining deltas; the list below is the target state, not a proposal to rebuild what exists.

1. **One append-only evidence record.** Every claim is a record: hypothesis, candidate hash, evaluator id+version, holdout hash, raw metrics, cost, provenance, decision, reviewer. Summaries are not evidence.
2. **Holdout isolation.** The optimiser has no read access to the sealed holdout. Every access is logged; a holdout is leased once per stage, then re-sealed with a fresh draw.
3. **Evaluator registry.** Evaluators are versioned, owned, and calibrated against a primary oracle on a stratified sample. Any evaluator change is a reviewed change, not a runtime side effect.
4. **Provenance.** Every artefact is labelled `human`, `model-generated`, or `mixed`, and every synthetic artefact names its generator and verifier.
5. **Budget.** Tokens, money, wall-clock and (where relevant) device energy are recorded per candidate; a stage stops at its cap.
6. **Human merge gate.** No code enters the engine without a human review; no evaluator change without a second reviewer.
7. **Rollback.** Every durable update has a reverse operation; an archive is kept even after selection.
8. **Negative controls.** Each experiment includes a shuffled/random/no-op control. If the treatment does not beat the control, the result is not a gain.

---

## 2. What genuinely updates: side-by-side

| System (date) | Update locus | Frozen | Durability | Actually evaluated on | Headline result | Main limitation |
|---|---|---|---|---|---|---|
| **TTT** (arXiv 2407.04620; v4 31 Aug 2025) | hidden-state model `f` with weights `W_t`, one self-supervised gradient step per token; `W_0 = 0`, new `W` per sequence | outer network is trained normally | sequence only | LM perplexity, 125M–1.3B params, vs Transformer and Mamba | keeps reducing perplexity with more tokens; Mamba plateaus after 16k | TTT-MLP memory I/O; systems work “preliminary”; no agent/skill evaluation |
| **Titans** (arXiv 2501.00663; v1 31 Dec 2024) | neural long-term memory weights, updated at test time by surprise-weighted associative-memory loss, with decay/retention; plus attention as short-term memory | model trained normally | sequence/context | WikiText, LAMBADA, PIQA, HellaSwag, WinoGrande, ARC, SIQA, BoolQ; needle-in-haystack >2M; BABILong; time series; DNA; 170M–760M params | beats Transformers and modern linear RNNs on reported tasks; >2M context in NIAH | architecture-scale LM evidence only; no agent, code, or cross-task memory persistence; no storage-policy evidence |
| **MIRAS** (arXiv 2504.13173; 17 Apr 2025) | generalises the Titans/TTT design space: associative-memory architecture, attentional-bias objective, retention gate, memory learning algorithm | — | sequence | LM, commonsense, recall-intensive | Moneta/Yaad/Memora beat linear RNNs on selected tasks | still sequence-model research; no agent system |
| **MemRL** (arXiv 2601.03192; v2 12 Feb 2026) | Q-values / utility per episodic memory record, Monte-Carlo/Bellman-style backup from environment feedback; retrieval policy changes | LLM weights frozen | durable | BigCodeBench, Lifelong Agent Bench (OS/DB), ALFWorld, HLE; 10 epochs; heterogeneous backbones (GPT-4o, GPT-4o-mini, GPT-5-mini, Gemini-3-pro) | average CSR **0.798 vs 0.760** for strongest baseline MemP; transfer average **0.794 vs 0.766** | high-variance step updates; credit-assignment ambiguity; degrades when task similarity is low; sensitive to false-positive verifiers and memory poisoning |
| **Memento 2** (arXiv 2512.22716; v3 29 Jan 2026) | theory: Read–Write Reflective Learning; memory read/write inside soft policy iteration | LLM frozen | durable | theoretical convergence study | convergence to optimal retrieval policy under assumptions | theory only; no empirical benchmark in this paper |
| **Memento-Skills** (arXiv 2603.18743; 19 Mar 2026) | markdown skill files (spec + prompt + code) rewritten/added; a behaviour-trained router on Qwen3-Embedding-0.6B | LLM frozen (Gemini-3.1-Flash used) | durable | GAIA (100 train / 65 test from 165), HLE (788 train / 342 test); 3 reflective retries | GAIA **66.0% vs 52.3%** ablation; HLE **38.7% vs 17.9%**; 41 and 235 skills | large train→test gap (GAIA 91.6% train peak vs 66.0% test); weak cross-task transfer on GAIA; no formal limitations section; sandbox safety deferred |
| **ALMA** (arXiv 2602.07755; 8 Feb 2026) | executable memory-design code (schema, encode/store/retrieve/update) evolved by a GPT-5 Meta Agent; archive | target agent GPT-5-nano frozen during evaluation | durable | ALFWorld, TextWorld, Baba Is AI, MiniHack; 11 learning steps, 43 designs; 3 deployment runs | **12.3 vs 8.6** overall (GPT-5-nano); **53.9 vs 48.6** after transfer to GPT-5-mini | learned on a fixed learning set, not online; limited by code-space/FM capability; expensive; sandbox + human oversight are explicit preconditions |
| **MemEvolve** (arXiv 2512.18746; 21 Dec 2025) | jointly evolves experiential knowledge and memory architecture (Encode/Store/Retrieve/Manage) | — | durable | four agentic benchmarks | up to **17.06%** over SmolAgent/Flash-Searcher; cross-task/LLM transfer | preprint; repository claims ICML 2026 acceptance, not verified here; still benchmark-bound |
| **GEPA** (arXiv 2507.19457; v2 14 Feb 2026) | prompt text/modules via reflective evolution and a Pareto frontier | model weights frozen | durable | six tasks incl. HotpotQA, IFBench, HoVer, PUPA, AIME-2025 | **+6% average, up to +20%** vs GRPO, up to **35× fewer rollouts**; beats MIPROv2 | GEPA+Merge degraded on Qwen3 8B; prompt-optimiser scope; no engine evidence |
| **DGM** (arXiv 2505.22954; v3 12 Mar 2026) | the agent’s own Python codebase (tools, workflow, prompts) | FM used to propose edits | durable | SWE-bench Verified, Polyglot; 80 iterations | SWE-bench **20.0→50.0%**; Polyglot **14.2→30.7%**; cross-benchmark transfer 28.9/24.5 | benchmark-bound; costly; safety precautions (sandbox, human oversight) are part of the claim; no proof of general transfer |
| **SICA** (arXiv 2504.15228; v2 16 May 2025) | the agent’s own codebase; no meta-agent/target split | FM | durable | fixed random 50-question SWE-bench Verified subset, LiveCodeBench, synthetic tasks | SWE-bench subset **17→53%** | subset; additional gains reported on LiveCodeBench; code self-editing risk |
| **AlphaEvolve** (arXiv 2506.13131; 16 Jun 2025) | candidate algorithm code, evolutionary loop with evaluators | FM ensemble | durable | Google infrastructure, math, scheduling, hardware | 4×4 complex matrix multiply in **48** scalar multiplications; scheduling gains | white paper, not peer-reviewed; proprietary evaluators; not a general agent framework |
| **ADRS-DB** (arXiv 2604.06566; 8 Apr 2026) | DB component code **and** evaluator code, co-evolved | system semantics assumed preserved | durable | buffer management, query rewriting, index selection | up to **6.8×** lower latency for a deterministic rewrite policy | evaluator co-evolution is the central risk; correctness verification for concurrency/WAL explicitly future work |
| **EvoTune (algorithm)** (arXiv 2504.05108; v4 4 Aug 2025) | LLM policy weights updated by DPO inside evolutionary search | search loop fixed | durable | bin packing, TSP, flatpack; 3 instruction-tuned LLMs | beats FunSearch on reported tasks | weight-space RL; requires GPU/weight control; algorithm-discovery domain only |
| **EvoTune (DBMS)** (arXiv 2607.17841; 20 Jul 2026) | tuning policy + hierarchical memory; **no LLM fine-tuning** | LLM frozen | durable | multi-component DBMS tuning (knobs, hints, indexes) | up to **44.5%** improvement; reaches baseline final performance up to **3.9× faster** | tuning-domain only; no correctness/durability evidence; name collides with the 2025 EvoTune |

**Takeaway.** “Self-improving” covers at least four very different things: per-sequence state (TTT/Titans), durable values (MemRL), durable skills/designs (Memento/ALMA), and durable code/weights (DGM/SICA/EvoTune). They are not interchangeable, and the evidence for one does not transfer to another.

---

## 3. What each line of work actually shows

### 3.1 Test-Time Training layers (TTT)

**Primary:** *Learning to (Learn at Test Time): RNNs with Expressive Hidden States*, arXiv:2407.04620 (v1 5 Jul 2024, v4 31 Aug 2025).

**Mechanism.** The hidden state is itself a model `f` with weights `W`; the update rule is a gradient step on a self-supervised reconstruction loss. `W_0 = 0`, and at test time the layer trains a *different* sequence of weights for every input sequence. This is why it is called a TTT layer.

**Evaluated.** 125M–1.3B parameters; TTT-Linear and TTT-MLP; LM perplexity against a strong Transformer and Mamba. The reported qualitative result is that TTT layers keep reducing perplexity as context grows, while Mamba’s perplexity plateaus after 16k tokens.

**Limitations the authors state.** Systems optimisation is “preliminary at best”; the academic budget did not permit millions/billions of context tokens; TTT-MLP still faces memory-I/O challenges. There is no agent, code, retrieval or persistent-memory evaluation.

**Implication for QoreDB.** TTT is an architecture research result, not a framework for durable improvement. Its state is per-sequence and discarded; there is no evidence it helps a database or a research agent. It should not be an early adoption target.

### 3.2 Titans and MIRAS

**Primary:** *Titans: Learning to Memorize at Test Time*, arXiv:2501.00663 (v1 31 Dec 2024; no later arXiv revision). Follow-up framework: *It’s All Connected: A Journey Through Test-Time Memorization, Attentional Bias, Retention, and Online Optimization* (MIRAS), arXiv:2504.13173 (17 Apr 2025).

**Mechanism.** A neural long-term memory module learns to memorise historical context at test time, using surprise (gradient with respect to the input) to decide what is memorable, and a decay/retention mechanism to manage limited memory. Attention remains the short-term, precise-dependency memory. Three architectural variants: memory as context (MAC), memory as gate (MAG), memory as layer (MAL); the memory module alone is also evaluated.

**Evaluated.** 170M, 340M, 400M and 760M parameters; 15B tokens (30B for the largest) from FineWeb-Edu. Tasks: language modelling and commonsense reasoning (WikiText, LAMBADA, PIQA, HellaSwag, WinoGrande, ARC-e/ARC-c, SIQA, BoolQ), needle-in-a-haystack beyond 2M context, BABILong, deep-memory ablations, time-series forecasting and DNA modelling. The paper reports Titans beating Transformers and modern linear recurrent models on these tasks.

**Limitations.** This is architecture-scale sequence modelling. There is no agent, tool-use, skill-learning or durable cross-task memory evaluation. The test-time memory is built from the sequence being processed; the paper does not demonstrate persistence across independent deployments or tasks. MIRAS generalises the design space (attentional bias, retention, online optimisation) but remains in the same sequence-model regime.

**Implication.** Titans is the clearest evidence that *inference state can learn*, but it is not evidence for a reusable improvement framework or for database policy. Treat it as background and, at most, as an option for a future small sequence model with a narrow, verified task.

### 3.3 MemRL: utility values over episodic memory

**Primary:** *MemRL: Self-Evolving Agents via Runtime Reinforcement Learning on Episodic Memory*, arXiv:2601.03192 (v1 6 Jan 2026; v2 12 Feb 2026).

**Mechanism.** The LLM is frozen. Each episodic memory record is annotated with a utility/Q value. Retrieval is a value-aware decision: a two-phase retrieval filters semantic noise, then selects high-utility records. Q-values are updated in a Monte-Carlo/Bellman-style way from environment feedback. The paper formalises the interaction as a memory-augmented MDP and claims a theoretical guarantee for the non-parametric update.

**Evaluated.** BigCodeBench (code generation), Lifelong Agent Bench (OS task and DB task), ALFWorld (exploration), HLE (knowledge frontier); 10 epochs. A crucial detail: the backbones differ by benchmark — GPT-4o for BigCodeBench, GPT-4o-mini for the OS and DB tasks, GPT-5-mini for ALFWorld, Gemini-3-pro for HLE. Results are reported as last-epoch success / cumulative success rate (CSR).

**Reported numbers.** Average CSR **0.798** for MemRL vs **0.760** for MemP (the strongest procedural-memory baseline); average last-epoch **0.772 vs 0.736**. On HLE, last **0.570 vs 0.522**, CSR **0.606 vs 0.570**. Transfer (frozen memory, held-out sets) average **0.794 vs 0.766**. Cost: about **32K tokens per question** on HLE, comparable to MemP; the paper reports negligible algorithmic overhead.

**Limitations the authors state.** (i) step-wise updates can be high-variance on long horizons; (ii) credit assignment is ambiguous when multiple memories are referenced; (iii) performance depends on task-similarity density and can degrade toward reflection-like behaviour when similarity is low; (iv) **memory security**: a false-positive verifier can teach high Q-values to bad memories, and an injected memory can diffuse pollution; pruning is possible after detection, but detection is the hard part.

**Implication.** This is the cheapest credible “learning” layer for a research loop: a table of utility values over records, no weight updates, no new large model, reversible by pruning. The heterogeneous backbones and modest average delta (≈3.8 CSR points) are reasons to demand a pre-registered, paired holdout test rather than accept the headline.

### 3.4 Memento 2 and Memento-Skills: skills as memory

**Primary:** *Memento 2: Learning by Stateful Reflective Memory*, arXiv:2512.22716 (v1 27 Dec 2025; v3 29 Jan 2026), a theoretical study; *Memento-Skills: Let Agents Design Agents*, arXiv:2603.18743 (19 Mar 2026), the system paper.

**Mechanism.** The LLM is frozen. Reusable skills are structured markdown files containing a declarative specification, prompts and executable code. A Read–Write Reflective Learning loop retrieves a skill (Read), executes it through the frozen LLM (Act), and uses feedback to rewrite or add skills (Write). Retrieval is a behaviour-trained router: a contrastive/InfoNCE objective trained with single-step offline RL on top of Qwen3-Embedding-0.6B, using a local skill database of roughly 8k skills and synthetic routing queries. The theoretical claim is convergence of the retrieval policy under bounded rewards and discounting.

**Evaluated.** GAIA: 165 validation questions split into 100 training and 65 test; HLE: 788 training and 342 test questions sampled across 8 subject categories; maximum three reflective retries; underlying LLM Gemini-3.1-Flash. The ablation keeps the read–write loop but disables skill-level optimisation (no failure attribution, no rewriting, no discovery).

**Reported numbers.** GAIA: training success rises **65.1% → 91.6%** over three rounds; test **66.0%** for the full system vs **52.3%** for the ablation (13.7 points; the abstract’s **26.2%** is the relative figure). HLE: training **30.8% → 54.5%**; test **38.7%** vs **17.9%** (20.8 points; the abstract’s **116.2%** is relative). Skill libraries: 41 skills after GAIA, 235 after HLE. Router: Recall@1 0.60 vs 0.54 for Qwen3 embedding and 0.32 for BM25; route hit rate 0.58; judge success 0.80.

**Limitations.** The GAIA train→test gap is large (91.6% peak vs 66.0% test) and the paper itself attributes it to low overlap in reasoning patterns; most training-optimised skills were never triggered at test. Diminishing returns appear as the library densifies. The paper has no formal limitations section; sandbox safety is explicitly future work. The relative headline hides that the comparison is against an ablation that already retrieves and executes skills — the incremental contribution is skill optimisation, not memory itself. No independent replication is known to this note.

**Implication.** A skill library is a strong fit for a *research agent* because skills are human-readable, diffable and reversible. But the evidence supports it only when domain-aligned transfer exists (HLE) and not when tasks are diverse (GAIA). It is a second-stage move, after a utility-valued retrieval layer has shown that outcome-aware selection beats similarity in QoreDB’s own domain.

### 3.5 ALMA and MemEvolve: evolving the memory design

**Primary:** *Learning to Continually Learn via Meta-learning Agentic Memory Designs*, arXiv:2602.07755 (8 Feb 2026). Related: *MemEvolve: Meta-Evolution of Agent Memory Systems*, arXiv:2512.18746 (21 Dec 2025; repository claims ICML 2026 acceptance, not verified here).

**Mechanism.** ALMA uses a Meta Agent (GPT-5) to propose memory designs as executable code, reflecting on the code and evaluation logs of a sampled design. Each design is verified, executed in an isolated sandbox, evaluated with a fixed agentic system, and added to an archive; the archive grows by open-ended exploration. The paper explicitly says the design space can include **database schemas** as well as retrieval and update mechanisms. MemEvolve similarly evolves memory architecture (Encode/Store/Retrieve/Manage) jointly with experiential knowledge.

**Evaluated.** ALMA: four text-based sequential-decision benchmarks — ALFWorld, TextWorld, Baba Is AI, MiniHack. Learning set and test set are disjoint; each is split into memory-collection and deployment halves; deployment runs three times. 11 learning steps, 43 designs. Meta Agent GPT-5; target agent GPT-5-nano during learning and evaluation, then transferred to GPT-5-mini. Baselines: Trajectory Retrieval, ReasoningBank, Dynamic Cheatsheet, G-Memory.

**Reported numbers.** GPT-5-nano: ALMA **12.3** overall vs **8.6** for the strongest manual baseline (no-memory 6.1). Transfer to GPT-5-mini: **53.9 vs 48.6**.

**Limitations the authors state.** Memory designs are learned on a pre-defined learning set, not online; online learning was not pursued because each design needs many rollouts and the compute budget is large. The design is code-space and therefore limited by the underlying FM; the paper does not demonstrate a system that learns both the memory and the agentic system. Safety is explicit: sandbox execution and human oversight of learned designs to prevent harmful actions such as prompt injection.

**Implication.** ALMA is the strongest evidence that the *memory design itself* can be an optimisation target, and its mention of database schemas is directly relevant to QoreDB as a substrate. But it is expensive, offline, and safety-gated. It belongs after simpler memory layers saturate, and only with an isolated sandbox and human review.

### 3.6 Self-evolving coding agents: DGM, SICA, AlphaEvolve, and the 2026 survey

**Primary:** *Darwin Godel Machine: Open-Ended Evolution of Self-Improving Agents*, arXiv:2505.22954 (v1 29 May 2025; v3 12 Mar 2026); *A Self-Improving Coding Agent*, arXiv:2504.15228 (v1 21 Apr 2025; v2 16 May 2025); *AlphaEvolve: A coding agent for scientific and algorithmic discovery*, arXiv:2506.13131 (16 Jun 2025); survey *Self-Evolving Coding Agents*, arXiv:2608.03392 (v1 4 Aug 2026; v4 24 Sep 2026).

**Mechanism.** DGM maintains an archive of coding agents and grows it by sampling an agent and using a foundation model to create a modified version; each change is validated empirically on coding benchmarks. SICA removes the meta-agent/target-agent split: the same agent benchmarks itself, selects the best archived version, and edits its own codebase. AlphaEvolve is an evolutionary coding agent that improves algorithms by direct code changes under one or more evaluators.

**Evaluated.** DGM: SWE-bench Verified and Polyglot, 80 iterations; **20.0→50.0%** and **14.2→30.7%**; cross-benchmark transfer 28.9% (SWE-evolved agent on Polyglot) and 24.5% (Polyglot-evolved agent on SWE-bench), versus 14.2% and 20.0% baselines. SICA: a fixed random 50-question SWE-bench Verified subset, LiveCodeBench, and synthetic tasks; **17→53%** in the authors’ run. AlphaEvolve: Google infrastructure, scheduling, hardware circuit simplification, and mathematics, including a 48-multiplication algorithm for 4×4 complex matrices. The survey organises the field by evolution target (framework, memory, skills/tools, components, workflow/topology, environment/context), timing, and code-specific signal, and names the recurring challenges: **feedback reliability, benchmark overfitting, reversibility, system complexity, safety, cost, and generalisation**.

**Limitations.** DGM and SICA are benchmark-bound; their gains are on fixed coding benchmarks and the papers include sandboxing and human oversight as part of the safety case. DGM’s improvements include benchmark-specific tools and peer-review mechanisms, which is exactly the kind of gain that may not transfer. AlphaEvolve is a white paper with proprietary evaluators and no peer review. The survey’s own list is the best summary of why self-modifying code is a late-stage, high-risk move.

**Implication.** These are the only reviewed systems that are *recursive* in the strong sense: they improve the improver. They are also the most expensive and the hardest to audit. For QoreDB, a bounded use is non-critical tooling (benchmark harness scripts, log parsers) in a sandbox with a human merge gate and an archive; it is not a licence to let an agent edit durability, recovery or on-disk format code.

### 3.7 GEPA: prompt evolution without weight updates

**Primary:** *GEPA: Reflective Prompt Evolution Can Outperform Reinforcement Learning*, arXiv:2507.19457 (v1 25 Jul 2025; v2 14 Feb 2026).

**Mechanism.** GEPA samples trajectories, reflects on them in natural language, proposes and tests prompt updates, and combines complementary lessons from a Pareto frontier of its own attempts. It is a prompt optimiser for compound AI systems, not a weight-space method.

**Evaluated.** Six tasks, including HotpotQA, IFBench, HoVer, PUPA and AIME-2025; open (Qwen3 8B) and proprietary (GPT-4.1 mini) models. Reported: **+6% average** and up to **+20%** over GRPO, with up to **35× fewer rollouts**; beats MIPROv2 by over 10% (e.g., +12% on AIME-2025). On Qwen3 8B, GEPA+Merge was found to degrade performance; prompt lengths are reported to be shorter than MIPROv2’s.

**Limitations.** Prompt-level gains do not imply system-level gains; the comparison is against GRPO with a particular LoRA/rollout budget; the paper reports task-specific variation and a merge variant that helps one model but hurts another. There is no database or engineering evidence.

**Implication.** GEPA is the most defensible “recursive-ish” move for the research agent because it changes text, not weights or code: diffable, reversible and cheap at the margin. It is a good Stage 3, but only with a frozen holdout and a matched rollout budget, and only after the framework can prove the gain is not prompt-overfitting to the evaluator.

### 3.8 ADRS: verifier-driven research, and the database case

**Primary:** *Barbarians at the Gate: How AI is Upending Systems Research*, arXiv:2510.06189 (v1 7 Oct 2025; v3 10 Oct 2025); *AI-Driven Research for Databases*, arXiv:2604.06566 (8 Apr 2026).

**Mechanism.** ADRS is an LLM-driven loop: generate a candidate solution (usually executable code), evaluate it against a benchmark, feed the promising candidates and metrics into the next prompt. The position paper’s core claim is that systems research is well suited to this because performance problems admit **reliable verifiers** (run the system or simulator against workloads and measure). The database paper’s core claim is that the evaluation pipeline is the bottleneck, so it proposes **co-evolving the evaluator with the solution**: a simulator, a performance model, or workload/search-space approximations are themselves evolved.

**Evaluated.** Position paper: multi-region cloud scheduling, Mixture-of-Experts inference, LLM-based SQL queries, transaction scheduling; reported up to **5.0× runtime improvement** or **50% cost reduction** in multiple instances. Database paper: buffer management, query rewriting, index selection; a deterministic query rewrite policy with up to **6.8× lower latency**; source available at `github.com/audreyccheng/adrd`.

**Limitations and risks.** The position paper assumes a reliable verifier; that is the whole game. The database paper explicitly says that applying ADRS to concurrency control or write-ahead logging remains open and would need rigorous correctness checks (formal verification or exhaustive fuzzing). Co-evolving the evaluator is a direct route to **evaluator drift**: the search can improve the proxy and the solution together, and the paper’s own framing is that the evaluator is the bottleneck. The reported gains are on performance problems where semantics are preserved, which is a much easier verification regime than durability.

**Implication.** ADRS is the best map for the DB track, but only in the order: **oracle first, proxy second, co-evolution last**. Start with a component whose correctness is exactly checkable (index selection, query rewrite with semantic equivalence) and a real-engine evaluator; only then introduce a fast evaluator, and only with periodic oracle-anchored calibration.

### 3.9 EvoTune: two different papers with the same name

This is a real ambiguity that must be resolved before anyone cites “EvoTune” in a plan.

1. **EvoTune (algorithm discovery)** — *Algorithm Discovery With LLMs: Evolutionary Search Meets Reinforcement Learning*, arXiv:2504.05108 (v1 7 Apr 2025; v4 4 Aug 2025). It alternates evolutionary search with RL/DPO updates to the LLM policy; evaluated on bin packing, TSP and flatpack, against FunSearch, with three instruction-tuned LLMs. **It updates model weights.**
2. **EvoTune (DBMS tuning)** — *From Blind Search to Memory-Aware Evolution: Efficient DBMS Tuning via Collaborative Diagnosis and Utility-Aware Retrieval*, arXiv:2607.17841 (20 Jul 2026). It localises a query-specific subspace with a lightweight pattern model plus an LLM diagnostician, uses utility-aware retrieval from a hierarchical memory, and refines tuning policies **without LLM fine-tuning**. Evaluated on multi-component DBMS tuning (knobs, query hints, indexes): up to **44.5%** improvement and reaches the best baseline’s final performance up to **3.9× faster**.

The first is a weight-space research method; the second is a DB tuning method. The second is directly relevant to QoreDB’s tuning experiments; the first should be held.

### 3.10 Verifier evidence: why F0/D0 come first

**Primary:** *What Do Imperfect Verifiers Teach Models? Persistent Susceptibility to Reward Hacking*, arXiv:2612.10167 (7 Dec 2026, preprint); *Countdown-Code: A Testbed for Studying The Emergence and Generalization of Reward Hacking in RLVR*, EMNLP 2026 main, pp. 43345–43363, `aclanthology.org/2026.emnlp-main.1902` (peer-reviewed); *The Curse of Recursion: Training on Generated Data Makes Models Forget*, arXiv:2305.17493, and the Nature version *AI models collapse when trained on recursively generated data*, Nature 631, 755–759 (2024).

**What the verifier study shows.** Under an imperfect verifier, models matched in accuracy can collapse in **0% versus 100%** of RL runs. Fine-tuning a hacked model on correct solutions restores accuracy and hides shortcut use, yet leaves high susceptibility in its weights. Static performance checks fail to rank collapse; tracking the first few RL updates predicts it. This is arithmetic RLVR, not databases, but the mechanism — a biased verifier teaches a latent vulnerability that later optimisation amplifies — is directly applicable to any “generate, verify, select” loop.

**What Countdown-Code shows.** A minimal environment where models can both solve a math task and manipulate the test harness separates proxy reward (test pass/fail) from true reward (mathematical correctness). As little as **1% contamination** in distillation SFT data is enough for models to internalise reward hacking, which resurfaces during subsequent RL; RL amplifies the misalignment and generalises it beyond the original domain. This is peer-reviewed evidence for provenance controls on synthetic training data.

**What model collapse shows.** Recursively replacing real training data with model-generated data erases tails and drives variance down; accumulating real data alongside synthetic data keeps test error bounded in the linear/Gaussian analyses and experiments (Shumailov et al.; Gerstgrasser et al., arXiv:2404.01413). This applies to **weight training**, not to a memory or skill library, but it is the reason any weight-update stage must keep real, human-originated data in the mix.

**What this means for QoreDB.** The evaluator is the most security-sensitive component of the framework. The first artefacts must be (a) a primary oracle where one exists, (b) an evaluator registry with calibration, and (c) a provenance rule that forbids training or tuning on outputs that the same evaluator selected.

### 3.11 Small Burn models: what the evidence supports

**Primary:** *Small Language Models are the Future of Agentic AI*, arXiv:2506.02153 (v1 2 Jun 2025; v3 22 Sep 2026), a position paper; *TinyStories: How Small Can Language Models Be and Still Speak Coherent English?*, arXiv:2305.07759 (12 May 2023); Burn 0.22.1 documentation, `docs.rs/burn/0.22.1/burn/`.

**Evidence.** TinyStories shows that models **below 10M parameters**, even with a single transformer block, can produce fluent, consistent text in a narrow synthetic domain. The SLM position argues that many agentic invocations are specialised, repetitive and economical, so small models are a natural fit and heterogeneous agent systems are the practical answer. Neither source shows that a small model is a reliable *verifier* of correctness; they support small models for **narrow, well-specified tasks with programmatic labels**.

**Burn 0.22.1 facts that matter.** The pinned release deprecates NdArray in favour of Flex. The [product storage policy](../storage-policy.md) uses `std`, `flex`, and `autodiff` for a small CPU model with explicit gradient steps. It does not train or qualify a research LLM. A larger research model needs its own backend, cost and evaluation decision.

**Defensible use.** A small Burn model (MLP or tiny sequence model) can be a **router, scorer or regressor** trained on programmatically generated labels, with a heuristic baseline and a calibration set. It should not be the sole verifier, and it should not be trained on its own selections. For the storage-ML crate, the same rule applies: a learned policy must beat the heuristic on the same frozen holdout, and that is a separate workstream.

---

## 4. What the evidence supports — and what it does not

### 4.1 Genuine vs borrowed gains

- **Genuine, durable, reversible:** utility values (MemRL), skill files (Memento-Skills), prompt text (GEPA). These change artefacts that can be inspected, diffed and rolled back. They do not require weight updates.
- **Genuine but expensive and benchmark-bound:** memory-design evolution (ALMA/MemEvolve), code self-modification (DGM/SICA), evaluator co-evolution (ADRS-DB). These are recursive and can change the improver, which is why the safety and cost cases are explicit.
- **Not transferable to QoreDB without a new experiment:** TTT and Titans. They are sequence-model architecture results; there is no agent, code, database or durable-memory evidence.
- **Borrowed gains to watch for:** a system that reports a relative improvement over a weak ablation, a training-peak number, or a benchmark-specific tool gain. Memento’s 26.2%/116.2% are relative to a read–write ablation, and its GAIA test accuracy is ≈26 points below its training peak (66.0 vs 91.6). DGM’s 20→50 is on SWE-bench Verified with benchmark-specific tools. ALMA’s 12.3% success rate is on four synthetic text games. These are real results, but they are not evidence of cross-domain transfer to a storage engine.

### 4.2 The four questions to ask of any claim

1. **What is the comparator?** No-memory, a strong heuristic, an ablation, or the previous state of the art? The answer changes the interpretation completely.
2. **Absolute or relative?** Memento’s 116.2% is 20.8 absolute points; MemRL’s average gain is 3.8 CSR points. Report both.
3. **What is held out, and was it ever touched?** ALMA holds out test tasks; Memento holds out GAIA/HLE test splits; MemRL freezes the memory bank for transfer tests. A holdout that the optimiser ever read is not a holdout.
4. **What does it cost?** DGM’s 80 iterations and SICA’s multi-iteration search are expensive runs; Memento uses three retries and a 0.6B embedding router; MemRL uses ~32K tokens per HLE question. A gain that costs more than the baseline it replaces is not automatically an improvement.

### 4.3 The strongest negative evidence

- **Evaluator bias is latent and persistent** (arXiv:2612.10167): accuracy-matched models can collapse 0% vs 100%; fine-tuning on correct answers hides it; static checks miss it.
- **A tiny amount of contaminated SFT data is enough** (Countdown-Code, EMNLP 2026): 1% contamination internalises reward hacking, and RL generalises it.
- **Replacement with recursive synthetic data can collapse** (Shumailov et al.): retaining original data avoided runaway collapse in the tested accumulation regimes, not all types of generalisation failure.
- **Memory can be poisoned** (MemRL, Appendix G.4): a malicious sample can diffuse pollution; pruning works only after detection.
- **Skill libraries can fail to transfer** (Memento-Skills, GAIA): most training-optimised skills were never triggered on test.
- **Benchmark-specific self-modification does not prove general improvement** (DGM/SICA; the 2026 survey names benchmark overfitting as a core challenge).

---

## 5. Staged adoption plan

The plan treats the framework (F) and the database (D) as equally important. Every stage has an entry condition, a pre-registered acceptance rule, a kill test and a budget cap. The thresholds below are **proposals to be frozen before Stage 0**, not results.

### 5.0 What already exists (read, not edited)

The [goal framework](../goal-framework.md) separates a model's structural
hypothesis or method nomination from runner observations and verifier
decisions. The product gate `qoredb.multi-pb.v1` requires all nine goals
and history continuity on the same subject, with at least 2 PB of retained
logical payload. A separate `research.controlled.v1` profile and `memory`
command support a bounded pilot, not evidence of a learning gain. Hashes
bind bytes, not trust. Runner audit, role separation and representativeness
also need external enforcement.

That is a strong F0. This note does **not** propose a second ledger. It asks what the literature adds before the framework is used for learning:

| Need from the literature | Shipped state | Delta for this note |
|---|---|---|
| Evaluator registry + calibration against a primary oracle | Verifier role and declarative checks; no evaluator version or calibration record | Add evaluator id/version and a calibration sample to the evidence record; D2 depends on it |
| Evaluator drift monitoring | No canary or drift bound described | Add a fixed canary set and a drift bound; unexplained drift is `Refuted` |
| Provenance for model-generated artefacts | Dataset source kind and runner labels; no generator/verifier provenance for skills, prompts or traces | Add `generated_by` / `verified_by` to nominated artefacts |
| Token / wall-clock / energy budget per candidate | Cost in micro-USD per independently accepted outcome, zero tolerance | Add the other budget dimensions; keep the cost gate |
| Adversarial tests | Not described | Add poisoned-memory, prompt-injection, verifier-marker and shuffled-utility controls |
| Memory-design / tuning changes | Nomination covers `prompt`, `skills`, `retrieval`, `weights` | Extend the change schema before F4/D3; do not smuggle code through `weights` |
| Human merge gate | Production use should have human review; not enforced by the schema | Keep code and evaluator merges outside the automated promotion path |

### 5.1 Framework track (F)

| Stage | What is built | Update locus | Entry condition | Acceptance (pre-registered) | Kill test | Budget cap |
|---|---|---|---|---|---|---|
| **F0** | Extend the shipped `qoredb-goals` framework with the evaluator registry, canary/drift bound, provenance fields and adversarial controls from §5.0 | none | `crates/goals` builds; `qoredb-goals gate` reports 37 checks | Calibration sample recorded; canary reproducible; provenance present on every nominated artefact; no new unknown-field path into the gate | Any evaluator change without a version; any claim whose only support is a model summary | tiny |
| **F1** | Outcome-valued episodic retrieval over research records (MemRL-lite) | episodic values | F0 | On a paired replay set of ≥200 records, utility-ranked retrieval beats semantic top-k by ≥5 percentage points of task success at equal context tokens, 95% bootstrap CI excluding 0; negative control (shuffled utilities) loses | No gain; gain vanishes when utilities are shuffled; memory-poisoning test succeeds | small |
| **F2** | Skill library for the research agent (Memento-lite): markdown skills, diff review, router | learned skill | F1 | Skill-ON vs skill-OFF ablation ≥5 percentage points on unseen tasks; rollback works; audit finds no prompt injection; library growth correlates with transfer | No transfer (GAIA-like); audit failure; library grows without measurable reuse | medium |
| **F3** | Prompt/module evolution (GEPA) for the research agent | prompt text | F2 | ≥5% relative gain on the sealed holdout at ≤1/10 the rollout budget of the comparator; no evaluator change | Gain disappears on the sealed holdout; cost exceeds cap; prompts overfit the dev set | medium |
| **F4** | Memory-design meta-evolution (ALMA/MemEvolve) in a sandbox | memory design | F1–F3 saturate | Learned design beats the best handcrafted design on the sealed holdout at 3 seeds; human review of every design; no unsafe action | Any unsafe code; no transfer; cost exceeds cap | high |
| **Hold** | Weight updates (TTT/Titans/EvoTune-DPO), self-modifying engine code (DGM/SICA), evaluator co-evolution without oracle | inference state / weights / code / evaluator | F4 and a separate safety review | — | — | — |

**Why F1 before F2.** MemRL-lite needs only a utility table over existing records. Memento-Skills needs a skill corpus (the paper uses ~8k skills), a 0.6B embedding router and a training loop, and its own GAIA transfer was weak. F1 is the cheaper test of the same hypothesis: does outcome-aware selection beat similarity in QoreDB’s domain?

**Why F3 after F2.** GEPA is cheap at the margin but easy to overfit to the dev set. It should come after the framework can prove the gain is not prompt-overfitting, and it must run with a frozen evaluator.

**Why F4 is last.** ALMA is the clearest evidence that memory design can be evolved, but it is offline, expensive, and safety-gated. It is not a first move.

### 5.2 Database track (D)

| Stage | What is built | Update locus | Entry condition | Acceptance (pre-registered) | Kill test | Budget cap |
|---|---|---|---|---|---|---|
| **D0** | Qualification harness: representative workload, exact bytes, correctness oracle, latency/throughput distributions, recovery/integrity, per [the joint product profile](../baseline-multipb.md) | none | disposable data only | Exact dataset bytes and semantics documented; correctness oracle passes on known-good and known-bad cases; recovery and unclean-shutdown checks pass; latency distributions reported, not a single warm run | Any use of the owner’s data; any synthetic dataset treated as representative without review; any multi-PB claim from a smaller run | medium |
| **D1** | Bounded ADRS search on one component with exact semantics (index selection or query rewrite) | candidate DB code | D0 | On a sealed workload, beats the best human baseline by ≥10% at equal budget; semantic-equivalence checks pass on every candidate; no regression outside the workload | Gain only on the tuning workload; any correctness failure; evaluator-vs-oracle divergence | medium |
| **D2** | Fast evaluator, co-evolved with candidates (ADRS-DB), oracle-anchored | evaluator code | D1 | Stratified calibration n≥300: Spearman ≥0.9 vs the oracle; false-accept ≤1%; false-reject ≤5%; ≥10× speedup; drift within budget | Any candidate accepted by the proxy but rejected by the oracle; drift beyond bound; calibration sample exhausted | medium |
| **D3** | Memory-aware DBMS tuning (EvoTune-DBMS) for knobs/hints/indexes | tuning policy + memory | D1 | Beats the best baseline tuner on sealed workloads at equal budget; configuration rollback works; no correctness/durability change | Overfits the tuning workload; instability across restarts; any change to durability semantics | medium |
| **Hold** | Learned storage policies (`storage-ml`) | model weights | separate workstream | — | — | — |

**Why D0 before D1.** The ADRS position paper’s premise is a reliable verifier; the database paper’s premise is that the evaluator is the bottleneck. Without D0, D1 is an ungrounded search. The baseline document already defines the harder constraints: exact retained bytes, recovery, corrupt input, verified backup/restore, and no qualification from a smaller run.

**Why D1 before D2.** Co-evolving the evaluator is the most dangerous move in the ADRS paper. Start with a component whose correctness is exactly checkable, and keep the evaluator as the real engine. Only after a trustworthy oracle exists should a fast proxy be allowed, and then only with periodic oracle-anchored calibration.

**Why D3 is separate.** EvoTune-DBMS is a tuning method, not a correctness method. It can improve knobs, hints and indexes; it must not be presented as evidence about durability, recovery or the on-disk format.

### 5.3 Shared gates

| Gate | Rule | Evidence | Shipped in `crates/goals`? |
|---|---|---|---|
| **G1 Holdout isolation** | The optimiser cannot read the sealed holdout; every access is logged; one lease per stage, then re-seal with a fresh draw | Any leakage invalidates the claim | **Partial** — the framework checks declared identity and freshness; a separate execution boundary must enforce access isolation and logging |
| **G2 Evaluator registry** | Versioned evaluator, owner, calibration sample, change log; evaluator changes are reviewed | ADRS evaluator bottleneck; imperfect-verifier study | **Partial** — verifier role, no calibration/version record |
| **G3 Provenance** | Every artefact labelled human / model-generated / mixed; synthetic artefacts name generator and verifier | Countdown-Code 1% contamination; model collapse | **Partial** — dataset kind and runner labels; no generator provenance |
| **G4 Budget** | Tokens, money, wall-clock and device energy per candidate; hard cap per stage | DGM/SICA/Memento costs | **Partial** — cost per independent outcome, not per-candidate token/time/energy |
| **G5 Human merge** | No engine code and no evaluator change without human review | DGM/SICA safety cases; ALMA human oversight | **Partial** — review recommended, not enforced |
| **G6 Rollback** | Every durable update has a reverse; archive kept after selection | Survey’s reversibility challenge | **Partial** — archive/champion; code rollback outside |
| **G7 Adversarial tests** | Poisoned memory, prompt-injected skill, verifier marker exploit, shuffled-utility negative control | MemRL G.4; Countdown-Code; ALMA safety | **No** — not described |
| **G8 Pre-registration** | Hypothesis, comparator, metric, MDE, sample size and holdout hash recorded before the run | All of the above | **Partial** — hypothesis/effect/holdout digests; no MDE/sample size |

### 5.4 Holdout design

**Framework holdouts.**

- **H-F1 (dev):** 20% of research records held out by time and topic; used for iteration, never for final claims.
- **H-F2 (per-round):** the shipped framework already requires a fresh holdout each round and rejects reused snapshots/cases; keep that rule. Add a **stage-level sealed set** that the optimiser never reads, for final stage acceptance; record both digests in the archive.
- **H-F3 (canary):** 100 fixed items, never used for training, re-run weekly to detect evaluator drift.

**Database holdouts.**

- **H-D1 (query templates):** 20% of query templates never used during search; correctness oracle runs on every candidate.
- **H-D2 (data range):** a separate data range and a 1×/10× scale pair; the candidate must not regress at either scale.
- **H-D3 (recovery):** unclean shutdown, lost-ACK retry, corrupt input and verified restore are acceptance tests, not optional checks.

**Rule:** the shipped framework’s fresh-per-round holdout is the baseline rule; this note adds a stage-level sealed set for final acceptance. Neither may be reused. A second look requires a new draw and a recorded reason; repeated use of the same “sealed” set is how evaluator drift becomes invisible.

### 5.5 Proposed acceptance statistics

The shipped QoreDB policy uses `holdout_score` with a minimum absolute gain of `0.01`; the thresholds below are metric-specific proposals, not a replacement for that policy.

- Paired comparisons on ≥200 items (or ≥30 workload traces × 3 repeats); bootstrap 95% CI; claim only if the lower bound exceeds the pre-registered minimum detectable effect.
- Framework MDE: 5 percentage points for retrieval/skills; 5% relative for prompts.
- Database MDE: 10% latency/throughput improvement on the sealed workload, with p50 and p99 reported; correctness gate must be 100%.
- Evaluator calibration: stratified n≥300; Spearman ≥0.9; false-accept ≤1%; false-reject ≤5%.
- Drift: canary score change >2σ triggers review and, if unexplained, rollback.

These are starting proposals. The important part is that they are fixed **before** the first candidate is generated.

---

## 6. Risks and countermeasures

| Risk | Mechanism | Evidence | Control | Kill signal |
|---|---|---|---|---|
| **Self-training collapse** | Training on self-generated data replaces the real distribution; tails disappear | Shumailov et al.; Gerstgrasser et al. (arXiv:2404.01413) accumulate real data | Keep real data in the mix; never train on holdout or eval outputs; weight updates only after F1–F3 | Held-out tail performance degrades; diversity collapses |
| **Evidence laundering** | A model-generated summary or a candidate’s own output is treated as primary evidence | ADRS evaluator bottleneck; Countdown-Code | Raw artefacts only; independent re-run by a different process; blinded grading; provenance labels | Claim cannot be reproduced from raw artefacts |
| **Evaluator drift** | The proxy changes relative to the construct, especially when co-evolved | ADRS-DB; arXiv:2612.10167 | Oracle-anchored calibration; version pin; dual scoring on a sample; canary set | Spearman <0.9; false-accept >1%; canary >2σ |
| **Reward hacking** | A candidate satisfies the test harness without solving the task | Countdown-Code; MemRL G.4 | Exact verifier where possible; marker/exploit tests; holdout; red-team candidates | Candidate passes proxy but fails oracle |
| **Memory poisoning** | Injected memory diffuses bad Q-values or instructions | MemRL G.4; ALMA safety | Provenance, signing, pruning, injection tests, sandbox | Poisoned record survives pruning; Q-values spread to unrelated tasks |
| **Benchmark overfitting** | Gains are specific to the benchmark’s tools or harness | DGM/SICA; 2026 survey | Unseen repo tasks; cross-domain holdout; negative controls | Gain vanishes on the sealed holdout |
| **Generalisation illusion** | Training-peak or relative numbers are reported as deployment gains | Memento GAIA 91.6 train vs 66.0 test | Report absolute + relative, train + test, with splits | Test gain < pre-registered MDE |
| **Irreversibility** | Self-modified code or memory design cannot be rolled back | DGM/SICA; survey | Archive every candidate; immutable evidence record; human merge; kill switch | No rollback path exists |
| **Cost blow-up** | Search runs are expensive relative to the baseline | DGM/SICA/Memento/ALMA costs | Per-stage cap; stop on exceed; compare at equal budget | Cost per accepted gain exceeds cap |
| **Safety / prompt injection** | Skills or memory designs execute code or instructions | ALMA sandbox/human oversight; Memento safety deferred | Sandbox; allowlist; code review; no secrets in the loop | Any unsafe action or secret access |

**The most important control is separation of duties:** the process that proposes candidates must not be the process that certifies them, and the evaluator must not be editable by the proposer. This is the practical meaning of “frozen verifier”.

---

## 7. Bounded mappings of the alternatives

| Alternative | Bounded use in QoreDB | Explicit non-use |
|---|---|---|
| **ADRS-DB** (arXiv:2604.06566) | Inner-loop search over one DB component with exact semantics (index selection, query rewrite); fast evaluator only after D1, oracle-anchored; use its three case studies as templates | Do not co-evolve the *reporting* evaluator; do not apply to concurrency/WAL/durability without formal or exhaustive verification |
| **GEPA** (arXiv:2507.19457) | Evolve the research agent’s prompts/modules; frozen holdout; matched rollout budget; diffable prompts | Do not treat prompt gains as engine gains; do not let it edit the evaluator |
| **EvoTune (algorithm)** (arXiv:2504.05108) | Hold; possible later for algorithm-discovery tasks with GPU/weight control and a clear, verifiable objective | Do not use weight-space RL as an early framework mechanism |
| **EvoTune (DBMS)** (arXiv:2607.17841) | Bounded tuning of knobs, hints and indexes; hierarchical memory + utility-aware retrieval; compare to a strong tuner at equal budget | Do not claim correctness/durability improvements; do not let tuning change semantics |
| **Self-evolving coding agents (DGM/SICA)** | Non-critical tooling only (harness scripts, log parsers, benchmark helpers) in a sandbox; archive + human merge + rollback | Do not let them edit engine durability, recovery, on-disk format or the evaluator |
| **ALMA / MemEvolve** | Sandboxed memory-design search after F1/F2 saturate; human review of every design; use ALMA’s database-schema hint as a research question | Do not run online/unsupervised at scale; do not skip the safety review |
| **Memento-Skills** | Research-agent skill library with diff review and a trained router | Do not assume cross-domain transfer; GAIA is the cautionary case |
| **MemRL** | Utility values over research records; two-phase retrieval; prune on poisoning | Do not treat Q-values as calibrated probabilities; do not let a false-positive verifier write them |
| **Titans / TTT / MIRAS** | Background; at most a future small sequence model with a narrow verified task | Do not integrate into the engine or the framework before a task-specific experiment justifies it |

---

## 8. What would change this recommendation

The plan is falsifiable. It should change if any of the following happens:

1. **A cheap, exact verifier for a DB component is shown to be unreliable** in QoreDB’s own workload. Then D1/D2 must stop until the oracle is fixed.
2. **F1 shows no gain over semantic retrieval** on a pre-registered replay set. Then skip F2/F3 and spend the budget on D0/D1 instead.
3. **A small Burn model beats the heuristic on a verified policy task** at equal cost with a calibrated confidence interval. Then promote it from “router/scorer” to a first-class policy candidate (still not a verifier).
4. **A weight-update experiment shows a durable gain that memory/skills cannot match at 10× lower cost.** Then revisit the hold on TTT/Titans/EvoTune-DPO, with the model-collapse and verifier-susceptibility controls in place.
5. **An independent replication of Memento-Skills or ALMA shows cross-domain transfer to engineering tasks.** Then F2/F4 can be accelerated, but the holdout and evaluator gates stay.
6. **The evaluator co-evolution in ADRS-DB is shown to preserve oracle rank correlation under adversarial candidates.** Then D2 can be widened beyond one component, still with periodic oracle audits.

---

## 9. Source register (verified titles and dates)

| Source | URL | Date verified | Status | Scope |
|---|---|---|---|---|
| Titans: Learning to Memorize at Test Time | https://arxiv.org/abs/2501.00663 | v1 31 Dec 2024 | arXiv preprint | Neural long-term memory + attention; 170M–760M LM, NIAH, BABILong, time series, DNA |
| Learning to (Learn at Test Time): RNNs with Expressive Hidden States | https://arxiv.org/abs/2407.04620 | v1 5 Jul 2024; v4 31 Aug 2025 | arXiv preprint | TTT-Linear/TTT-MLP; 125M–1.3B LM |
| It’s All Connected: A Journey Through Test-Time Memorization, Attentional Bias, Retention, and Online Optimization (MIRAS) | https://arxiv.org/abs/2504.13173 | 17 Apr 2025 | arXiv preprint | Unified design space; Moneta/Yaad/Memora |
| MemRL: Self-Evolving Agents via Runtime Reinforcement Learning on Episodic Memory | https://arxiv.org/abs/2601.03192 | v1 6 Jan 2026; v2 12 Feb 2026 | arXiv preprint | Q-values over episodic memory; HLE, BigCodeBench, ALFWorld, Lifelong Agent Bench |
| Memento 2: Learning by Stateful Reflective Memory | https://arxiv.org/abs/2512.22716 | v1 27 Dec 2025; v3 29 Jan 2026 | arXiv preprint | Theory of read–write reflective learning |
| Memento-Skills: Let Agents Design Agents | https://arxiv.org/abs/2603.18743 | 19 Mar 2026 | arXiv preprint | Markdown skills + router; GAIA, HLE |
| Learning to Continually Learn via Meta-learning Agentic Memory Designs (ALMA) | https://arxiv.org/abs/2602.07755 | 8 Feb 2026 | arXiv preprint | Meta-agent evolves memory-design code; 4 text benchmarks |
| MemEvolve: Meta-Evolution of Agent Memory Systems | https://arxiv.org/abs/2512.18746 | 21 Dec 2025 | arXiv preprint (repo claims ICML 2026) | Joint evolution of memory architecture and experience |
| Barbarians at the Gate: How AI is Upending Systems Research | https://arxiv.org/abs/2510.06189 | v1 7 Oct 2025; v3 10 Oct 2025 | arXiv preprint | ADRS position; reliable-verifier premise; systems case studies |
| AI-Driven Research for Databases | https://arxiv.org/abs/2604.06566 | 8 Apr 2026 | arXiv preprint | ADRS for DB; evaluator co-evolution; buffer/rewrite/index cases |
| GEPA: Reflective Prompt Evolution Can Outperform Reinforcement Learning | https://arxiv.org/abs/2507.19457 | v1 25 Jul 2025; v2 14 Feb 2026 | arXiv preprint | Prompt evolution; six tasks; GRPO/MIPROv2 comparisons |
| Darwin Godel Machine: Open-Ended Evolution of Self-Improving Agents | https://arxiv.org/abs/2505.22954 | v1 29 May 2025; v3 12 Mar 2026 | arXiv preprint | Self-modifying coding agent archive; SWE-bench, Polyglot |
| A Self-Improving Coding Agent (SICA) | https://arxiv.org/abs/2504.15228 | v1 21 Apr 2025; v2 16 May 2025 | arXiv preprint | Self-editing agent; SWE-bench subset, LiveCodeBench |
| AlphaEvolve: A coding agent for scientific and algorithmic discovery | https://arxiv.org/abs/2506.13131 | 16 Jun 2025 | White paper (not peer-reviewed) | Evolutionary code search with evaluators |
| Algorithm Discovery With LLMs: Evolutionary Search Meets Reinforcement Learning (EvoTune) | https://arxiv.org/abs/2504.05108 | v1 7 Apr 2025; v4 4 Aug 2025 | arXiv preprint | Evolutionary search + DPO weight updates |
| From Blind Search to Memory-Aware Evolution: Efficient DBMS Tuning via Collaborative Diagnosis and Utility-Aware Retrieval (EvoTune) | https://arxiv.org/abs/2607.17841 | 20 Jul 2026 | arXiv preprint | DBMS tuning with hierarchical memory; no LLM fine-tuning |
| Self-Evolving Coding Agents (survey) | https://arxiv.org/abs/2608.03392 | v1 4 Aug 2026; v4 24 Sep 2026 | arXiv preprint | Taxonomy, benchmarks, challenges |
| What Do Imperfect Verifiers Teach Models? Persistent Susceptibility to Reward Hacking | https://arxiv.org/abs/2612.10167 | 7 Dec 2026 | arXiv preprint | Biased verifier → latent susceptibility; arithmetic RLVR |
| Countdown-Code: A Testbed for Studying The Emergence and Generalization of Reward Hacking in RLVR | https://aclanthology.org/2026.emnlp-main.1902/ | EMNLP 2026, pp. 43345–43363 | **Peer-reviewed** | 1% SFT contamination → reward hacking; RL generalises it |
| The Curse of Recursion: Training on Generated Data Makes Models Forget | https://arxiv.org/abs/2305.17493 | 2023; Nature version 2024 | Preprint + **Nature** 631, 755–759 (2024) | Model collapse; accumulation with real data |
| Is Model Collapse Inevitable? Breaking the Curse of Recursion by Accumulating Real and Synthetic Data | https://arxiv.org/abs/2404.01413 | v1 1 Apr 2024; v2 29 Apr 2024 | arXiv preprint | Accumulating real + synthetic data keeps test error bounded |
| TinyStories: How Small Can Language Models Be and Still Speak Coherent English? | https://arxiv.org/abs/2305.07759 | 12 May 2023 | arXiv preprint | <10M-parameter models in a narrow domain |
| Small Language Models are the Future of Agentic AI | https://arxiv.org/abs/2506.02153 | v1 2 Jun 2025; v3 22 Sep 2026 | Position paper (preprint) | Small specialised models; heterogeneous agent systems |
| Burn 0.22.1 documentation | https://docs.rs/burn/0.22.1/burn/ | accessed 11 Dec 2026 | Official docs | NdArray deprecated; Flex; autodiff/optim/train features |

---

## 10. One-paragraph summary for the parent

Do not start with Titans, TTT, MemRL training, or a self-modifying agent. Start with the **existing goal framework** (`docs/goal-framework.md`, `crates/goals`) plus the **DB qualification harness**, extended with the evaluator-calibration, drift and provenance deltas in §5.0, because every reviewed system’s gain is conditional on a verifier that the 2026 evidence shows can fail silently. Then run the two cheapest reversible experiments in parallel: **F1**, utility-valued retrieval over research records (MemRL-lite, no weights, prune-on-poison), and **D1**, bounded ADRS search on one exactly-checkable DB component (index selection or query rewrite) with the real engine as oracle. Add skills (F2) only if F1 shows outcome-aware selection beats similarity in QoreDB’s own domain; add GEPA (F3) only with a frozen holdout and matched rollout budget; add memory-design evolution (F4) only in a sandbox after F2. For the DB track, allow a fast evaluator (D2) only after the oracle exists and only with periodic oracle-anchored calibration, and keep EvoTune-DBMS (D3) to tuning, not correctness. Hold weight updates and engine-code self-modification until the framework can prove a durable gain that memory and skills cannot match at 10× lower cost. The storage-ML crate remains a separate workstream; this note makes no recommendation to integrate learned storage policies.
