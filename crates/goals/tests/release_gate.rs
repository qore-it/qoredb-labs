//! Public release review API tests on a deterministic synthetic boundary fixture.
//! The fixture models target-sized counts; it is not production qualification evidence.

#[path = "release_gate/commands.rs"]
mod commands;
#[path = "release_gate/drill_plan.rs"]
mod drill_plan;
#[path = "release_gate/fixture.rs"]
mod fixture;
#[path = "release_gate/fixture_schema.rs"]
mod fixture_schema;
#[path = "release_gate/negative.rs"]
mod negative;
#[path = "release_gate/positive.rs"]
mod positive;
