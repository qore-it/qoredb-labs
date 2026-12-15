use super::*;

#[test]
fn measured_frame_cost_must_be_the_exact_delta_without_a_whole_read() {
    let before = Status::parse(json!({
        "store_id":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head":8,"external_through":8,"external_ranges":2,"through":8,"ranges":2,
        "proof_bytes":368,"mode":"frame","pending":false,"built_ranges":0,"built_transactions":0,
        "backfill_bytes":0,"prepare_us":0,"writer_us":0,"max_writer_us":0,
        "frame_reads":1,"frame_bytes":305,"whole_reads":0,"whole_bytes":0
    }))
    .unwrap();
    let mut after = before.clone();
    after.frame_reads += 1;
    after.frame_bytes += 315;
    let charge = (1, 315, 0, 0);
    check_delta(&before, &after, charge).unwrap();
    assert!(check_delta(&after, &before, charge).is_err());
    assert!(check_delta(&before, &after, (1, 314, 0, 0)).is_err());
    after.whole_reads = 1;
    after.whole_bytes = 1234;
    assert!(check_delta(&before, &after, charge).is_err());
}
