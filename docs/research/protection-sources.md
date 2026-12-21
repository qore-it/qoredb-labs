# D077 · What a completion protects

Primary-source review, 2026-12-21. Separate normative requirements,
product specifications and measurements. None is an attestation of
the proposed three-member installation.

* [NVM Express Base 2.4](https://nvmexpress.org/wp-content/uploads/NVM-Express-Base-Specification-Revision-2.4-Ratified-2026.07.31.pdf),
  §§5.2.30.1.4 and 7.2, and
  [NVM Command Set 1.0a](https://nvmexpress.org/wp-content/uploads/NVMe-NVM-Command-Set-Specification-1.0a-2021.07.26-Ratified.pdf),
  §§2.1.4.2.2 and 3.2.6, Fig. 63. Distinguish ordinary completion
  with a volatile cache, completed Flush, FUA, and cache guaranteed
  to reach nonvolatile media on power loss. Successful Flush alone
  does not identify the boundary or its cost. Device semantics do not
  authenticate the contents, establish application or ensure failover.
* [OCP Datacenter NVMe SSD 2.8](https://opencompute.org/wp-content/uploads/2026/12/Datacenter-NVMe-SSD-Specification-v2.8-FINAL.pdf),
  NVMe-IO-3, PLP-1–8, SMART-19 and §7.2.2. Price capacitor health,
  shutdown and restart separately. Requirements on compliant devices
  are not evidence about the installed controller, energy margin,
  failure grouping or service under repeated outages.
* [Micron 7450 TPS, Rev. C](https://assets.micron.com/adobe/assets/urn:aaid:aem:d133a40b-b36c-4b17-b768-659acc4d4bca/renditions/original/as/7450-nvme-ssd-tech-prod-spec.pdf),
  p. 1 and Tables 1–2 with notes. Full power-loss protection is
  advertised. The 15 µs write figure for several models and 65 µs
  99th percentile concern 4 KiB random writes, QD1, cache enabled.
  Neither statistic bounds the serial combination of a predecessor,
  an indexed vote and a terminal proof under drain.
* [Seagate Nytro 5060 DS11.4-2501US](https://seagate.com/content/dam/seagate/en/content-fragments/products/datasheets/enterprise-rebranding/nytro-5060/nytro-5060-ssd-DS11-4-2501US-en_US.pdf),
  model tables, p. 2. The **average** 4 KiB QD1 write is 10 µs.
  Do not substitute a mean for a tail or infer the acknowledged
  persistence boundary from that table.
* [Radian RMS-300, v2](https://radianmemory.com/wp-content/uploads/2019/08/RMS-300-Data-Sheet-ver2.pdf),
  pp. 1–3. A concrete DRAM queue with ultracapacitor-backed
  flush-to-flash. The document describes identification of partial
  transfer when energy is insufficient. Its 8/16 GB configurations
  and 5 GB/s write figure motivate **separate sensitivities**, not a
  sustained emergency-drain rate, power-cut guarantee or latency.

Carry forward [Route's remote persistence controls](route-order.md#durable-ordering),
[D027's ACK versus paid turnover](capacity-027.md) and
[D076's fixed-prefix collisions](choice-076.md). A NIC completion,
a dirty region that can be identified, and a queue index without
its covered bytes each fail a different recovery test.
