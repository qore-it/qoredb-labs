def sole-message [session: string, kind: string] {
    let url = $"/api/session/($session)/message?type=($kind)&limit=8"
    let response = (^opencode api get $url | complete)
    if $response.exit_code != 0 {
        error make {msg: "could not read pilot response metadata"}
    }
    let page = ($response.stdout | from json)
    if ($page.data | length) != 1 {
        error make {msg: $"pilot requires exactly one ($kind) message"}
    }
    let next = ($page.cursor | get -o next)
    if $next != null {
        if not ($next =~ '^[A-Za-z0-9_=-]+$') {
            error make {msg: "unexpected response cursor encoding"}
        }
        let older = (^opencode api get $"($url)&cursor=($next)" | complete)
        if $older.exit_code != 0 or (($older.stdout | from json).data | length) != 0 {
            error make {msg: $"pilot requires exactly one ($kind) message"}
        }
    }
    $page.data.0
}

def main [session: string, run_id: string, out: path] {
    if not ($session =~ '^ses_[A-Za-z0-9]+$') {
        error make {msg: "expected the ID of a completed pilot subprocess"}
    }
    if ($out | path exists) {
        error make {msg: "receipt directory must not exist"}
    }
    let prompt = (sole-message $session user)
    if $prompt.type != "user" or (($prompt | get -o files | default []) | length) != 0 {
        error make {msg: "pilot requires a single text prompt without file attachments"}
    }
    let message = (sole-message $session assistant)
    if $message.type != "assistant" or $message.finish != "stop" or ($message | get -o error) != null {
        error make {msg: "pilot response did not succeed"}
    }
    let kinds = ($message.content | get type)
    if ($kinds | any {|kind| $kind not-in [text reasoning]}) {
        error make {msg: "extra tool or non-answer step violates the pilot budget"}
    }
    let text = ($message.content | where type == "text" | get text | str join)
    if ($text | encode utf-8 | bytes length) > 16384 {
        error make {msg: "pilot answer exceeds 16 KiB"}
    }
    let answer = ($text | from json)
    if $answer.schema != "qoredb-goals/replay-answers/v1" or $answer.run_id != $run_id {
        error make {msg: "pilot answer does not bind the declared run"}
    }
    if ($message | get -o model) == null or ($message | get -o tokens) == null or ($message | get -o cost) == null {
        error make {msg: "model identity or usage telemetry is unavailable"}
    }
    mkdir $out
    $text | save --raw ($out | path join "answers.json")
    {
        session: $session,
        run_id: $run_id,
        agent: $message.agent,
        model: $message.model,
        assistant_messages: 1,
        tool_steps: 0,
        prompt_bytes: ($prompt.text | encode utf-8 | bytes length),
        prompt_sha256: ($prompt.text | hash sha256),
        tokens: $message.tokens,
        cost_usd_reported: $message.cost,
        time: $message.time,
    } | save ($out | path join "usage.json")
}
