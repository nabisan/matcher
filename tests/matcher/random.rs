use book::{Action, Attrib, Book, Change, Diff, Inferred, Level, Msg, Reason, Top};
use expect_test::expect;
use matcher::{Ask, DEPTH, Kind, Lane, Out, Queue, Sink, Then, Tif, What, Why};
use time_ns::Time;
use venue::{ClientOrderId, Gap, Liquidity, Px, Qty, Side, Ts};

use crate::common::{Store, at, id, line, px, spec};
use crate::waits::Wait;

pub(crate) const TICK: i64 = 50_000_000;
pub(crate) const UNIT: i64 = 1_000_000_000;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> i64 {
        i64::try_from(self.next() % n).expect("small")
    }

    fn side(&mut self) -> Side {
        if self.below(2) == 0 {
            Side::Buy
        } else {
            Side::Sell
        }
    }
}

struct Keep(Vec<Out>);

impl Sink for Keep {
    fn put(&mut self, out: Out) {
        self.0.push(out);
    }
}

#[derive(Clone, Copy)]
struct Mine {
    coid: u64,
    side: Side,
    tick: i64,
    qty: i64,
    filled: i64,
    ahead: Option<i64>,
    tif: Tif,
    post: bool,
    joined: u64,
}

pub(crate) struct Model {
    queue: Queue,
    slots: usize,
    orders: Vec<Mine>,
    pub(crate) held: Vec<Wait>,
    taken: Vec<(Side, i64, i64)>,
    pub(crate) last: Option<i64>,
    joins: u64,
    pub(crate) arrivals: u64,
    out: Vec<Out>,
}

pub(crate) enum Entry {
    Now(i64),
    Later(Wait),
}

pub(crate) struct Entering {
    pub(crate) coid: u64,
    pub(crate) side: Side,
    pub(crate) limit: i64,
    pub(crate) qty: i64,
    pub(crate) tif: Tif,
    pub(crate) post: bool,
}

fn away(side: Side) -> Side {
    match side {
        Side::Buy => Side::Sell,
        Side::Sell => Side::Buy,
    }
}

pub(crate) fn ticks(p: Px) -> Option<i64> {
    (p.raw() % TICK == 0).then_some(p.raw() / TICK)
}

pub(crate) fn price(t: i64) -> Px {
    Px::from_raw(t * TICK)
}

fn beats(side: Side, a: i64, b: i64) -> bool {
    match side {
        Side::Buy => a > b,
        Side::Sell => a < b,
    }
}

fn tradable(side: Side, level: i64, limit: i64) -> bool {
    level == limit || beats(side, limit, level)
}

fn shown(book: &Book, side: Side) -> Vec<(i64, i64)> {
    book.levels(side)
        .map(|l| (ticks(l.px).expect("on tick"), l.qty.raw()))
        .collect()
}

impl Model {
    fn new(queue: Queue, slots: usize) -> Model {
        Model {
            queue,
            slots,
            orders: Vec::new(),
            held: Vec::new(),
            taken: Vec::new(),
            last: None,
            joins: 0,
            arrivals: 0,
            out: Vec::new(),
        }
    }

    pub(crate) fn say(&mut self, coid: u64, now: Time, what: What) {
        self.out.push(Out {
            coid: ClientOrderId(coid),
            at: now,
            what,
        });
    }

    fn ranked(&self, side: Side) -> Vec<u64> {
        let mut v: Vec<Mine> = self
            .orders
            .iter()
            .filter(|o| o.side == side)
            .copied()
            .collect();
        v.sort_by_key(|o| {
            (
                match side {
                    Side::Buy => -o.tick,
                    Side::Sell => o.tick,
                },
                o.joined,
            )
        });
        v.iter().map(|o| o.coid).collect()
    }

    fn find(&mut self, coid: u64) -> Option<&mut Mine> {
        self.orders.iter_mut().find(|o| o.coid == coid)
    }

    fn drop_order(&mut self, coid: u64) {
        self.orders.retain(|o| o.coid != coid);
    }

    fn sweep(
        &mut self,
        book: &Book,
        side: Side,
        limit: i64,
        want: i64,
        keep: bool,
    ) -> Vec<(i64, i64)> {
        let from = away(side);
        let mut taken = self.taken.clone();
        let mut fills = Vec::new();
        let mut got = 0;
        for (t, qty) in shown(book, from) {
            if got == want {
                break;
            }
            if !tradable(side, t, limit) {
                break;
            }
            let at = taken.iter().position(|e| e.0 == from && e.1 == t);
            let open = qty - at.map_or(0, |i| taken[i].2);
            if open <= 0 {
                continue;
            }
            let fill = open.min(want - got);
            match at {
                Some(i) => taken[i].2 += fill,
                None if taken.iter().filter(|e| e.0 == from).count() == DEPTH => break,
                None => taken.push((from, t, fill)),
            }
            got += fill;
            fills.push((t, fill));
        }
        if keep {
            self.taken = taken;
        }
        fills
    }

    fn crosses(book: &Book, side: Side, limit: i64) -> bool {
        shown(book, away(side))
            .first()
            .is_some_and(|l| tradable(side, l.0, limit))
    }

    fn take(&mut self, now: Time, coid: u64, order: (Side, i64, i64), book: &Book) -> i64 {
        let (side, limit, want) = order;
        let mut leaves = want;
        for (t, qty) in self.sweep(book, side, limit, want, true) {
            leaves -= qty;
            self.say(
                coid,
                now,
                What::Filled {
                    px: price(t),
                    qty: Qty::from_raw(qty),
                    leaves: Qty::from_raw(leaves),
                    liquidity: Liquidity::Taker,
                },
            );
        }
        want - leaves
    }

    fn place(&mut self, coid: u64, book: &Book) {
        self.joins += 1;
        let joined = self.joins;
        let o = *self.find(coid).expect("order");
        let level = book.level(o.side, price(o.tick)).map(|l| l.qty.raw());
        let hidden = book
            .seen_to(o.side)
            .and_then(ticks)
            .is_some_and(|edge| beats(o.side, edge, o.tick));
        let ahead = match level {
            Some(qty) => Some(qty),
            None if hidden || !book.is_usable() => None,
            None => Some(0),
        };
        let own = self.find(coid).expect("order");
        own.ahead = ahead;
        own.joined = joined;
    }

    pub(crate) fn open(&self) -> usize {
        self.orders.len() + self.held.len()
    }

    pub(crate) fn full(&self) -> bool {
        self.open() == self.slots
    }

    fn admit(&self, ask: &Ask, book: &Book) -> Result<Entry, Why> {
        if !ask.qty.is_positive() {
            return Err(Why::BadQty);
        }
        if self.orders.iter().any(|o| o.coid == ask.coid.0) || self.waits(ask.coid.0) {
            return Err(Why::Duplicate);
        }
        let limit = match ask.kind {
            Kind::Stop { trigger, then } => return self.stop(ask, trigger, then),
            Kind::Trail { gap, step, then } => return self.trailing(ask, gap, step, then),
            Kind::Limit(p) => ticks(p).filter(|t| *t > 0).ok_or(Why::BadPx)?,
            Kind::Market { band } => {
                let band = ticks(band).filter(|t| *t >= 0).ok_or(Why::BadPx)?;
                let best = shown(book, away(ask.side)).first().map(|l| l.0);
                let from = self.last.or(best).ok_or(Why::NoMarket)?;
                match ask.side {
                    Side::Buy => from + band,
                    Side::Sell => (from - band).max(1),
                }
            }
        };
        if ask.post_only && Model::crosses(book, ask.side, limit) {
            return Err(Why::WouldTake);
        }
        if matches!(ask.tif, Tif::Day | Tif::Gtc) && self.full() {
            return Err(Why::Full);
        }
        Ok(Entry::Now(limit))
    }

    fn submit(&mut self, now: Time, ask: &Ask, book: &Book) {
        let coid = ask.coid.0;
        let entry = match self.admit(ask, book) {
            Ok(entry) => entry,
            Err(why) => return self.say(coid, now, What::Rejected(why)),
        };
        self.say(coid, now, What::Accepted);
        match entry {
            Entry::Later(wait) => self.hold(wait),
            Entry::Now(limit) => self.enter(
                now,
                &Entering {
                    coid,
                    side: ask.side,
                    limit,
                    qty: ask.qty.raw(),
                    tif: ask.tif,
                    post: ask.post_only,
                },
                book,
            ),
        }
    }

    pub(crate) fn enter(&mut self, now: Time, e: &Entering, book: &Book) {
        let (coid, want) = (e.coid, e.qty);
        let enough: i64 = self
            .sweep(book, e.side, e.limit, want, false)
            .iter()
            .map(|f| f.1)
            .sum();
        let got = if e.tif == Tif::Fok && enough < want {
            0
        } else {
            self.take(now, coid, (e.side, e.limit, want), book)
        };
        if got == want {
            return;
        }
        if matches!(e.tif, Tif::Ioc | Tif::Fok) {
            return self.say(coid, now, What::Canceled);
        }
        self.orders.push(Mine {
            coid,
            side: e.side,
            tick: e.limit,
            qty: want,
            filled: got,
            ahead: None,
            tif: e.tif,
            post: e.post,
            joined: 0,
        });
        self.place(coid, book);
    }

    fn revise(
        &self,
        coid: u64,
        p: Option<Px>,
        qty: Option<Qty>,
        book: &Book,
    ) -> Result<(i64, i64), Why> {
        let o = self
            .orders
            .iter()
            .find(|o| o.coid == coid)
            .ok_or(Why::UnknownOrder)?;
        let to = match p {
            Some(p) => ticks(p).filter(|t| *t > 0).ok_or(Why::BadPx)?,
            None => o.tick,
        };
        let total = qty.map_or(o.qty, Qty::raw);
        if total <= o.filled {
            return Err(Why::BadQty);
        }
        if to == o.tick && total == o.qty {
            return Err(Why::NoChange);
        }
        if o.post && to != o.tick && Model::crosses(book, o.side, to) {
            return Err(Why::WouldTake);
        }
        Ok((to, total))
    }

    fn amend(&mut self, now: Time, coid: u64, p: Option<Px>, qty: Option<Qty>, book: &Book) {
        if self.waits(coid) {
            return self.retarget(now, coid, p, qty);
        }
        let (to, total) = match self.revise(coid, p, qty, book) {
            Ok(r) => r,
            Err(why) => return self.say(coid, now, What::AmendRejected(why)),
        };
        let o = self.find(coid).expect("order");
        let moved = to != o.tick || total > o.qty;
        o.tick = to;
        o.qty = total;
        let (side, filled) = (o.side, o.filled);
        self.say(
            coid,
            now,
            What::Amended {
                px: price(to),
                qty: Qty::from_raw(total),
            },
        );
        if !moved {
            return;
        }
        let want = total - filled;
        let got = self.take(now, coid, (side, to, want), book);
        self.find(coid).expect("order").filled += got;
        if got == want {
            self.drop_order(coid);
        } else {
            self.place(coid, book);
        }
    }

    fn cancel(&mut self, now: Time, coid: u64) {
        if self.orders.iter().any(|o| o.coid == coid) || self.waits(coid) {
            self.drop_order(coid);
            self.held.retain(|w| w.coid != coid);
            self.say(coid, now, What::Canceled);
        } else {
            self.say(coid, now, What::CancelRejected(Why::UnknownOrder));
        }
    }

    fn end(&mut self, now: Time, day_only: bool, what: What) {
        for side in [Side::Buy, Side::Sell] {
            for coid in self.ranked(side) {
                let o = *self.find(coid).expect("order");
                if day_only && o.tif != Tif::Day {
                    continue;
                }
                self.drop_order(coid);
                self.say(coid, now, what);
            }
        }
        for w in self.lined(|_| true) {
            if day_only && w.tif != Tif::Day {
                continue;
            }
            self.held.retain(|h| h.coid != w.coid);
            self.say(w.coid, now, what);
        }
    }

    fn give(&mut self, now: Time, coid: u64, qty: i64) {
        let o = self.find(coid).expect("order");
        o.filled += qty;
        let o = *o;
        self.say(
            coid,
            now,
            What::Filled {
                px: price(o.tick),
                qty: Qty::from_raw(qty),
                leaves: Qty::from_raw(o.qty - o.filled),
                liquidity: Liquidity::Maker,
            },
        );
        if o.qty == o.filled {
            self.drop_order(coid);
        }
    }

    fn trade(&mut self, now: Time, book: &Book, p: Px, qty: Qty, aggressor: Option<Side>) {
        let Some(t) = ticks(p) else {
            return;
        };
        self.last = Some(t);
        for side in [Side::Buy, Side::Sell] {
            if aggressor == Some(side) {
                continue;
            }
            let mut given = 0;
            for coid in self.ranked(side) {
                let o = self.find(coid).expect("order");
                if beats(side, t, o.tick) || given == qty.raw() {
                    break;
                }
                if o.tick != t {
                    o.ahead = Some(0);
                }
                let left = qty.raw() - given;
                let eaten = match o.ahead {
                    Some(ahead) => {
                        let eaten = ahead.min(left);
                        o.ahead = Some(ahead - eaten);
                        eaten
                    }
                    None => left,
                };
                let fill = (o.qty - o.filled).min(left - eaten);
                if fill > 0 {
                    given += fill;
                    self.give(now, coid, fill);
                }
            }
        }
        self.stops(now, t, book);
    }

    fn shrink(&mut self, book: &Book, side: Side, p: Px, by: Qty) {
        if self.queue == Queue::Behind {
            return;
        }
        let Some(t) = ticks(p) else {
            return;
        };
        let before = book.level(side, p).map_or(0, |l| l.qty.raw()) + by.raw();
        for o in &mut self.orders {
            if o.side == side
                && o.tick == t
                && let Some(ahead) = o.ahead
            {
                let cut = i128::from(by.raw()) * i128::from(ahead) / i128::from(before);
                let cut = i64::try_from(cut).expect("fits").min(by.raw()).min(ahead);
                o.ahead = Some(ahead - cut);
            }
        }
    }

    fn book(&mut self, now: Time, book: &Book, changes: &[Change]) {
        if !book.is_usable() {
            self.taken.clear();
            return;
        }
        for c in changes {
            let t = ticks(c.px).expect("on tick");
            let most = match c.action {
                Action::New | Action::Update | Action::Reveal => c.qty.raw(),
                Action::Delete => {
                    self.taken.retain(|e| !(e.0 == c.side && e.1 == t));
                    0
                }
                Action::OutOfView => continue,
            };
            for o in &mut self.orders {
                if o.side == c.side && o.tick == t {
                    o.ahead = o.ahead.map_or(Some(most), |a| Some(a.min(most)));
                }
            }
        }
        for side in [Side::Buy, Side::Sell] {
            for coid in self.ranked(side) {
                let o = *self.find(coid).expect("order");
                let got: i64 = self
                    .sweep(book, side, o.tick, o.qty - o.filled, true)
                    .iter()
                    .map(|f| f.1)
                    .sum();
                if got == 0 {
                    break;
                }
                self.give(now, coid, got);
            }
        }
    }
}

fn top(r: &mut Rng, mid: i64, side: Side) -> Vec<Level> {
    let count = r.below(6);
    let mut offsets: Vec<i64> = Vec::new();
    while i64::try_from(offsets.len()).expect("small") < count {
        let k = r.below(8) + 1;
        if !offsets.contains(&k) {
            offsets.push(k);
        }
    }
    offsets
        .into_iter()
        .map(|k| Level {
            px: price(match side {
                Side::Buy => mid - k,
                Side::Sell => mid + k,
            }),
            qty: Qty::from_raw((r.below(400) + 1) * UNIT),
            orders: None,
        })
        .collect()
}

struct Tally {
    events: usize,
    fills: usize,
    rejects: usize,
    fired: usize,
    peak: usize,
    digest: u64,
}

struct Run<'a> {
    engine: matcher::Engine<'a>,
    model: Model,
    lane: Lane,
    book: Book,
    diff: Diff,
    attrib: Attrib,
    inferred: Vec<Inferred>,
    keep: Keep,
    tally: Tally,
    known: Vec<u64>,
    seed: u64,
    step: i64,
    mid: i64,
    next: u64,
    held: bool,
}

impl Run<'_> {
    fn check(&mut self, what: &str) {
        let (seed, step) = (self.seed, self.step);
        assert_eq!(
            self.keep.0, self.model.out,
            "seed {seed} step {step}: {what}"
        );
        for &coid in &self.known {
            let got = self.engine.open(ClientOrderId(coid)).map(|o| {
                (
                    o.side,
                    o.px,
                    o.qty.raw(),
                    o.filled.raw(),
                    o.ahead.map(Qty::raw),
                    o.tif,
                    o.trigger,
                )
            });
            let resting = self
                .model
                .orders
                .iter()
                .find(|o| o.coid == coid)
                .map(|o| (o.side, price(o.tick), o.qty, o.filled, o.ahead, o.tif, None));
            let waiting = self.model.held.iter().find(|w| w.coid == coid).map(|w| {
                (
                    w.side,
                    price(0),
                    w.qty,
                    0,
                    None,
                    w.tif,
                    w.trigger.map(price),
                )
            });
            let want = resting.or(waiting);
            assert_eq!(got, want, "seed {seed} step {step}: {what}: c{coid}");
        }
        self.tally.peak = self.tally.peak.max(self.model.open());
        for out in self.keep.0.drain(..) {
            self.tally.events += 1;
            match out.what {
                What::Filled { .. } => self.tally.fills += 1,
                What::Rejected(_) | What::AmendRejected(_) | What::CancelRejected(_) => {
                    self.tally.rejects += 1;
                }
                What::Triggered { .. } => self.tally.fired += 1,
                _ => {}
            }
            for b in line(&out).bytes() {
                self.tally.digest ^= u64::from(b);
                self.tally.digest = self.tally.digest.wrapping_mul(0x100_0000_01b3);
            }
        }
        self.model.out.clear();
    }

    fn pick(&self, r: &mut Rng) -> u64 {
        let resting = self.model.orders.iter().map(|o| o.coid);
        let live: Vec<u64> = resting
            .chain(self.model.held.iter().map(|w| w.coid))
            .collect();
        if live.is_empty() || r.below(8) == 0 {
            u64::try_from(r.below(40)).expect("small") + 101
        } else {
            live[usize::try_from(r.below(live.len() as u64)).expect("small")]
        }
    }

    fn waiting(r: &mut Rng, near: i64) -> Kind {
        let ticks = |r: &mut Rng, n: u64| Px::from_raw(r.below(n) * TICK);
        let past = match r.below(8) {
            0 => Px::from_raw(1),
            _ => ticks(r, 4),
        };
        let then = if r.below(2) == 0 {
            Then::Within(past)
        } else {
            Then::Market { band: past }
        };
        match r.below(10) {
            0..=4 => Kind::Stop {
                trigger: price(near),
                then,
            },
            5 => Kind::Stop {
                trigger: Px::from_raw(near * TICK + 1),
                then,
            },
            6 | 7 => Kind::Trail {
                gap: Gap::Amount(ticks(r, 5)),
                step: ticks(r, 3),
                then,
            },
            _ => Kind::Trail {
                gap: Gap::Fraction(Px::from_raw(
                    [0, 400_000, 1_000_000, 2_500_000, UNIT]
                        [usize::try_from(r.below(5)).expect("small")],
                )),
                step: ticks(r, 3),
                then,
            },
        }
    }

    fn packet(&mut self, r: &mut Rng, now: Time) {
        self.mid = (self.mid + r.below(3) - 1).clamp(1990, 2010);
        let (bids, asks) = (top(r, self.mid, Side::Buy), top(r, self.mid, Side::Sell));
        self.book
            .replace(
                Ts::local(now),
                Top {
                    bids: &bids,
                    asks: &asks,
                },
                &mut self.diff,
            )
            .expect("replace");
        let traded = Qty::from_raw(r.below(300) * UNIT);
        let last = price(self.mid + r.below(5) - 2);
        self.attrib
            .run(self.diff.shrinks(), traded, Some(last), &mut self.inferred)
            .expect("attrib");
        for i in &self.inferred {
            match *i {
                Inferred::Trade { px, qty, aggressor } => {
                    self.engine.trade(
                        now,
                        self.lane,
                        &self.book,
                        px,
                        qty,
                        Some(aggressor),
                        &mut self.keep,
                    );
                    self.model.trade(now, &self.book, px, qty, Some(aggressor));
                }
                Inferred::Cancel { side, px, qty } => {
                    self.engine.shrink(self.lane, &self.book, side, px, qty);
                    self.model.shrink(&self.book, side, px, qty);
                }
                Inferred::Hidden { .. } => {}
            }
        }
        self.engine.book(
            now,
            self.lane,
            &self.book,
            self.diff.changes(),
            &mut self.keep,
        );
        self.model.book(now, &self.book, self.diff.changes());
        self.check("packet");
    }

    fn trade(&mut self, r: &mut Rng, now: Time) {
        let p = price(self.mid + r.below(9) - 4);
        let qty = Qty::from_raw((r.below(300) + 1) * UNIT);
        let aggressor = match r.below(3) {
            0 => Some(Side::Buy),
            1 => Some(Side::Sell),
            _ => None,
        };
        self.engine.trade(
            now,
            self.lane,
            &self.book,
            p,
            qty,
            aggressor,
            &mut self.keep,
        );
        self.model.trade(now, &self.book, p, qty, aggressor);
        self.check("trade");
    }

    fn submit(&mut self, r: &mut Rng, now: Time) {
        let coid = if r.below(12) == 0 {
            self.pick(r)
        } else {
            self.next += 1;
            self.next
        };
        if !self.known.contains(&coid) {
            self.known.push(coid);
        }
        let near = self.mid + r.below(13) - 6;
        let kind = match r.below(30) {
            0..=5 => Kind::Market {
                band: Px::from_raw(r.below(4) * TICK),
            },
            6 => Kind::Limit(Px::from_raw(near * TICK + 1)),
            _ => Kind::Limit(price(near)),
        };
        let kind = if self.held && r.below(3) == 0 {
            Run::waiting(r, near)
        } else {
            kind
        };
        let ask = Ask {
            coid: ClientOrderId(coid),
            lane: self.lane,
            side: r.side(),
            qty: Qty::from_raw(r.below(400) * UNIT),
            kind,
            tif: match r.below(8) {
                0 => Tif::Ioc,
                1 => Tif::Fok,
                2 => Tif::Gtc,
                _ => Tif::Day,
            },
            post_only: r.below(8) == 0,
        };
        self.engine.submit(now, &ask, &self.book, &mut self.keep);
        self.model.submit(now, &ask, &self.book);
        self.check("submit");
    }

    fn amend(&mut self, r: &mut Rng, now: Time) {
        let coid = self.pick(r);
        let p = (r.below(3) > 0).then(|| price(self.mid + r.below(13) - 6));
        let qty = (r.below(3) > 0).then(|| Qty::from_raw(r.below(400) * UNIT));
        self.engine
            .amend(now, ClientOrderId(coid), p, qty, &self.book, &mut self.keep);
        self.model.amend(now, coid, p, qty, &self.book);
        self.check("amend");
    }

    fn cancel(&mut self, r: &mut Rng, now: Time) {
        let coid = self.pick(r);
        self.engine.cancel(now, ClientOrderId(coid), &mut self.keep);
        self.model.cancel(now, coid);
        self.check("cancel");
    }

    fn rare(&mut self, r: &mut Rng, now: Time) {
        match r.below(6) {
            0 => {
                self.engine.cancel_all(now, Some(self.lane), &mut self.keep);
                self.model.end(now, false, What::Canceled);
                self.check("cancel all");
            }
            1 => {
                self.engine.expire(now, &mut self.keep);
                self.model.end(now, true, What::Expired);
                self.check("expire");
            }
            2 if self.book.is_usable() => {
                let seq = self.book.seq().map_or(1, |s| s + 1);
                self.book
                    .apply(&Msg::Clear {
                        instrument: id(),
                        seq,
                        ts: Ts::local(now),
                        why: Reason::Gap,
                    })
                    .expect("clear");
                self.engine
                    .book(now, self.lane, &self.book, &[], &mut self.keep);
                self.model.book(now, &self.book, &[]);
                self.check("gap");
            }
            _ => {}
        }
    }
}

fn run(seed: u64, queue: Queue, steps: i64, held: bool) -> Tally {
    const SLOTS: usize = 12;
    let mut store = Store::new(SLOTS, 32, 1);
    let mut engine = store.engine(queue);
    let lane = engine.lane(id(), px("0.05")).expect("lane");
    let mut run = Run {
        engine,
        model: Model::new(queue, SLOTS),
        lane,
        book: Book::new(id(), spec()).expect("spec"),
        diff: Diff::default(),
        attrib: Attrib::default(),
        inferred: Vec::new(),
        keep: Keep(Vec::new()),
        tally: Tally {
            events: 0,
            fills: 0,
            rejects: 0,
            fired: 0,
            peak: 0,
            digest: 0xcbf2_9ce4_8422_2325,
        },
        known: Vec::new(),
        seed,
        step: 0,
        mid: 2000,
        next: 100,
        held,
    };
    let mut r = Rng(seed);
    for step in 1..=steps {
        run.step = step;
        let now = at(step);
        match r.below(20) {
            0..=6 => run.packet(&mut r, now),
            7 | 8 => run.trade(&mut r, now),
            9..=14 => run.submit(&mut r, now),
            15 | 16 => run.amend(&mut r, now),
            17 | 18 => run.cancel(&mut r, now),
            _ => run.rare(&mut r, now),
        }
    }
    run.tally
}

pub(crate) fn against_reference() {
    for queue in [Queue::Behind, Queue::ProRata] {
        for seed in [1, 2, 3] {
            let t = run(seed, queue, 40_000, false);
            println!(
                "{queue:?} seed {seed}: 40000 steps, {} events, {} fills, {} rejects, most open {}, digest {:016x}",
                t.events, t.fills, t.rejects, t.peak, t.digest
            );
        }
    }
    expect!(
        r"
        Behind seed 1: 40000 steps, 32253 events, 8574 fills, 4825 rejects, most open 11, digest b9f9e723e80d2b05
        Behind seed 2: 40000 steps, 31984 events, 8587 fills, 4820 rejects, most open 12, digest 0c687bda23d263fd
        Behind seed 3: 40000 steps, 32028 events, 8600 fills, 4927 rejects, most open 12, digest 491194963a3d1469
        ProRata seed 1: 40000 steps, 32253 events, 8574 fills, 4825 rejects, most open 11, digest ffaf38d78de0d4f6
        ProRata seed 2: 40000 steps, 31985 events, 8588 fills, 4820 rejects, most open 12, digest 6dca3a909d7b1e76
        ProRata seed 3: 40000 steps, 32029 events, 8601 fills, 4927 rejects, most open 12, digest 0d831cd4bd76770b
        "
    );
}

pub(crate) fn stops_against_reference() {
    for queue in [Queue::Behind, Queue::ProRata] {
        for seed in [1, 2, 3] {
            let t = run(seed, queue, 40_000, true);
            println!(
                "{queue:?} seed {seed}: 40000 steps, {} events, {} fills, {} rejects, {} triggered, most open {}, digest {:016x}",
                t.events, t.fills, t.rejects, t.fired, t.peak, t.digest
            );
        }
    }
    expect!(
        r"
        Behind seed 1: 40000 steps, 29566 events, 6383 fills, 7305 rejects, 621 triggered, most open 12, digest b7dd639178b68c42
        Behind seed 2: 40000 steps, 29886 events, 6619 fills, 7283 rejects, 674 triggered, most open 12, digest 94676336a556f5e2
        Behind seed 3: 40000 steps, 30047 events, 6742 fills, 7375 rejects, 699 triggered, most open 12, digest f09e1d2956cfa970
        ProRata seed 1: 40000 steps, 29569 events, 6386 fills, 7305 rejects, 621 triggered, most open 12, digest fb34f5ff4124c87d
        ProRata seed 2: 40000 steps, 29886 events, 6619 fills, 7283 rejects, 674 triggered, most open 12, digest 94676336a556f5e2
        ProRata seed 3: 40000 steps, 30048 events, 6743 fills, 7375 rejects, 699 triggered, most open 12, digest 52cfb7289b0fd378
        "
    );
}
