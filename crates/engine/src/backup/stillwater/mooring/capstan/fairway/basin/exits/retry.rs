use super::setup::{committed_through, last_offered_token, request_for};
use super::*;
use crate::{Cut, Delivery, PageLimits, Store, TransactionOutcome};

pub(super) fn retry_decisions(
    rec: &mut Store,
    selected: bool,
    n: u64,
    source_outcome: &TransactionOutcome,
    base: crate::StoreInfo,
    full: &mut Vec<Reply>,
    tally: &mut Tally,
) -> Result<()> {
    let missing = full.len() < n as usize;
    let request = request_for(n)?;
    let cut = Cut {
        store_id: base.store_id,
        sequence: if n % 8 == 3 {
            base.head - 1
        } else {
            base.head + committed_through(n - 1)
        },
    };
    ensure(source_outcome.base == Some(cut.sequence), BAD)?;
    let before_info = rec.info()?;
    let existing = rec.outcome(&request.request_id)?;
    ensure(existing.is_some() == selected, BAD)?;
    if let Some(prior) = &existing {
        ensure(*prior == *source_outcome, BAD)?;
        let first = rec.transact(cut, &request)?;
        ensure(first == *prior && rec.info()? == before_info, BAD)?;
        let second = rec.transact(cut, &request)?;
        ensure(second == first && rec.info()? == before_info, BAD)?;
        tally.selected_outcomes += 1;
        tally.double_retries += 1;
        if missing {
            full.push(Reply::Decision(cut, request, first));
            tally.retried += 1;
        }
    } else {
        let first = rec.transact(cut, &request)?;
        ensure(first == *source_outcome, BAD)?;
        let after_first = rec.info()?;
        if first.status == crate::TransactionStatus::Committed {
            ensure(
                after_first.head == before_info.head + 1
                    && after_first.events == before_info.events + 2,
                BAD,
            )?;
        } else {
            ensure(
                after_first.head == before_info.head && after_first.events == before_info.events,
                BAD,
            )?;
        }
        let second = rec.transact(cut, &request)?;
        ensure(second == first && rec.info()? == after_first, BAD)?;
        tally.missing_outcomes += 1;
        tally.double_retries += 1;
        if missing {
            full.push(Reply::Decision(cut, request, first));
            tally.retried += 1;
        }
    }
    Ok(())
}

pub(super) fn retry_ack(
    rec: &mut Store,
    selected: bool,
    missing: bool,
    source_status: &crate::SubscriptionStatus,
    full: &mut Vec<Reply>,
    tally: &mut Tally,
) -> Result<()> {
    let token = last_offered_token(full)?;
    let before_info = rec.info()?;
    let before_status = rec.subscriber(LANE)?.status()?;
    ensure((before_status.pending_through.is_none()) == selected, BAD)?;
    let first = rec.subscriber(LANE)?.ack(&token)?;
    ensure(rec.info()? == before_info, BAD)?;
    let second = rec.subscriber(LANE)?.ack(&token)?;
    ensure(second == first, BAD)?;
    if selected {
        ensure(first == *source_status, BAD)?;
    } else {
        ensure(
            first.acknowledged == source_status.acknowledged && first.pending_through.is_none(),
            BAD,
        )?;
    }
    tally.ack_retries += 1;
    tally.double_retries += 1;
    if missing {
        full.push(Reply::Acknowledged(first));
        tally.retried += 1;
    }
    Ok(())
}

pub(super) fn retry_poll(
    rec: &mut Store,
    selected: bool,
    missing: bool,
    expected: &Delivery,
    source_status: &crate::SubscriptionStatus,
    full: &mut Vec<Reply>,
    tally: &mut Tally,
) -> Result<()> {
    let before_info = rec.info()?;
    if selected {
        ensure(rec.subscriber(LANE)?.status()? == *source_status, BAD)?;
        let delivery = rec.subscriber(LANE)?.poll(PageLimits::default())?;
        ensure(delivery == *expected, BAD)?;
        let again = rec.subscriber(LANE)?.poll(PageLimits::default())?;
        ensure(again == delivery && rec.info()? == before_info, BAD)?;
        tally.tokens_preserved += 1;
        tally.pending_replayed += 1;
        tally.double_retries += 1;
        if missing {
            full.push(Reply::Offered(delivery));
            tally.retried += 1;
        } else {
            ensure(
                matches!(full.last(), Some(Reply::Offered(d)) if d == expected),
                BAD,
            )?;
        }
    } else {
        ensure(
            rec.subscriber(LANE)?.status()?.pending_through.is_none(),
            BAD,
        )?;
        let delivery = rec.subscriber(LANE)?.poll(PageLimits::default())?;
        ensure(
            delivery.name == expected.name
                && delivery.cut == expected.cut
                && delivery.after == expected.after
                && delivery.through == expected.through
                && delivery.items == expected.items
                && delivery.decoded_bytes == expected.decoded_bytes
                && delivery.token.is_some(),
            BAD,
        )?;
        let again = rec.subscriber(LANE)?.poll(PageLimits::default())?;
        ensure(again == delivery && rec.info()? == before_info, BAD)?;
        tally.pending_recreated += 1;
        tally.double_retries += 1;
        if missing {
            full.push(Reply::Offered(delivery));
            tally.retried += 1;
        }
    }
    Ok(())
}
