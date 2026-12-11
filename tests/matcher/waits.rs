use book::Book;
use matcher::{Ask, Then, Tif, What, Why};
use time_ns::Time;
use venue::{Gap, Px, Qty, Side};

use crate::random::{Entering, Entry, Model, TICK, UNIT, price, ticks};

#[derive(Clone, Copy)]
pub(crate) struct Wait {
    pub(crate) coid: u64,
    pub(crate) side: Side,
    pub(crate) qty: i64,
    pub(crate) tif: Tif,
    pub(crate) trigger: Option<i64>,
    trail: Option<(Gap, i64)>,
    then: Then,
    arrived: u64,
}

fn through(side: Side, last: i64, trigger: i64) -> bool {
    match side {
        Side::Buy => last >= trigger,
        Side::Sell => last <= trigger,
    }
}

fn target(side: Side, gap: Gap, last: i64) -> Option<i64> {
    let scale = i128::from(UNIT);
    let traded = i128::from(last) * i128::from(TICK);
    let exact = match (gap, side) {
        (Gap::Amount(by), Side::Buy) => (traded + i128::from(by.raw())) * scale,
        (Gap::Amount(by), Side::Sell) => (traded - i128::from(by.raw())) * scale,
        (Gap::Fraction(f), Side::Buy) => traded * (scale + i128::from(f.raw())),
        (Gap::Fraction(f), Side::Sell) => traded * (scale - i128::from(f.raw())),
    };
    let tick = i128::from(TICK) * scale;
    let to = match side {
        Side::Buy => -(-exact).div_euclid(tick),
        Side::Sell => exact.div_euclid(tick),
    };
    i64::try_from(to).ok().filter(|t| *t > 0)
}

impl Wait {
    fn follow(&mut self, last: i64) {
        let Some((gap, step)) = self.trail else {
            return;
        };
        let Some(to) = target(self.side, gap, last) else {
            return;
        };
        let moves = match (self.trigger, self.side) {
            (None, _) => true,
            (Some(now), Side::Buy) => to < now && now - to >= step,
            (Some(now), Side::Sell) => to > now && to - now >= step,
        };
        if moves {
            self.trigger = Some(to);
        }
    }

    fn rank(&self) -> (u8, i64, u64) {
        let trigger = self.trigger.unwrap_or(0);
        match (self.trail, self.side) {
            (None, Side::Sell) => (0, -trigger, self.arrived),
            (None, Side::Buy) => (1, trigger, self.arrived),
            (Some(_), _) => (2, 0, self.arrived),
        }
    }
}

impl Model {
    pub(crate) fn waits(&self, coid: u64) -> bool {
        self.held.iter().any(|w| w.coid == coid)
    }

    pub(crate) fn lined(&self, keep: impl Fn(&Wait) -> bool) -> Vec<Wait> {
        let mut v: Vec<Wait> = self.held.iter().filter(|w| keep(w)).copied().collect();
        v.sort_by_key(Wait::rank);
        v
    }

    pub(crate) fn stop(&self, ask: &Ask, trigger: Px, then: Then) -> Result<Entry, Why> {
        let trigger = ticks(trigger).filter(|t| *t > 0).ok_or(Why::BadPx)?;
        self.wait(ask, Some(trigger), None, then)
    }

    pub(crate) fn trailing(&self, ask: &Ask, gap: Gap, step: Px, then: Then) -> Result<Entry, Why> {
        let sound = match gap {
            Gap::Amount(by) => by.is_positive() && ticks(by).is_some(),
            Gap::Fraction(f) => f.is_positive() && f.raw() < UNIT,
        };
        if !sound {
            return Err(Why::BadGap);
        }
        let step = ticks(step).filter(|t| *t >= 0).ok_or(Why::BadPx)?;
        self.wait(ask, None, Some((gap, step)), then)
    }

    fn wait(
        &self,
        ask: &Ask,
        trigger: Option<i64>,
        trail: Option<(Gap, i64)>,
        then: Then,
    ) -> Result<Entry, Why> {
        let (Then::Market { band: past } | Then::Within(past)) = then;
        ticks(past).filter(|t| *t >= 0).ok_or(Why::BadPx)?;
        if ask.post_only {
            return Err(Why::WouldTake);
        }
        let trigger = match (trail, self.last) {
            (Some((gap, _)), Some(last)) => Some(target(ask.side, gap, last).ok_or(Why::BadGap)?),
            (Some(_), None) => None,
            (None, Some(last)) if trigger.is_some_and(|t| through(ask.side, last, t)) => {
                return Err(Why::Through);
            }
            (None, _) => trigger,
        };
        if self.full() {
            return Err(Why::Full);
        }
        Ok(Entry::Later(Wait {
            coid: ask.coid.0,
            side: ask.side,
            qty: ask.qty.raw(),
            tif: ask.tif,
            trigger,
            trail,
            then,
            arrived: self.arrivals + 1,
        }))
    }

    pub(crate) fn hold(&mut self, wait: Wait) {
        self.arrivals = wait.arrived;
        self.held.push(wait);
    }

    fn revised(
        &self,
        w: &Wait,
        p: Option<Px>,
        qty: Option<Qty>,
    ) -> Result<(Option<i64>, i64), Why> {
        let to = match p {
            Some(_) if w.trail.is_some() => return Err(Why::BadPx),
            Some(p) => Some(ticks(p).filter(|t| *t > 0).ok_or(Why::BadPx)?),
            None => w.trigger,
        };
        let total = qty.map_or(w.qty, Qty::raw);
        if total <= 0 {
            return Err(Why::BadQty);
        }
        if to == w.trigger && total == w.qty {
            return Err(Why::NoChange);
        }
        let reached = |last| to.is_some_and(|t| through(w.side, last, t));
        if to != w.trigger && self.last.is_some_and(reached) {
            return Err(Why::Through);
        }
        Ok((to, total))
    }

    pub(crate) fn retarget(&mut self, now: Time, coid: u64, p: Option<Px>, qty: Option<Qty>) {
        let Some(at) = self.held.iter().position(|w| w.coid == coid) else {
            return;
        };
        let (to, total) = match self.revised(&self.held[at], p, qty) {
            Ok(r) => r,
            Err(why) => return self.say(coid, now, What::AmendRejected(why)),
        };
        if to != self.held[at].trigger {
            self.arrivals += 1;
            self.held[at].arrived = self.arrivals;
        }
        self.held[at].trigger = to;
        self.held[at].qty = total;
        self.say(
            coid,
            now,
            What::Amended {
                px: price(to.unwrap_or(0)),
                qty: Qty::from_raw(total),
            },
        );
    }

    pub(crate) fn stops(&mut self, now: Time, last: i64, book: &Book) {
        for w in &mut self.held {
            w.follow(last);
        }
        for w in self.lined(|w| w.trigger.is_some_and(|t| through(w.side, last, t))) {
            self.held.retain(|h| h.coid != w.coid);
            let trigger = w.trigger.unwrap_or(0);
            self.say(
                w.coid,
                now,
                What::Triggered {
                    trigger: price(trigger),
                },
            );
            let (from, past) = match w.then {
                Then::Market { band } => (last, band),
                Then::Within(by) => (trigger, by),
            };
            let past = ticks(past).unwrap_or(0);
            let entering = Entering {
                coid: w.coid,
                side: w.side,
                limit: match w.side {
                    Side::Buy => from + past,
                    Side::Sell => (from - past).max(1),
                },
                qty: w.qty,
                tif: w.tif,
                post: false,
            };
            self.enter(now, &entering, book);
        }
    }
}
