def checked [binary: path, args: list<string>] {
    let result = (run-external $binary ...$args | complete)
    if $result.exit_code != 0 {
        error make {msg: $"($binary) ($args.0) failed: ($result.stderr)"}
    }
    $result.stdout | from json
}

def read-cases [lab: path, mib: int] {
    let path = ($lab | path join $"($mib).json")
    if (ls $path | get 0.size) > 4mib {
        error make {msg: $"R01 report exceeds byte cap: ($path)"}
    }
    let report = (open --raw $path | from json)
    if $report.study != "qoredb-matched-recovery" or $report.claim != "none" or not $report.ok or ($report.sizes | length) != 1 {
        error make {msg: $"not a passing R01 screen: ($path)"}
    }
    let size = $report.sizes.0
    if $size.mib != $mib or $size.spec.batch_count != ($mib * 16) or $size.spec.entities != 16 or ($size.repeats | length) != 2 {
        error make {msg: $"R01 history, geometry or repetition count mismatch: ($path)"}
    }
    mut rows = []
    for repeat in $size.repeats {
        let raw_variants = $repeat.variants
        let variants = if ($raw_variants | describe | str starts-with "record") {
            $raw_variants | values
        } else {
            $raw_variants
        }
        if ($variants | length) != 6 {
            error make {msg: "R01 missing handoff variant"}
        }
        for variant in $variants {
            if not $variant.eligible or $variant.mode not-in [scan allocator_snapshot] or $variant.behavior not-in [clean kill staging] {
                error make {msg: "R01 refused handoff variant"}
            }
            let id = $"r01/($mib)/($repeat.repeat)/($variant.mode)/($variant.behavior)"
            let input = $"Did redb 4.4.0 enter full repair? History ($mib) MiB; repeat ($repeat.repeat); seed ($size.spec.seed); mode ($variant.mode); R01 handoff ($variant.behavior)."
            let expected = if $variant.open.full_repair_callbacks > 0 { "full" } else { "not_full" }
            $rows = ($rows | append {
                case_id: $id,
                input: $input,
                mode: $variant.mode,
                behavior: $variant.behavior,
                expected_answer: $expected,
            })
        }
    }
    $rows
}

def reference [dir: path, stage: string, rows: list, task: record, oracle: record] {
    let private = ($dir | path join $"($stage).reference.json")
    let public = ($dir | path join $"($stage).cases.json")
    {schema: "qoredb-goals/replay-reference/v2", task: $task, oracle: $oracle,
        cases: ($rows | select case_id input expected_answer)} | save $private
    $rows | select case_id input mode behavior | save $public
    {private: $private, public: $public}
}

def observation [binary: path, dir: path, refs: record, run: string, aware: bool, nominate: bool, task: record, oracle: record] {
    let answers = ($dir | path join $"($run).answers.json")
    let context = ($dir | path join $"($run).context.json")
    let evidence = ($dir | path join $"($run).evidence.json")
    let visible = (open $refs.public)
    let predictions = ($visible | each {|case|
        let answer = if $case.mode == "scan" and (not $aware or $case.behavior == "kill") { "full" } else { "not_full" }
        {case_id: $case.case_id, answer: $answer}
    })
    {schema: "qoredb-goals/replay-answers/v1", run_id: $run, answers: $predictions} | save $answers
    let profile = {
        schema: "qoredb-goals/replay-context/v1",
        run_id: $run,
        task: $task,
        runner: {name: "r01-exact-replay", version: "1", audited: true},
        environment: {profile: "r01-exact-replay-local", host: "local", cold_state: "warm", fs_sync: false},
        candidate: {name: (if $aware { "boundary-aware" } else { "mode-only" }), version: "1"},
        oracle: $oracle,
        reviewed: true,
        reference_digest: (open --raw $refs.private | hash sha256),
        cost_micro_usd: ($visible | length),
        charged: ["fixed-declared-replay-budget"],
    }
    (if $nominate { $profile | insert nomination_id "r01-boundary-aware" } else { $profile }) | save $context
    let observed = (checked $binary ["verify-replay" "--reference" $refs.private "--answers" $answers "--context" $context "--out" $evidence "--json"])
    {file: $evidence, report: $observed.report}
}

def main [lab: path, goals_binary: path] {
    let dir = ($lab | path join "replay")
    if ($dir | path exists) {
        error make {msg: "R01 replay requires a fresh replay directory"}
    }
    let small = (read-cases $lab 1)
    let holdout = ((read-cases $lab 8) | append (read-cases $lab 64))
    mkdir $dir
    let task = {task: "research.qoredb-r01", failure_family: "full-repair-classification"}
    let oracle = {name: "redb-full-repair-callback", version: "4.4.0-R01"}
    let seed_rows = (reference $dir "seed" $small $task $oracle)
    let fresh_rows = (reference $dir "heldout" $holdout $task $oracle)
    let seed = (observation $goals_binary $dir $seed_rows "seed" false false $task $oracle)
    let incumbent = (observation $goals_binary $dir $fresh_rows "incumbent" false false $task $oracle)
    let challenger = (observation $goals_binary $dir $fresh_rows "challenger" true true $task $oracle)
    let archive = ($dir | path join "archive")
    checked $goals_binary ["seed" "--profile" "research" "--archive" $archive "--evidence" $seed.file "--json"] | ignore
    let plan = ($dir | path join "nomination.json")
    {
        schema: "qoredb-goals/nomination/v1",
        id: "r01-boundary-aware",
        task: $task,
        model: {name: "predeclared-deterministic-rules", version: "1"},
        change: {ranking: "mode-plus-commit-boundary"},
        hypothesis: "The committed/clean-close boundary separates actual full repair from the mode label.",
        predicted_effect: {metric: "verified_case_fraction", direction: "up", minimum_relative: 0.01},
        training_case_digests: $seed.report.case_digests,
        holdout_case_digests: $incumbent.report.case_digests,
        memory_run_ids: ["seed"],
    } | save $plan
    let round = (checked $goals_binary ["round" "--profile" "research" "--archive" $archive "--nomination" $plan "--incumbent" $incumbent.file "--challenger" $challenger.file "--json"])
    {archive: $archive, holdout_cases: $incumbent.report.case_count, incumbent: $incumbent.report.accepted,
        challenger: $challenger.report.accepted, promoted: $round.decision.promoted, round: $round.run_id}
}
