use core::error::Error;
use core::fmt;

use book::{Action, Book, Change};
use time_ns::Time;
use venue::{ClientOrderId, Gap, InstrumentId, Liquidity, Px, Qty, Side};

use crate::held::{ONE, follow, limit, reached, want};
use crate::index::{Entry, Index};
use crate::lane::{Lane, LaneError, LaneState, better, opposite, row};
use crate::order::{Ask, Kind, Then, Tif};
use crate::out::{Out, Sink, What, Why};
use crate::slot::{FRACTION, HELD, Ix, MARKET, Slot, TRAIL, UNKNOWN};

#[derive(Debug)]
pub struct Mem<'a> {
    pub slots: &'a mut [Slot],
    pub index: &'a mut [Entry],
    pub lanes: &'a mut [LaneState],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Queue {
    Behind,
    ProRata,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub queue: Queue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemError {
    Slots,
    Index,
    Lanes,
}

impl fmt::Display for MemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            MemError::Slots => "slots: need 1 to 65534",
            MemError::Index => "index: need a power of two, at least twice the slots",
            MemError::Lanes => "lanes: need 1 to 65535",
        })
    }
}

impl Error for MemError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Open {
    pub lane: Lane,
    pub side: Side,
    pub px: Px,
    pub qty: Qty,
    pub filled: Qty,
    pub ahead: Option<Qty>,
    pub tif: Tif,
    pub trigger: Option<Px>,
}

#[derive(Debug)]
pub struct Engine<'a> {
    slots: &'a mut [Slot],
    index: Index<'a>,
    lanes: &'a mut [LaneState],
    free: Option<Ix>,
    queue: Queue,
}

struct Entering {
    coid: ClientOrderId,
    lane: usize,
    side: Side,
    px: i32,
    leaves: i64,
}

enum Admitted {
    Enters(Entering),
    Waits,
}

struct Revised {
    ix: Ix,
    px: i32,
    qty: i64,
}

impl<'a> Engine<'a> {
    pub fn new(mem: Mem<'a>, config: Config) -> Result<Engine<'a>, MemError> {
        let Mem {
            slots,
            index,
            lanes,
        } = mem;
        let count = slots.len();
        if count == 0 || count >= usize::from(u16::MAX) {
            return Err(MemError::Slots);
        }
        if lanes.is_empty() || lanes.len() > usize::from(u16::MAX) {
            return Err(MemError::Lanes);
        }
        let index = Index::new(index)
            .filter(|x| x.len() / 2 >= count)
            .ok_or(MemError::Index)?;
        for (i, s) in slots.iter_mut().enumerate() {
            *s = Slot {
                next: if i + 1 < count { Ix::new(i + 1) } else { None },
                ..Slot::EMPTY
            };
        }
        lanes.fill(LaneState::EMPTY);
        Ok(Engine {
            slots,
            index,
            lanes,
            free: Ix::new(0),
            queue: config.queue,
        })
    }

    pub fn lane(&mut self, instrument: InstrumentId, tick: Px) -> Result<Lane, LaneError> {
        if !tick.is_positive() {
            return Err(LaneError::Tick);
        }
        for (i, state) in self.lanes.iter_mut().enumerate() {
            let lane = Lane(u16::try_from(i).map_err(|_| LaneError::Full)?);
            match state.instrument {
                Some(other) if other == instrument => {
                    return if state.tick == tick.raw() {
                        Ok(lane)
                    } else {
                        Err(LaneError::Tick)
                    };
                }
                Some(_) => {}
                None => {
                    *state = LaneState::EMPTY;
                    state.instrument = Some(instrument);
                    state.tick = tick.raw();
                    return Ok(lane);
                }
            }
        }
        Err(LaneError::Full)
    }

    pub fn submit(&mut self, now: Time, ask: &Ask, book: &Book, sink: &mut impl Sink) {
        let coid = ask.coid;
        let admitted = match self.admit(ask, book) {
            Ok(a) => a,
            Err(why) => {
                sink.put(Out {
                    coid,
                    at: now,
                    what: What::Rejected(why),
                });
                return;
            }
        };
        sink.put(Out {
            coid,
            at: now,
            what: What::Accepted,
        });
        let entering = match admitted {
            Admitted::Enters(e) => e,
            Admitted::Waits => return,
        };
        let got = self.enter(now, &entering, ask.tif, book, sink);
        if got == entering.leaves {
            return;
        }
        let home = match ask.tif {
            Tif::Day | Tif::Gtc => self.free,
            Tif::Ioc | Tif::Fok => None,
        };
        let Some(ix) = home else {
            sink.put(Out {
                coid,
                at: now,
                what: What::Canceled,
            });
            return;
        };
        self.free = self.slots[ix.get()].next;
        self.slots[ix.get()] = Slot {
            coid: coid.0,
            qty: entering.leaves,
            filled: got,
            px: entering.px,
            lane: ask.lane.0,
            side: ask.side,
            tif: ask.tif,
            post: ask.post_only,
            ..Slot::EMPTY
        };
        self.index.insert(coid.0, ix);
        self.join(ix, book);
    }

    pub fn amend(
        &mut self,
        now: Time,
        coid: ClientOrderId,
        px: Option<Px>,
        qty: Option<Qty>,
        book: &Book,
        sink: &mut impl Sink,
    ) {
        let revised = match self.revise(coid, px, qty, book) {
            Ok(r) => r,
            Err(why) => {
                sink.put(Out {
                    coid,
                    at: now,
                    what: What::AmendRejected(why),
                });
                return;
            }
        };
        let ix = revised.ix;
        let old = self.slots[ix.get()];
        let lane = usize::from(old.lane);
        let held = old.is(HELD);
        let moved = if held {
            revised.px != old.trigger
        } else {
            revised.px != old.px || revised.qty > old.qty
        };
        if moved {
            self.unlink(ix);
        }
        let slot = &mut self.slots[ix.get()];
        if held {
            slot.trigger = revised.px;
        } else {
            slot.px = revised.px;
        }
        slot.qty = revised.qty;
        sink.put(Out {
            coid,
            at: now,
            what: What::Amended {
                px: self.lanes[lane].px_of(revised.px),
                qty: Qty::from_raw(revised.qty),
            },
        });
        if !moved {
            return;
        }
        if held {
            self.hang(ix);
            return;
        }
        let entering = Entering {
            coid,
            lane,
            side: old.side,
            px: revised.px,
            leaves: revised.qty - old.filled,
        };
        let got = self.take(now, &entering, book, sink);
        self.slots[ix.get()].filled += got;
        if got == entering.leaves {
            self.release(ix);
        } else {
            self.join(ix, book);
        }
    }

    pub fn cancel(&mut self, now: Time, coid: ClientOrderId, sink: &mut impl Sink) {
        let what = match self.index.get(coid.0) {
            Some(ix) => {
                self.unlink(ix);
                self.release(ix);
                What::Canceled
            }
            None => What::CancelRejected(Why::UnknownOrder),
        };
        sink.put(Out {
            coid,
            at: now,
            what,
        });
    }

    pub fn cancel_all(&mut self, now: Time, lane: Option<Lane>, sink: &mut impl Sink) {
        self.end(now, lane, false, What::Canceled, sink);
    }

    pub fn expire(&mut self, now: Time, sink: &mut impl Sink) {
        self.end(now, None, true, What::Expired, sink);
    }

    pub fn trade(
        &mut self,
        now: Time,
        lane: Lane,
        book: &Book,
        px: Px,
        qty: Qty,
        aggressor: Option<Side>,
        sink: &mut impl Sink,
    ) {
        let Some(l) = self.bound(lane, book) else {
            return;
        };
        let Some(t) = self.lanes[l].tick_of(px) else {
            return;
        };
        if !qty.is_positive() {
            return;
        }
        self.lanes[l].last = Some(t);
        if aggressor != Some(Side::Buy) {
            self.hit(now, l, Side::Buy, t, qty.raw(), sink);
        }
        if aggressor != Some(Side::Sell) {
            self.hit(now, l, Side::Sell, t, qty.raw(), sink);
        }
        self.fire(now, l, Side::Sell, t, book, sink);
        self.fire(now, l, Side::Buy, t, book, sink);
        self.trail(now, l, t, book, sink);
    }

    pub fn shrink(&mut self, lane: Lane, book: &Book, side: Side, px: Px, by: Qty) {
        if self.queue == Queue::Behind || !by.is_positive() {
            return;
        }
        let Some(l) = self.bound(lane, book) else {
            return;
        };
        let Some(t) = self.lanes[l].tick_of(px) else {
            return;
        };
        let by = by.raw();
        let before = book
            .level(side, px)
            .map_or(0, |v| v.qty.raw())
            .saturating_add(by);
        self.each_at(l, side, t, |slot| {
            if slot.ahead != UNKNOWN {
                let cut = i128::from(by) * i128::from(slot.ahead) / i128::from(before);
                slot.ahead -= i64::try_from(cut).unwrap_or(by).min(by).min(slot.ahead);
            }
        });
    }

    pub fn book(
        &mut self,
        now: Time,
        lane: Lane,
        book: &Book,
        changes: &[Change],
        sink: &mut impl Sink,
    ) {
        let Some(l) = self.bound(lane, book) else {
            return;
        };
        if !book.is_usable() {
            self.lanes[l].wipe();
            return;
        }
        for c in changes {
            let Some(t) = self.lanes[l].tick_of(c.px) else {
                continue;
            };
            let most = match c.action {
                Action::New | Action::Update | Action::Reveal => c.qty.raw(),
                Action::Delete => {
                    self.lanes[l].forget(c.side, t);
                    0
                }
                Action::OutOfView => continue,
            };
            self.each_at(l, c.side, t, |slot| slot.ahead = slot.ahead.min(most));
        }
        self.cross(now, l, Side::Buy, book, sink);
        self.cross(now, l, Side::Sell, book, sink);
    }

    pub fn open(&self, coid: ClientOrderId) -> Option<Open> {
        let slot = self.slots[self.index.get(coid.0)?.get()];
        let state = &self.lanes[usize::from(slot.lane)];
        Some(Open {
            lane: Lane(slot.lane),
            side: slot.side,
            px: state.px_of(slot.px),
            qty: Qty::from_raw(slot.qty),
            filled: Qty::from_raw(slot.filled),
            ahead: (slot.ahead != UNKNOWN).then(|| Qty::from_raw(slot.ahead)),
            tif: slot.tif,
            trigger: (slot.trigger != 0).then(|| state.px_of(slot.trigger)),
        })
    }

    pub fn last(&self, lane: Lane) -> Option<Px> {
        let state = &self.lanes[self.known(lane)?];
        state.last.map(|t| state.px_of(t))
    }

    fn known(&self, lane: Lane) -> Option<usize> {
        let l = usize::from(lane.0);
        self.lanes.get(l)?.instrument.map(|_| l)
    }

    fn bound(&self, lane: Lane, book: &Book) -> Option<usize> {
        let l = usize::from(lane.0);
        (self.lanes.get(l)?.instrument? == book.instrument()).then_some(l)
    }

    fn admit(&mut self, ask: &Ask, book: &Book) -> Result<Admitted, Why> {
        let lane = self.bound(ask.lane, book).ok_or(Why::UnknownLane)?;
        let state = &self.lanes[lane];
        if !ask.qty.is_positive() {
            return Err(Why::BadQty);
        }
        if self.index.get(ask.coid.0).is_some() {
            return Err(Why::Duplicate);
        }
        let px = match ask.kind {
            Kind::Stop { trigger, then } => {
                let trigger = state
                    .tick_of(trigger)
                    .filter(|t| *t > 0)
                    .ok_or(Why::BadPx)?;
                let slot = Slot {
                    trigger,
                    ..Slot::EMPTY
                };
                return self.wait(ask, slot, then);
            }
            Kind::Trail { gap, step, then } => {
                let (gap, held) = match gap {
                    Gap::Amount(by) => (state.tick_of(by), TRAIL),
                    Gap::Fraction(f) => (
                        i32::try_from(f.raw()).ok().filter(|f| i64::from(*f) < ONE),
                        TRAIL | FRACTION,
                    ),
                };
                let slot = Slot {
                    gap: gap.filter(|g| *g > 0).ok_or(Why::BadGap)?,
                    step: state.tick_of(step).filter(|t| *t >= 0).ok_or(Why::BadPx)?,
                    held,
                    ..Slot::EMPTY
                };
                return self.wait(ask, slot, then);
            }
            Kind::Limit(px) => state.tick_of(px).filter(|t| *t > 0).ok_or(Why::BadPx)?,
            Kind::Market { band } => {
                let band = state.tick_of(band).filter(|t| *t >= 0).ok_or(Why::BadPx)?;
                let from = state
                    .last
                    .or_else(|| {
                        book.best(opposite(ask.side))
                            .and_then(|l| state.tick_of(l.px))
                    })
                    .ok_or(Why::NoMarket)?;
                match ask.side {
                    Side::Buy => from.checked_add(band).ok_or(Why::BadPx)?,
                    Side::Sell => from.saturating_sub(band).max(1),
                }
            }
        };
        if ask.post_only && state.crosses(book, ask.side, px) {
            return Err(Why::WouldTake);
        }
        if matches!(ask.tif, Tif::Day | Tif::Gtc) && self.free.is_none() {
            return Err(Why::Full);
        }
        Ok(Admitted::Enters(Entering {
            coid: ask.coid,
            lane,
            side: ask.side,
            px,
            leaves: ask.qty.raw(),
        }))
    }

    fn wait(&mut self, ask: &Ask, slot: Slot, then: Then) -> Result<Admitted, Why> {
        let state = &self.lanes[usize::from(ask.lane.0)];
        let (past, how) = match then {
            Then::Market { band } => (band, MARKET),
            Then::Within(by) => (by, 0),
        };
        let mut slot = Slot {
            coid: ask.coid.0,
            qty: ask.qty.raw(),
            ahead: UNKNOWN,
            within: state.tick_of(past).filter(|t| *t >= 0).ok_or(Why::BadPx)?,
            lane: ask.lane.0,
            side: ask.side,
            tif: ask.tif,
            held: slot.held | HELD | how,
            ..slot
        };
        if ask.post_only {
            return Err(Why::WouldTake);
        }
        if let Some(last) = state.last {
            if slot.is(TRAIL) {
                slot.trigger = want(&slot, last).ok_or(Why::BadGap)?;
            } else if reached(slot.side, last, slot.trigger) {
                return Err(Why::Through);
            }
        }
        let ix = self.free.ok_or(Why::Full)?;
        self.free = self.slots[ix.get()].next;
        self.slots[ix.get()] = slot;
        self.index.insert(slot.coid, ix);
        self.hang(ix);
        Ok(Admitted::Waits)
    }

    fn revise(
        &self,
        coid: ClientOrderId,
        px: Option<Px>,
        qty: Option<Qty>,
        book: &Book,
    ) -> Result<Revised, Why> {
        let ix = self.index.get(coid.0).ok_or(Why::UnknownOrder)?;
        let slot = self.slots[ix.get()];
        let state = &self.lanes[usize::from(slot.lane)];
        if state.instrument != Some(book.instrument()) {
            return Err(Why::UnknownLane);
        }
        let held = slot.is(HELD);
        let from = if held { slot.trigger } else { slot.px };
        let to = match px {
            Some(_) if slot.is(TRAIL) => return Err(Why::BadPx),
            Some(p) => state.tick_of(p).filter(|t| *t > 0).ok_or(Why::BadPx)?,
            None => from,
        };
        let total = qty.map_or(slot.qty, Qty::raw);
        if total <= slot.filled {
            return Err(Why::BadQty);
        }
        if to == from && total == slot.qty {
            return Err(Why::NoChange);
        }
        if held && to != from && state.last.is_some_and(|t| reached(slot.side, t, to)) {
            return Err(Why::Through);
        }
        if slot.post && to != from && state.crosses(book, slot.side, to) {
            return Err(Why::WouldTake);
        }
        Ok(Revised {
            ix,
            px: to,
            qty: total,
        })
    }

    fn enter(
        &mut self,
        now: Time,
        e: &Entering,
        tif: Tif,
        book: &Book,
        sink: &mut impl Sink,
    ) -> i64 {
        let short =
            tif == Tif::Fok && self.lanes[e.lane].open(book, e.side, e.px, e.leaves) < e.leaves;
        if short {
            0
        } else {
            self.take(now, e, book, sink)
        }
    }

    fn take(&mut self, now: Time, e: &Entering, book: &Book, sink: &mut impl Sink) -> i64 {
        let state = &mut self.lanes[e.lane];
        let prices = *state;
        let mut leaves = e.leaves;
        state.sweep(book, e.side, e.px, e.leaves, &mut |t, qty| {
            leaves -= qty;
            sink.put(Out {
                coid: e.coid,
                at: now,
                what: What::Filled {
                    px: prices.px_of(t),
                    qty: Qty::from_raw(qty),
                    leaves: Qty::from_raw(leaves),
                    liquidity: Liquidity::Taker,
                },
            });
        })
    }

    fn join(&mut self, ix: Ix, book: &Book) {
        let slot = self.slots[ix.get()];
        let l = usize::from(slot.lane);
        let state = &self.lanes[l];
        let hidden = book
            .seen_to(slot.side)
            .and_then(|edge| state.tick_of(edge))
            .is_some_and(|edge| better(slot.side, edge, slot.px));
        let ahead = match book.level(slot.side, state.px_of(slot.px)) {
            Some(level) => level.qty.raw(),
            None if hidden || !book.is_usable() => UNKNOWN,
            None => 0,
        };
        let mut prev = None;
        let mut next = state.heads[row(slot.side)];
        while let Some(j) = next {
            let other = &self.slots[j.get()];
            if better(slot.side, slot.px, other.px) {
                break;
            }
            prev = next;
            next = other.next;
        }
        self.slots[ix.get()].ahead = ahead;
        self.link(ix, prev, next);
    }

    fn hang(&mut self, ix: Ix) {
        let slot = self.slots[ix.get()];
        let mut prev = None;
        let mut next = *self.lanes[usize::from(slot.lane)].head(slot.held, slot.side);
        while let Some(j) = next {
            let other = &self.slots[j.get()];
            if !slot.is(TRAIL) && better(opposite(slot.side), slot.trigger, other.trigger) {
                break;
            }
            prev = next;
            next = other.next;
        }
        self.link(ix, prev, next);
    }

    fn link(&mut self, ix: Ix, prev: Option<Ix>, next: Option<Ix>) {
        let own = &mut self.slots[ix.get()];
        own.prev = prev;
        own.next = next;
        let (lane, held, side) = (usize::from(own.lane), own.held, own.side);
        match prev {
            Some(p) => self.slots[p.get()].next = Some(ix),
            None => *self.lanes[lane].head(held, side) = Some(ix),
        }
        if let Some(n) = next {
            self.slots[n.get()].prev = Some(ix);
        }
    }

    fn unlink(&mut self, ix: Ix) {
        let slot = self.slots[ix.get()];
        match slot.prev {
            Some(p) => self.slots[p.get()].next = slot.next,
            None => *self.lanes[usize::from(slot.lane)].head(slot.held, slot.side) = slot.next,
        }
        if let Some(n) = slot.next {
            self.slots[n.get()].prev = slot.prev;
        }
    }

    fn release(&mut self, ix: Ix) {
        self.index.remove(self.slots[ix.get()].coid);
        self.slots[ix.get()] = Slot {
            next: self.free,
            ..Slot::EMPTY
        };
        self.free = Some(ix);
    }

    fn fill(&mut self, now: Time, ix: Ix, qty: i64, sink: &mut impl Sink) {
        let slot = &mut self.slots[ix.get()];
        slot.filled += qty;
        let slot = *slot;
        let leaves = slot.qty - slot.filled;
        sink.put(Out {
            coid: ClientOrderId(slot.coid),
            at: now,
            what: What::Filled {
                px: self.lanes[usize::from(slot.lane)].px_of(slot.px),
                qty: Qty::from_raw(qty),
                leaves: Qty::from_raw(leaves),
                liquidity: Liquidity::Maker,
            },
        });
        if leaves == 0 {
            self.unlink(ix);
            self.release(ix);
        }
    }

    fn hit(&mut self, now: Time, l: usize, side: Side, t: i32, qty: i64, sink: &mut impl Sink) {
        let mut given = 0;
        let mut next = self.lanes[l].heads[row(side)];
        while let Some(ix) = next {
            let slot = &mut self.slots[ix.get()];
            if better(side, t, slot.px) || given == qty {
                break;
            }
            next = slot.next;
            if slot.px != t {
                slot.ahead = 0;
            }
            let left = qty - given;
            let eaten = if slot.ahead == UNKNOWN {
                left
            } else {
                slot.ahead.min(left)
            };
            if slot.ahead != UNKNOWN {
                slot.ahead -= eaten;
            }
            let fill = (slot.qty - slot.filled).min(left - eaten);
            if fill > 0 {
                given += fill;
                self.fill(now, ix, fill, sink);
            }
        }
    }

    fn cross(&mut self, now: Time, l: usize, side: Side, book: &Book, sink: &mut impl Sink) {
        let mut next = self.lanes[l].heads[row(side)];
        while let Some(ix) = next {
            let slot = self.slots[ix.get()];
            next = slot.next;
            let leaves = slot.qty - slot.filled;
            let got = self.lanes[l].sweep(book, side, slot.px, leaves, &mut |_, _| {});
            if got == 0 {
                break;
            }
            self.fill(now, ix, got, sink);
        }
    }

    fn fire(&mut self, now: Time, l: usize, side: Side, t: i32, book: &Book, sink: &mut impl Sink) {
        loop {
            let head = match side {
                Side::Buy => self.lanes[l].up,
                Side::Sell => self.lanes[l].down,
            };
            match head {
                Some(ix) if reached(side, t, self.slots[ix.get()].trigger) => {
                    self.run(now, ix, t, book, sink);
                }
                _ => return,
            }
        }
    }

    fn trail(&mut self, now: Time, l: usize, t: i32, book: &Book, sink: &mut impl Sink) {
        let mut next = self.lanes[l].trails;
        while let Some(ix) = next {
            let slot = &mut self.slots[ix.get()];
            next = slot.next;
            if slot.trigger != 0 && reached(slot.side, t, slot.trigger) {
                self.run(now, ix, t, book, sink);
            } else {
                follow(slot, t);
            }
        }
    }

    fn run(&mut self, now: Time, ix: Ix, last: i32, book: &Book, sink: &mut impl Sink) {
        self.unlink(ix);
        let held = self.slots[ix.get()];
        let lane = usize::from(held.lane);
        let coid = ClientOrderId(held.coid);
        sink.put(Out {
            coid,
            at: now,
            what: What::Triggered {
                trigger: self.lanes[lane].px_of(held.trigger),
            },
        });
        let entering = Entering {
            coid,
            lane,
            side: held.side,
            px: limit(&held, last),
            leaves: held.qty,
        };
        let got = self.enter(now, &entering, held.tif, book, sink);
        if got < held.qty && matches!(held.tif, Tif::Day | Tif::Gtc) {
            self.slots[ix.get()] = Slot {
                coid: held.coid,
                qty: held.qty,
                filled: got,
                px: entering.px,
                lane: held.lane,
                side: held.side,
                tif: held.tif,
                ..Slot::EMPTY
            };
            self.join(ix, book);
            return;
        }
        if got < held.qty {
            sink.put(Out {
                coid,
                at: now,
                what: What::Canceled,
            });
        }
        self.release(ix);
    }

    fn each_at(&mut self, l: usize, side: Side, t: i32, mut f: impl FnMut(&mut Slot)) {
        let mut next = self.lanes[l].heads[row(side)];
        while let Some(ix) = next {
            let slot = &mut self.slots[ix.get()];
            if better(side, t, slot.px) {
                break;
            }
            next = slot.next;
            if slot.px == t {
                f(slot);
            }
        }
    }

    fn end(
        &mut self,
        now: Time,
        lane: Option<Lane>,
        day_only: bool,
        what: What,
        sink: &mut impl Sink,
    ) {
        for l in 0..self.lanes.len() {
            if lane.is_some_and(|only| usize::from(only.0) != l) {
                continue;
            }
            let state = &self.lanes[l];
            let [bids, asks] = state.heads;
            for head in [bids, asks, state.down, state.up, state.trails] {
                let mut next = head;
                while let Some(ix) = next {
                    let slot = self.slots[ix.get()];
                    next = slot.next;
                    if day_only && slot.tif != Tif::Day {
                        continue;
                    }
                    self.unlink(ix);
                    self.release(ix);
                    sink.put(Out {
                        coid: ClientOrderId(slot.coid),
                        at: now,
                        what,
                    });
                }
            }
        }
    }
}
