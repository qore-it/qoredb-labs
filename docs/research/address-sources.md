# D073 · Addressability and ownership

Four primary sources inform the comparison. No published timing is an
input to the service model.

* Kuschewski, Sauerwein, Alhomssi and Leis,
  [BtrBlocks: Efficient Columnar Compression for Data Lakes](https://doi.org/10.1145/3589263)
  (2023), §§2.2, 3 and 6. Decode only needed columns into scan
  vectors. Block selection and cascading schemes still pay for
  metadata and decoding. Compare selected fields with a whole-entry
  reader; neither block selection nor compression decides visibility.
* Van Oortmerssen, [FlatBuffers white paper](https://flatbuffers.dev/white_paper/),
  “Tables”, and the [untrusted-buffer guide](https://flatbuffers.dev/languages/cpp/).
  Offsets permit direct access, not unique encodings or proof that
  an untrusted reference is valid. Derive offsets from verified
  canonical bytes, never by looking for an unescaped text match.
  A missing committed field is corruption, not a default.
* Pitrou, [Introducing the Apache Arrow C Data Interface](https://arrow.apache.org/blog/2020/05/03/introducing-arrow-c-data-interface/)
  (2020), “Lifetime handling”, and the [stream interface](https://arrow.apache.org/docs/format/CStreamInterface.html),
  result lifetimes. Separate storage ownership from consumer
  lifetime. Retain an immutable local input through completion;
  charge a real copy to each remote. A trusted local pointer is not
  a cross-site protocol or an authorization capability.
* Michael, [Hazard Pointers: Safe Memory Reclamation for Lock-Free Objects](https://doi.org/10.1109/TPDS.2004.8)
  (2004), §§3–4. The reader must protect the correct object before
  dereferencing it and reclamation has a cost. Here the replica
  serializes reads, and an answer owns only the selected value.
  Do not lend an underlying page or extend a permission across calls.

These are mechanisms, not requirements to adopt a particular library.
Retain [D072's handoff and authorization constraints](causal-protocol.md).
