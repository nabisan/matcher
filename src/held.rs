use venue::Side;

use crate::slot::{FRACTION, MARKET, Slot};

pub(crate) const ONE: i64 = 1_000_000_000;

pub(crate) fn reached(side: Side, last: i32, trigger: i32) -> bool {
    match side {
        Side::Buy => last >= trigger,
        Side::Sell => last <= trigger,
    }
}

pub(crate) fn want(slot: &Slot, last: i32) -> Option<i32> {
    let last = i64::from(last);
    let gap = i64::from(slot.gap);
    let to = match (slot.is(FRACTION), slot.side) {
        (false, Side::Buy) => last + gap,
        (false, Side::Sell) => last - gap,
        (true, Side::Buy) => (last * (ONE + gap) + ONE - 1).div_euclid(ONE),
        (true, Side::Sell) => (last * (ONE - gap)).div_euclid(ONE),
    };
    i32::try_from(to).ok().filter(|t| *t > 0)
}

pub(crate) fn follow(slot: &mut Slot, last: i32) {
    let Some(to) = want(slot, last) else {
        return;
    };
    let moves = slot.trigger == 0
        || match slot.side {
            Side::Buy => to < slot.trigger && slot.trigger - to >= slot.step,
            Side::Sell => to > slot.trigger && to - slot.trigger >= slot.step,
        };
    if moves {
        slot.trigger = to;
    }
}

pub(crate) fn limit(slot: &Slot, last: i32) -> i32 {
    let from = if slot.is(MARKET) { last } else { slot.trigger };
    match slot.side {
        Side::Buy => from.saturating_add(slot.within),
        Side::Sell => from.saturating_sub(slot.within).max(1),
    }
}
