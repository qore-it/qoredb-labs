//! Deterministic half-open scheduling oracle.
//!
//! All minutes are integers, all intervals are [start, end), and reports are
//! sorted lexicographically. No clock, locale or external state is consulted.

use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawScenario {
    kind: String,
    bookings: Vec<Booking>,
    probe: Probe,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Booking {
    resource: String,
    start: i64,
    end: i64,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Probe {
    ActiveAt { at: i64 },
    BoundaryStatus { resource: String, at: i64 },
    ConflictResources {},
    FirstFit { resource: String, duration: i64 },
    MaxConcurrent {},
    MergedSpans { resource: String },
}

pub fn answer(scenario: Value) -> Result<(String, String), String> {
    let raw: RawScenario =
        serde_json::from_value(scenario).map_err(|error| format!("scenario: {error}"))?;
    if raw.kind != "schedule" {
        return Err(format!(
            "scheduling scenario kind must be schedule, got {}",
            raw.kind
        ));
    }
    validate(&raw.bookings)?;
    let (probe, answer) = match raw.probe {
        Probe::ActiveAt { at } => {
            let mut resources: Vec<&str> = raw
                .bookings
                .iter()
                .map(|booking| booking.resource.as_str())
                .collect();
            resources.sort_unstable();
            resources.dedup();
            let active: Vec<&str> = resources
                .into_iter()
                .filter(|resource| {
                    raw.bookings
                        .iter()
                        .any(|booking| booking.resource == *resource && contains(booking, at))
                })
                .collect();
            ("active_at", join_or_none(&active))
        }
        Probe::BoundaryStatus { resource, at } => {
            let booked = raw
                .bookings
                .iter()
                .any(|booking| booking.resource == resource && contains(booking, at));
            (
                "boundary_status",
                if booked { "booked" } else { "free" }.to_string(),
            )
        }
        Probe::ConflictResources {} => {
            let mut resources: Vec<&str> = raw
                .bookings
                .iter()
                .map(|booking| booking.resource.as_str())
                .collect();
            resources.sort_unstable();
            resources.dedup();
            let conflicts: Vec<&str> = resources
                .into_iter()
                .filter(|resource| has_conflict(&raw.bookings, resource))
                .collect();
            ("conflict_resources", join_or_none(&conflicts))
        }
        Probe::FirstFit { resource, duration } => {
            if duration <= 0 {
                return Err("first_fit duration must be positive".into());
            }
            let start = (0..=10_000).find(|start| fits(&raw.bookings, &resource, *start, duration));
            match start {
                Some(start) => ("first_fit", start.to_string()),
                None => ("first_fit", "none".to_string()),
            }
        }
        Probe::MaxConcurrent {} => {
            let mut events: Vec<(i64, i8)> = Vec::with_capacity(raw.bookings.len() * 2);
            for booking in &raw.bookings {
                events.push((booking.start, 1));
                events.push((booking.end, -1));
            }
            events.sort_unstable();
            let mut running = 0i64;
            let mut maximum = 0i64;
            for (_time, delta) in events {
                running += i64::from(delta);
                maximum = maximum.max(running);
            }
            ("max_concurrent", maximum.to_string())
        }
        Probe::MergedSpans { resource } => {
            let mut spans: Vec<(i64, i64)> = raw
                .bookings
                .iter()
                .filter(|booking| booking.resource == resource)
                .map(|booking| (booking.start, booking.end))
                .collect();
            spans.sort_unstable();
            let mut merged: Vec<(i64, i64)> = Vec::new();
            for (start, end) in spans {
                match merged.last_mut() {
                    Some((_, current_end)) if start <= *current_end => {
                        *current_end = (*current_end).max(end);
                    }
                    _ => merged.push((start, end)),
                }
            }
            if merged.is_empty() {
                ("merged_spans", "none".to_string())
            } else {
                let text = merged
                    .iter()
                    .map(|(start, end)| format!("{start}-{end}"))
                    .collect::<Vec<_>>()
                    .join(",");
                ("merged_spans", text)
            }
        }
    };
    Ok((probe.to_string(), answer))
}

fn validate(bookings: &[Booking]) -> Result<(), String> {
    if bookings.is_empty() {
        return Err("schedule has no bookings".into());
    }
    for booking in bookings {
        if booking.resource.is_empty() {
            return Err("booking resource must be non-empty".into());
        }
        if booking.start >= booking.end {
            return Err(format!(
                "booking {} has start {} >= end {}",
                booking.resource, booking.start, booking.end
            ));
        }
    }
    Ok(())
}

fn contains(booking: &Booking, at: i64) -> bool {
    booking.start <= at && at < booking.end
}

fn overlaps(left: &Booking, started: i64, duration: i64) -> bool {
    started < left.end && left.start < started + duration
}

fn has_conflict(bookings: &[Booking], resource: &str) -> bool {
    let mut spans: Vec<(i64, i64)> = bookings
        .iter()
        .filter(|booking| booking.resource == resource)
        .map(|booking| (booking.start, booking.end))
        .collect();
    spans.sort_unstable();
    let mut end = i64::MIN;
    for (start, span_end) in spans {
        if start < end {
            return true;
        }
        end = end.max(span_end);
    }
    false
}

fn fits(bookings: &[Booking], resource: &str, start: i64, duration: i64) -> bool {
    !bookings
        .iter()
        .filter(|booking| booking.resource == resource)
        .any(|booking| overlaps(booking, start, duration))
}

fn join_or_none(values: &[&str]) -> String {
    if values.is_empty() {
        "none".to_string()
    } else {
        values.join(",")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    fn scenario(bookings: serde_json::Value, probe: serde_json::Value) -> serde_json::Value {
        json!({"kind": "schedule", "bookings": bookings, "probe": probe})
    }

    #[test]
    fn half_open_boundaries_and_merges() {
        let bookings = json!([
            {"resource": "R1", "start": 0, "end": 30},
            {"resource": "R1", "start": 30, "end": 60},
            {"resource": "R2", "start": 15, "end": 45}
        ]);
        let (_, value) = super::answer(scenario(
            bookings.clone(),
            json!({"kind": "active_at", "at": 30}),
        ))
        .expect("active");
        assert_eq!(value, "R1,R2");
        let (_, value) = super::answer(scenario(
            bookings,
            json!({"kind": "boundary_status", "resource": "R1", "at": 30}),
        ))
        .expect("boundary");
        assert_eq!(value, "booked");
        let (_, value) = super::answer(scenario(
            json!([
                {"resource": "R1", "start": 0, "end": 10},
                {"resource": "R1", "start": 10, "end": 20},
                {"resource": "R1", "start": 30, "end": 40}
            ]),
            json!({"kind": "merged_spans", "resource": "R1"}),
        ))
        .expect("merge");
        assert_eq!(value, "0-20,30-40");
    }

    #[test]
    fn first_fit_and_concurrency() {
        let bookings = json!([
            {"resource": "R1", "start": 0, "end": 10},
            {"resource": "R1", "start": 20, "end": 30},
            {"resource": "R2", "start": 5, "end": 25}
        ]);
        let (_, value) = super::answer(scenario(
            bookings.clone(),
            json!({"kind": "first_fit", "resource": "R1", "duration": 8}),
        ))
        .expect("fit");
        assert_eq!(value, "10");
        let (_, value) = super::answer(scenario(bookings, json!({"kind": "max_concurrent"})))
            .expect("concurrency");
        assert_eq!(value, "2");
    }

    #[test]
    fn invalid_scenario_is_rejected() {
        assert!(
            super::answer(scenario(
                json!([{"resource": "R1", "start": 10, "end": 10}]),
                json!({"kind": "max_concurrent"}),
            ))
            .is_err()
        );
        assert!(
            super::answer(scenario(
                json!([{"resource": "R1", "start": 0, "end": 10}]),
                json!({"kind": "first_fit", "resource": "R1", "duration": 0}),
            ))
            .is_err()
        );
    }
}
