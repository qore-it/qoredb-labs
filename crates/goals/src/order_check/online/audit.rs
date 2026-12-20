//! Independent D068 stamp and indexed-routing evidence over the checked trace.
use super::*;
const RECORD_PAGE: usize = 4096;
const RECORD_WIDTH: usize = 8;
const WINDOW_COUNT: usize = 3;
const VOTER_COUNT: usize = 2;
#[cfg(test)]
mod tests;
type Map = serde_json::Map<String, Value>;
struct PageInfo {
    requests: Vec<(u64, bool)>,
    keys: Vec<(u8, usize)>,
    parent_slot: u64,
    tip_slot: u64,
}
impl PageInfo {
    fn selected_len(&self, key: u8) -> Result<u64> {
        let mut selected = None;
        for &(candidate, index) in &self.keys {
            if candidate == key {
                require(selected.is_none(), "duplicate selected key")?;
                selected = Some(index);
            }
        }
        let index = selected.ok_or_else(|| bad("missing selected key"))?;
        let (len, committed) = *self
            .requests
            .get(index)
            .ok_or_else(|| bad("selected entry out of bounds"))?;
        require(committed, "selected entry not committed")?;
        Ok(len)
    }
}
fn val_u64(value: &Value, key: &str, message: &str) -> Result<u64> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad(message))
}
fn map_u64(map: &Map, key: &str, message: &str) -> Result<u64> {
    map.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad(message))
}
fn array<'a>(value: &'a Value, key: &str, message: &str) -> Result<&'a Vec<Value>> {
    value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| bad(message))
}
fn object<'a>(value: &'a Value, key: &str, message: &str) -> Result<&'a Map> {
    value
        .get(key)
        .and_then(Value::as_object)
        .ok_or_else(|| bad(message))
}
fn index_u64(values: &[Value], index: usize, message: &str) -> Result<u64> {
    values
        .get(index)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad(message))
}
fn parse_record(record: &[u8]) -> Result<PageInfo> {
    require(record.len() >= RECORD_PAGE, "truncated indexed record")?;
    let body = &record[RECORD_PAGE..];
    require(
        !body.is_empty() && body.len().is_multiple_of(RECORD_PAGE),
        "invalid padded record body",
    )?;
    let prefix = record[..4].try_into().expect("checked page");
    let page_len = u32::from_le_bytes(prefix) as usize;
    require(
        page_len > 0 && page_len <= RECORD_PAGE - 4,
        "invalid record page length",
    )?;
    let value: Value = serde_json::from_slice(&record[4..4 + page_len])?;
    let entries = array(&value, "requests", "missing record requests")?;
    require(
        entries.len() == RECORD_WIDTH,
        "record request width changed",
    )?;
    let mut requests = Vec::with_capacity(RECORD_WIDTH);
    for item in entries {
        let entry = item
            .as_array()
            .filter(|entry| entry.len() == 5)
            .ok_or_else(|| bad("invalid record request"))?;
        let len = index_u64(entry, 2, "missing transcript length")?;
        let verdict = entry[4]
            .as_str()
            .ok_or_else(|| bad("missing transcript verdict"))?;
        require(len > 0, "empty canonical transcript")?;
        requests.push((len, verdict == "Committed"));
    }
    let entries = array(&value, "keys", "missing record keys")?;
    require(
        entries.len() <= RECORD_WIDTH * 4,
        "record key table too large",
    )?;
    let mut keys = Vec::with_capacity(entries.len());
    for item in entries {
        let entry = item
            .as_array()
            .filter(|entry| entry.len() == 4)
            .ok_or_else(|| bad("invalid record key"))?;
        let key = u8::try_from(index_u64(entry, 0, "invalid record key")?)
            .map_err(|_| bad("invalid record key"))?;
        let index = usize::try_from(index_u64(entry, 2, "invalid record key")?)
            .map_err(|_| bad("invalid record key"))?;
        require(
            key < 255
                && index < RECORD_WIDTH
                && entry[1].as_i64().is_some()
                && entry[3].as_u64().is_some_and(|ordinal| ordinal < 4),
            "invalid record key",
        )?;
        require(
            keys.last().is_none_or(|&(before, _)| key > before),
            "record keys not strictly ordered",
        )?;
        keys.push((key, index));
    }
    let parent = object(&value, "parent", "missing record parent")?;
    let tip = object(&value, "tip", "missing record tip")?;
    Ok(PageInfo {
        requests,
        keys,
        parent_slot: map_u64(parent, "slot", "missing parent slot")?,
        tip_slot: map_u64(tip, "slot", "missing tip slot")?,
    })
}
fn follow_bytes(info: &PageInfo) -> Result<u64> {
    info.requests
        .iter()
        .try_fold(0u64, |sum, &(len, committed)| {
            if committed {
                sum.checked_add(len)
                    .ok_or_else(|| bad("follow byte overflow"))
            } else {
                Ok(sum)
            }
        })
}
fn head_slot(value: &Value) -> Result<u64> {
    require(
        value.get("policy").and_then(Value::as_u64) == Some(0),
        "changed head policy",
    )?;
    val_u64(value, "slot", "missing head slot")
}
fn view_through(value: &Value, domain: [u8; 16]) -> Result<u64> {
    require(
        value.get("branch").and_then(Value::as_u64) == Some(0)
            && value.get("policy").and_then(Value::as_u64) == Some(0),
        "changed queried view branch or policy",
    )?;
    let cut = object(value, "cut", "missing queried cut")?;
    require(
        cut.get("domain") == Some(&json!(domain)),
        "changed queried cut domain",
    )?;
    let through = map_u64(cut, "through", "missing queried cut")?;
    let checkpoint = through.checked_add(2).ok_or_else(|| bad("cut overflow"))?;
    require(
        cut.get("epoch").and_then(Value::as_u64) == Some(1)
            && cut.get("group").and_then(Value::as_u64) == Some(through)
            && cut.get("checkpoint").and_then(Value::as_u64) == Some(checkpoint),
        "invalid queried cut frontier",
    )?;
    cut.get("commitment")
        .and_then(Value::as_str)
        .filter(|value| {
            value.len() == 64
                && value
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        })
        .ok_or_else(|| bad("invalid queried cut commitment"))?;
    Ok(through)
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum PhaseKind {
    Offer,
    Publish,
    LearnRun,
}
struct Observe(u8, u64, u64);
struct Follow(u64, u64, u64);
struct Event(u64, u64, u8, Class);
enum Class {
    Phase(PhaseKind),
    Observe(Observe),
    Follow(Follow),
    Other,
}
fn classify(call: &Value, domain: [u8; 16]) -> Result<Class> {
    if call.as_str() == Some("Inspect") {
        return Ok(Class::Other);
    }
    let Some(map) = call.as_object().filter(|map| map.len() == 1) else {
        return Ok(Class::Other);
    };
    if map.contains_key("Offer") || map.contains_key("Slices") {
        return Ok(Class::Phase(PhaseKind::Offer));
    }
    if map.contains_key("Publish") {
        return Ok(Class::Phase(PhaseKind::Publish));
    }
    if map.contains_key("LearnRun") {
        return Ok(Class::Phase(PhaseKind::LearnRun));
    }
    if map.contains_key("Observe") {
        let args = array(call, "Observe", "invalid observe arguments")?;
        require(args.len() == 5, "invalid observe argument count")?;
        require(args[1].as_u64() == Some(0), "observe actor changed")?;
        require(
            args[4].as_str() == Some("Latest"),
            "changed point selection",
        )?;
        let key = u8::try_from(index_u64(args, 3, "invalid observe key")?)
            .map_err(|_| bad("invalid observe key"))?;
        return Ok(Class::Observe(Observe(
            key,
            head_slot(&args[0])?,
            view_through(&args[2], domain)?,
        )));
    }
    if map.contains_key("Read") {
        let args = array(call, "Read", "invalid read arguments")?;
        require(args.len() == 3, "invalid read argument count")?;
        let query = args[2]
            .as_object()
            .ok_or_else(|| bad("invalid read query"))?;
        if !query.contains_key("Follow") {
            return Ok(Class::Other);
        }
        require(query.len() == 1, "invalid follow query wrapper")?;
        let follow = array(&args[2], "Follow", "invalid follow arguments")?;
        require(follow.len() == 3, "invalid follow argument count")?;
        require(args[1].as_u64() == Some(0), "follow actor changed")?;
        require(
            index_u64(follow, 2, "changed follow width")? == RECORD_WIDTH as u64,
            "changed follow width",
        )?;
        return Ok(Class::Follow(Follow(
            head_slot(&args[0])?,
            view_through(&follow[0], domain)?,
            view_through(&follow[1], domain)?,
        )));
    }
    Ok(Class::Other)
}
fn window_for(start: u64, finish: u64, history: &order::wave::Sample) -> Result<usize> {
    let mut after = history.start_ns;
    for (g, step) in history.steps.iter().enumerate() {
        if start >= after && finish <= step.end_ns {
            return Ok(g);
        }
        after = step.end_ns;
    }
    Err(bad("exchange outside history window"))
}
fn lists() -> [[Vec<usize>; 3]; WINDOW_COUNT] {
    std::array::from_fn(|_| std::array::from_fn(|_| Vec::new()))
}
fn one<'a>(events: &'a [Event], list: &[usize], message: &str) -> Result<&'a Event> {
    require(list.len() == 1, message)?;
    events
        .get(*list.first().ok_or_else(|| bad(message))?)
        .ok_or_else(|| bad(message))
}
pub(super) fn check(s: &data::Sample, trace: &[Exchange], domain: [u8; 16]) -> Result<()> {
    selected(
        &s.delivery.live.history,
        &s.delivery.live.records,
        &s.voters,
        s.path,
        trace,
        domain,
    )
}
pub(in crate::order_check) fn selected(
    history: &order::wave::Sample,
    records: &[String; 3],
    voters: &[[data::Stamp; 3]; 2],
    path: data::Path,
    trace: &[Exchange],
    domain: [u8; 16],
) -> Result<()> {
    let shape = history.case.shape;
    require(
        history.steps.len() == WINDOW_COUNT,
        "online window count changed",
    )?;
    let mut after = history.start_ns;
    for step in &history.steps {
        require(
            after <= step.inputs_ns
                && step.inputs_ns <= step.launched_ns
                && step.launched_ns <= step.release_ns
                && step.release_ns <= step.ack_ns
                && step.ack_ns <= step.read_ns
                && step.read_ns <= step.end_ns,
            "online phase bounds out of order",
        )?;
        after = step.end_ns;
    }
    let image = file::oracle::image(domain, shape)?;
    require(
        image.records.len() == WINDOW_COUNT,
        "unexpected online oracle record count",
    )?;
    let mut pages = Vec::with_capacity(WINDOW_COUNT);
    for (g, record) in image.records.iter().enumerate() {
        let page = parse_record(record)?;
        let offset = 8 * g as u64;
        require(
            page.parent_slot == offset && page.tip_slot == offset + 8,
            "record frontier changed",
        )?;
        let record_sha = sha256_hex(record);
        require(records[g] == record_sha, "live record digest changed")?;
        let page_sha = sha256_hex(&record[..RECORD_PAGE]);
        let body = &record[RECORD_PAGE..];
        let body_sha = sha256_hex(body);
        let body_bytes = u64::try_from(body.len()).map_err(|_| bad("body overflow"))?;
        let follow = follow_bytes(&page)?;
        let point = match (shape, g) {
            (order::wave::Shape::Reply, 0) => Some(page.selected_len(0)?),
            (order::wave::Shape::Reply, 1) => Some(page.selected_len(16)?),
            _ => None,
        };
        for (member, set) in voters.iter().enumerate() {
            let stamp = &set[g];
            require(
                stamp.member == member as u8
                    && stamp.offered_at == offset
                    && stamp.accepted_through == offset + 8
                    && stamp.applied_through == offset + 8
                    && stamp.body_bytes == body_bytes
                    && stamp.body_sha256 == body_sha
                    && stamp.page_sha256 == page_sha
                    && stamp.record_sha256 == record_sha,
                "changed stamped outcome, frontier or digest",
            )?;
            let indexed = path == data::Path::Index && member == 0;
            let routed = indexed && point.is_some();
            require(
                stamp.follows == u64::from(indexed)
                    && stamp.follow_bytes == if indexed { follow } else { 0 }
                    && stamp.points == u64::from(routed)
                    && stamp.point_bytes == if indexed { point.unwrap_or(0) } else { 0 },
                "wrong indexed read counts or bytes",
            )?;
        }
        pages.push(page);
    }
    let mut offers = lists();
    let mut publishes = lists();
    let mut learns = lists();
    let mut follows: [Vec<usize>; WINDOW_COUNT] = std::array::from_fn(|_| Vec::new());
    let mut observes: [Vec<usize>; WINDOW_COUNT] = std::array::from_fn(|_| Vec::new());
    let mut events = Vec::with_capacity(trace.len());
    for exchange in trace {
        require(
            exchange.start_ns <= exchange.finish_ns,
            "reversed logical exchange",
        )?;
        let request: Value =
            serde_json::from_str(&exchange.request).map_err(|_| bad("invalid exchange request"))?;
        let member = u8::try_from(val_u64(&request, "member", "missing exchange member")?)
            .map_err(|_| bad("invalid exchange member"))?;
        require(member < 3, "invalid exchange member")?;
        let call = request
            .get("call")
            .ok_or_else(|| bad("missing exchange call"))?;
        let class = classify(call, domain)?;
        let window = if matches!(&class, Class::Other) {
            None
        } else {
            Some(window_for(exchange.start_ns, exchange.finish_ns, history)?)
        };
        let index = events.len();
        if let Some(g) = window {
            match &class {
                Class::Phase(PhaseKind::Offer) => offers[g][usize::from(member)].push(index),
                Class::Phase(PhaseKind::Publish) => publishes[g][usize::from(member)].push(index),
                Class::Phase(PhaseKind::LearnRun) => learns[g][usize::from(member)].push(index),
                Class::Observe(_) => observes[g].push(index),
                Class::Follow(_) => follows[g].push(index),
                Class::Other => {}
            }
        }
        events.push(Event(exchange.start_ns, exchange.finish_ns, member, class));
    }
    let mut offer_start = [0u64; WINDOW_COUNT];
    for g in 0..WINDOW_COUNT {
        let step = history
            .steps
            .get(g)
            .ok_or_else(|| bad("missing online window"))?;
        for member in 0..3 {
            require(
                offers[g][member].len() == 1
                    && publishes[g][member].len() == usize::from(member < VOTER_COUNT)
                    && learns[g][member].len() == usize::from(member < VOTER_COUNT),
                "missing, repeated or withheld phase exchange",
            )?;
        }
        let mut first_offer = u64::MAX;
        for ids in &offers[g] {
            let event = one(&events, ids, "missing offer event")?;
            require(
                event.0 >= step.inputs_ns && event.1 <= step.release_ns,
                "offer outside preparation",
            )?;
            first_offer = first_offer.min(event.0);
        }
        offer_start[g] = first_offer;
        let mut publish_end = 0u64;
        let mut learn_start = u64::MAX;
        for member in 0..VOTER_COUNT {
            let publish = one(&events, &publishes[g][member], "missing publish event")?;
            require(publish.0 >= step.release_ns, "publish before release")?;
            publish_end = publish_end.max(publish.1);
            let learn = one(&events, &learns[g][member], "missing learn event")?;
            learn_start = learn_start.min(learn.0);
            require(learn.1 <= step.ack_ns, "application after ack")?;
        }
        require(
            publish_end <= learn_start,
            "acceptance after learning began",
        )?;
        for (member, set) in voters.iter().enumerate() {
            let stamp = &set[g];
            let offer = one(&events, &offers[g][member], "missing offer event")?;
            let publish = one(&events, &publishes[g][member], "missing publish event")?;
            let learn = one(&events, &learns[g][member], "missing learn event")?;
            require(
                stamp.stage_ns > 0
                    && stamp.stage_ns <= offer.1 - offer.0
                    && stamp.bind_ns > 0
                    && stamp.bind_ns <= publish.1 - publish.0
                    && stamp.activate_ns > 0
                    && stamp.activate_ns <= learn.1 - learn.0,
                "stamped work does not fit its logical exchange",
            )?;
        }
    }
    for (g, ids) in follows.iter().enumerate() {
        let step = &history.steps[g];
        let event = one(&events, ids, "missing or repeated follow exchange")?;
        require(event.2 == 0, "follow routed to wrong member")?;
        let Class::Follow(follow) = &event.3 else {
            return Err(bad("missing follow exchange"));
        };
        let record = pages.get(g).ok_or_else(|| bad("missing follow record"))?;
        require(
            follow.0 == record.tip_slot
                && follow.1 == 8 * g as u64
                && follow.2 == 8 * (g as u64 + 1)
                && event.0 >= step.ack_ns
                && event.1 <= step.read_ns,
            "follow location, queried cut or span changed",
        )?;
    }
    if shape == order::wave::Shape::Reply {
        require(
            observes[0].is_empty() && observes[1].len() == 1 && observes[2].len() == 1,
            "observe exchanges in wrong caller windows",
        )?;
        for caller in 1..=2usize {
            let root = caller - 1;
            let event = one(&events, &observes[caller], "missing or repeated observe")?;
            require(event.2 == 0, "observe routed to wrong member")?;
            let Class::Observe(observe) = &event.3 else {
                return Err(bad("missing observe exchange"));
            };
            let record = pages
                .get(root)
                .ok_or_else(|| bad("missing observed record"))?;
            require(
                observe.0 == 16 * root as u8
                    && observe.1 == record.tip_slot
                    && observe.2 == 8 * caller as u64
                    && event.1 <= offer_start[caller],
                "observe location, key, queried cut or span changed",
            )?;
        }
    } else {
        require(
            observes.iter().all(Vec::is_empty),
            "wrong observe exchange count",
        )?;
    }
    Ok(())
}
