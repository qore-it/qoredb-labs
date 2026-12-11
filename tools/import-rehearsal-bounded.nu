# Mandatory bounded launcher for tools/import-rehearsal.nu.
# GNU timeout enforces the whole process wall bound (deadline + 5 s KILL grace),
# not only the inner script's ex-post deadline check. Child stdout/stderr are
# preserved in log files and re-emitted so refusals stay visible.

def main [
    --work: path = ""
    --profile: path = "fixtures/import-rehearsal/synthetic-profile.json"
    --fixtures: path = "fixtures/import-rehearsal"
    --signoff: string = ""
    --qoredb: path = "target/release/qoredb"
    --import-plan: path = "target/release/qoredb-import-plan"
    --limit: int = 8
    --show-lines: int = 20
    --deadline-sec: int = 300
    --preflight
] {
    if $work == "" {
        {command: "import-rehearsal-bounded", verdict: "refused", error: {class: "work_missing", message: "--work is required"}} | to json --raw | print
        exit 1
    }
    if $deadline_sec <= 0 {
        {command: "import-rehearsal-bounded", verdict: "refused", error: {class: "usage_invalid", message: "--deadline-sec must be positive"}} | to json --raw | print
        exit 1
    }
    let existing = (^stat -c '%F' -- $work | complete)
    if $existing.exit_code == 0 {
        {command: "import-rehearsal-bounded", verdict: "refused", error: {class: "work_present", message: "work area already exists; use a fresh path"}} | to json --raw | print
        exit 1
    }
    let logs = $"($work).bounded-logs"
    let reserved = (^mkdir -m 0700 -- $logs | complete)
    if $reserved.exit_code != 0 {
        {command: "import-rehearsal-bounded", verdict: "refused", error: {class: "log_reservation_failed", message: ($reserved.stderr | str trim)}} | to json --raw | print
        exit 1
    }
    let script = (($env.CURRENT_FILE | path dirname | path join "import-rehearsal.nu") | into string)
    let nu_bin = (which nu | get path | first)
    let inner = ([$script "--work" ($work | into string) "--profile" ($profile | into string) "--fixtures" ($fixtures | into string) "--qoredb" ($qoredb | into string) "--import-plan" ($import_plan | into string) "--limit" ($limit | into string) "--show-lines" ($show_lines | into string) "--deadline-sec" ($deadline_sec | into string)])
    let args = if $signoff == "" { $inner } else { $inner | append ["--signoff" $signoff] }
    let final_args = if $preflight { $args | append "--preflight" } else { $args }
    let stdout_log = ($logs | path join "stdout.log")
    let stderr_log = ($logs | path join "stderr.log")
    let started = (date now)
    let run = (run-external "timeout" "--signal=TERM" "--kill-after=5s" $"($deadline_sec)s" $nu_bin ...$final_args | complete)
    let wall_ms = ((((date now) - $started) | into int) / 1000000)
    $run.stdout | save $stdout_log
    $run.stderr | save $stderr_log
    if ($run.exit_code in [124 137]) {
        {
            command: "import-rehearsal-bounded"
            verdict: "refused"
            error: {class: "deadline_exceeded", message: $"whole-process bound ($deadline_sec)s plus 5s kill grace expired"}
            deadline_sec: $deadline_sec
            inner_exit: $run.exit_code
            wall_ms: $wall_ms
            stdout_log: $stdout_log
            stderr_log: $stderr_log
            inner_stdout_bytes: (($run.stdout | into binary | length))
        } | to json --raw | print
        print -e ($run.stderr | str trim)
        exit 1
    }
    print -n $run.stdout
    print -e $run.stderr
    exit $run.exit_code
}
