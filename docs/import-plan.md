# Prepare an ordered import manifest

`qoredb-import-plan` takes a directory of **already normalized NDJSON chunks**.
It does not split a source, discover files, parse their records or open a database.
Use an explicit order file with one flat basename per line. The command preserves
that order, refuses duplicate names and symlinks, and prints each file's exact
byte length and SHA-256 in an import manifest.

```sh
cargo build --release --locked -p qoredb-cli --bin qoredb-import-plan
# order.txt lists names such as part-00001.ndjson and part-00002.ndjson
target/release/qoredb-import-plan "$export_dir" "$order_file" batch-alpha \
  --max-bytes 10737418240 > "$fresh_output"
```

Put the completed manifest beside the chunks using a **new** name. Do not
redirect over a manifest already used by a cursor. A namespace belongs to one
frozen import plan; changing it can change generated request IDs.

The byte cap is the sum of admitted chunk lengths, checked **before reading
chunk contents**. The producer caps each chunk at 128 MiB, accepts at most
131,072 ordered chunks (16 TiB raw per manifest), uses a single 64 KiB digest
buffer, and rejects metadata drift before or during hashing. The directory
descriptor pins the relative path context; this is not a malicious-directory or
filesystem-snapshot guarantee. Keep the completed export immutable. The importer
checks each active chunk against its manifest again before sending any of that
chunk's records to the database.

For 2 PB of raw input this implies at least 114 plans. Give each manifest
its own cursor and a distinct namespace or globally unique explicit request
IDs. The tool does not bind multiple manifests into one ordered inventory.

If an exporter already computes final byte lengths and digests while sealing
chunks, it can author the same manifest without a separate hashing pass. For
existing exports this producer performs one full read of the named input. Use a
disposable sample before planning a multi-PB workload, and see
[the multi-PB baseline](baseline-multipb.md).
