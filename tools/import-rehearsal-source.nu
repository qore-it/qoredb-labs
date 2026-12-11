# Source validation and disposable synthetic export helpers for the rehearsal.
# Metadata (name, lstat type, size) and pinned manifest digests are checked
# before any chunk content is hashed or copied. Hashing is streamed through
# sha256sum; the rehearsal never loads a whole backup/store payload to hash it.

use ./import-rehearsal-run.nu *
use ./import-rehearsal-lib.nu *

export const MAX_CHUNK_BYTES = 128 * 1024 * 1024
export const MAX_MANIFEST_BYTES = 64 * 1024 * 1024
export const MAX_CHUNKS = 131072
export const MAX_TOTAL_DECLARED = 16 * 1024 * 1024 * 1024 * 1024

export def sha256-file [path: path] {
    let result = (^sha256sum $path | complete)
    require ($result.exit_code == 0) "hash_failed" $"sha256sum failed for a checked file: ($result.stderr | str trim)"
    let digest = ($result.stdout | str trim | split row ' ' | first)
    require (($digest | str length) == 64) "hash_failed" "sha256sum returned no digest"
    $digest
}

export def path-within [child: string, parent: string] {
    let c = ($child | path expand)
    let p = ($parent | path expand)
    ($c == $p) or ($c | str starts-with $"($p)/")
}

export def lstat-kind [path: path] {
    let result = (^stat -c '%F' $path | complete)
    if $result.exit_code != 0 { return "missing" }
    $result.stdout | str trim
}

export def safe-chunk-name [name: any] {
    if (($name | describe) != "string") { return false }
    (($name | str length) <= 200) and ($name =~ '^[A-Za-z0-9][A-Za-z0-9._-]*\.ndjson$') and ($name != ".") and ($name != "..")
}

def safe-namespace [name: any] {
    (($name | describe) == "string") and ($name =~ '^[A-Za-z0-9_-]{1,64}$')
}

def safe-digest [text: any] {
    (($text | describe) == "string") and ($text =~ '^[0-9a-f]{64}$')
}

export def file-metadata [path: path] {
    let kind = (lstat-kind $path)
    require ($kind == "regular file") "chunk_not_regular" $"expected a regular non-symlink file, found ($kind)"
    let result = (^stat -c '%s %b %a' $path | complete)
    require ($result.exit_code == 0) "chunk_unreadable" "cannot stat a checked chunk"
    let parts = ($result.stdout | str trim | split row ' ')
    {kind: $kind, size: ($parts.0 | into int), allocated: (($parts.1 | into int) * 512), mode: ($parts.2 | into int)}
}

# Validate a manifest file, its optional pinned digest, and strict chunk entries.
export def manifest-document [manifest: path, pinned: any] {
    require (($manifest | path exists)) "manifest_missing" "manifest does not exist"
    let kind = (lstat-kind $manifest)
    require ($kind == "regular file") "manifest_not_regular" $"manifest is ($kind), not a regular file"
    let size = ((file-metadata $manifest).size)
    require ($size >= 1 and $size <= $MAX_MANIFEST_BYTES) "manifest_cap" $"manifest is ($size) bytes, outside the 64 MiB bound"
    let digest = (sha256-file $manifest)
    if $pinned != null {
        require (safe-digest $pinned) "manifest_pin_invalid" "approved profiles must pin a 64-character lowercase SHA-256 manifest digest"
        require ($digest == $pinned) "manifest_digest_mismatch" "manifest bytes do not match the pinned approved digest"
    }
    let document = (try { open --raw $manifest | from json } catch {|e| refuse "manifest_invalid" $"manifest is not valid JSON: ($e.msg)"})
    require ((($document | get -o schema) | default "") == "qoredb.import/v1") "manifest_invalid" "manifest schema must be qoredb.import/v1"
    let namespace = ($document | get -o namespace)
    require (safe-namespace $namespace) "manifest_invalid" "manifest namespace is not 1..=64 safe bytes"
    let raw_chunks = ($document | get -o chunks)
    let chunks_desc = ($raw_chunks | describe)
    require ((($chunks_desc | str contains "list") or ($chunks_desc | str contains "table")) and (($raw_chunks | length) >= 1) and (($raw_chunks | length) <= $MAX_CHUNKS)) "manifest_invalid" "manifest chunks must be a non-empty bounded list"
    let chunks = ($raw_chunks | reduce --fold {entries: [], names: [], total: 0} {|entry, acc|
        require ((($entry | describe) | str starts-with "record")) "manifest_invalid" "chunk entry is not an object"
        let file = ($entry | get -o file)
        require (safe-chunk-name $file) "chunk_path_invalid" $"unsafe manifest chunk name: ($file)"
        require (not ($acc.names | any {|n| $n == $file})) "manifest_invalid" $"duplicate chunk name: ($file)"
        let bytes = ($entry | get -o bytes)
        require ((($bytes | describe) == "int") and ($bytes >= 1) and ($bytes <= $MAX_CHUNK_BYTES)) "chunk_size_invalid" $"chunk ($file) has an invalid declared size"
        let sha = ($entry | get -o sha256)
        require (safe-digest $sha) "manifest_invalid" $"chunk ($file) has an invalid declared digest"
        let total = ($acc.total + $bytes)
        require ($total <= $MAX_TOTAL_DECLARED) "manifest_cap" "declared chunk bytes exceed 16 TiB"
        {entries: ($acc.entries | append {file: $file, bytes: $bytes, sha256: $sha}), names: ($acc.names | append $file), total: $total}
    })
    {document: $document, namespace: $namespace, chunks: $chunks.entries, names: $chunks.names, total_bytes: $chunks.total, sha256: $digest, bytes: $size}
}

# Bind manifest entries to a source directory by lstat metadata before hashing.
export def bind-source [manifest: record, source: string] {
    let root = ($source | path expand)
    require (($root | path type) == "dir") "chunk_missing" "source directory is not a directory"
    $manifest.chunks | each {|entry|
        let full = ($root | path join $entry.file)
        require ((($full | path dirname | path expand)) == $root) "chunk_path_invalid" $"chunk ($entry.file) escapes the source directory"
        require (($full | path exists)) "chunk_missing" $"chunk not found: ($entry.file)"
        let info = (file-metadata $full)
        require ($info.size == $entry.bytes) "chunk_size_mismatch" $"chunk ($entry.file) is ($info.size) bytes, manifest declares ($entry.bytes)"
        {file: $entry.file, path: $full, bytes: $entry.bytes, sha256: $entry.sha256, size: $info.size, allocated: $info.allocated, mode: $info.mode}
    }
}

# Lstat-validate plain fixture chunks before they are copied or hashed.
export def fixture-entries [fixtures: string, names: list] {
    require (($names | length) >= 1) "source_empty" "source must declare at least one chunk"
    require (($names | uniq | length) == ($names | length)) "source_empty" "chunk names must be unique"
    $names | each {|name|
        require (safe-chunk-name $name) "chunk_path_invalid" $"unsafe fixture chunk name: ($name)"
        let path = ($fixtures | path join $name)
        require (($path | path exists)) "chunk_missing" $"fixture chunk missing: ($name)"
        let info = (file-metadata $path)
        {file: $name, path: $path, size: $info.size, allocated: $info.allocated, mode: $info.mode}
    }
}

# Streamed SHA-256 verification of every bound chunk against its declared digest.
export def verify-hashes [entries: list] {
    let checked = ($entries | each {|entry|
        let actual = (sha256-file $entry.path)
        {file: $entry.file, expected: $entry.sha256, actual: $actual, bytes: $entry.size, ok: ($actual == $entry.sha256)}
    })
    let bad = ($checked | where {|c| not $c.ok})
    require (($bad | is-empty)) "chunk_digest_mismatch" $"chunk digest mismatch: (($bad | get -o 0.file) | default "unknown")"
    $checked
}

# Create a disposable synthetic export: chunk copies plus an import-plan manifest.
export def build-export [fixtures: string, names: list, dest: path, plan: path, namespace: string, cap: int] {
    require (safe-namespace $namespace) "source_invalid" "synthetic export namespace is invalid"
    require (not ($dest | path exists)) "export_exists" $"export destination already exists: ($dest)"
    let made = (^mkdir -m 0700 $dest | complete)
    require ($made.exit_code == 0) "export_failed" $"cannot create export directory: ($made.stderr | str trim)"
    for name in $names {
        let source = ($fixtures | path join $name)
        require (($source | path exists)) "chunk_missing" $"fixture chunk missing: ($name)"
        cp $source ($dest | path join $name)
        ^chmod 0444 ($dest | path join $name)
    }
    let order = ($dest | path dirname | path join $"($dest | path basename).order.txt")
    ($names | str join (char nl)) | save -f $order
    ^chmod 0444 $order
    let args = [$dest $order $namespace "--max-bytes" ($cap | into string)]
    let result = (run-external $plan ...$args | complete)
    require ($result.exit_code == 0) "manifest_failed" $"qoredb-import-plan exited ($result.exit_code): ($result.stderr | str trim)"
    let manifest = ($dest | path join "manifest.json")
    $result.stdout | save -f $manifest
    ^chmod 0444 $manifest
    {dir: $dest, manifest: $manifest, sha256: (sha256-file $manifest), chunk_names: $names}
}

# A same-length byte change that does not depend on any particular payload text.
export def flip-first-byte [path: path] {
    let raw = (open --raw $path)
    let length = ($raw | into binary | length)
    let first = ($raw | str substring 0..0)
    let replacement = (if $first == "{" { "[" } else if $first == (char nl) { " " } else { "{" })
    let changed = ($replacement + ($raw | str substring 1..))
    require ((($changed | into binary | length) == $length)) "guard_failed" "same-length tamper changed the file length"
    $changed | save -f $path
}
