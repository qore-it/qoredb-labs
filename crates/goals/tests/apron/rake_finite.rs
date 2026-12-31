//! Independent small controls for Rake: grouped promoted records and
//! exhaustive cold-output schedules.

#[path = "rake_finite/cold.rs"]
mod cold;
#[path = "rake_finite/grouped.rs"]
mod grouped;

pub fn verify() -> serde_json::Value {
    serde_json::json!({
        "grouped_changes": grouped::verify(),
        "cold_outputs": cold::verify(),
    })
}
