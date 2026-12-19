//! Logical reconstruction buffers include received partials plus output.
//! Transport and digest workspaces are separate from these row counts.

use super::{NODES, PACKET_BYTES, Route};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meter {
    pub route: Route,
    pub rotation: usize,
    pub data_packets: usize,
    pub data_bytes: usize,
    pub dest_packets: usize,
    pub dest_bytes: usize,
    pub donor_reads: [usize; NODES],
    pub donor_packets: usize,
    pub donor_bytes: usize,
    pub tx: [usize; NODES],
    pub rx: [usize; NODES],
    pub total_nonzero_ops: usize,
    pub max_node_nonzero_ops: usize,
    pub combine_xor_packets: usize,
    pub scratch_packets: usize,
    pub peak_scratch_packets: usize,
    pub scratch_bytes: usize,
    pub manifest_sha_checks: usize,
    pub partial_sha_checks: usize,
    pub sha_checks: usize,
}

impl Meter {
    pub(crate) fn new(route: Route, rotation: usize) -> Self {
        Self {
            route,
            rotation,
            data_packets: 0,
            data_bytes: 0,
            dest_packets: 0,
            dest_bytes: 0,
            donor_reads: [0; NODES],
            donor_packets: 0,
            donor_bytes: 0,
            tx: [0; NODES],
            rx: [0; NODES],
            total_nonzero_ops: 0,
            max_node_nonzero_ops: 0,
            combine_xor_packets: 0,
            scratch_packets: 0,
            peak_scratch_packets: 0,
            scratch_bytes: 0,
            manifest_sha_checks: 0,
            partial_sha_checks: 0,
            sha_checks: 0,
        }
    }

    pub(crate) fn seal(&mut self) {
        self.data_bytes = self.data_packets * PACKET_BYTES;
        self.dest_bytes = self.dest_packets * PACKET_BYTES;
        self.donor_packets = self.donor_reads.iter().sum();
        self.donor_bytes = self.donor_packets * PACKET_BYTES;
        self.scratch_bytes = self.scratch_packets * PACKET_BYTES;
        self.sha_checks = self.manifest_sha_checks + self.partial_sha_checks;
    }
}
