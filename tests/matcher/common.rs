use book::{Attrib, Book, Depth, Diff, Inferred, Level, Spec, Top};
use matcher::{
    Ask, Config, Engine, Entry, Kind, Lane, LaneState, Mem, Out, Queue, Sink, Slot, Then, Tif, What,
};
use time_ns::Time;
use venue::{ClientOrderId, Gap, InstrumentId, Liquidity, Px, Qty, Side, Symbol, Ts, VenueId};

const START: i64 = 1_800_000_000_000_000_000;

pub(crate) fn id() -> InstrumentId {
    InstrumentId {
        venue: VenueId(7),
        symbol: Symbol::new("SBIN").expect("symbol"),
    }
}

pub(crate) fn other() -> InstrumentId {
    InstrumentId {
        venue: VenueId(7),
        symbol: Symbol::new("INFY").expect("symbol"),
    }
}

pub(crate) fn px(s: &str) -> Px {
    Px::lit(s)
}

pub(crate) fn q(s: &str) -> Qty {
    Qty::lit(s)
}

pub(crate) fn at(ms: i64) -> Time {
    Time::from_unix_ns(START + ms * 1_000_000)
}

pub(crate) fn n(x: impl std::fmt::Display) -> String {
    let s = x.to_string();
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

pub(crate) fn spec() -> Spec {
    Spec {
        tick: px("0.05"),
        depth: Depth::Top(5),
        span: 4096,
    }
}

pub(crate) fn line(o: &Out) -> String {
    let ms = (o.at.unix_ns() - START) / 1_000_000;
    let what = match o.what {
        What::Accepted => "accepted".to_owned(),
        What::Rejected(why) => format!("rejected: {why}"),
        What::Filled {
            px,
            qty,
            leaves,
            liquidity,
        } => format!(
            "filled {} @ {} {}, leaves {}",
            n(qty),
            n(px),
            match liquidity {
                Liquidity::Maker => "maker",
                Liquidity::Taker => "taker",
            },
            n(leaves)
        ),
        What::Amended { px, qty } => format!("amended {} @ {}", n(qty), n(px)),
        What::AmendRejected(why) => format!("amend rejected: {why}"),
        What::Canceled => "canceled".to_owned(),
        What::CancelRejected(why) => format!("cancel rejected: {why}"),
        What::Expired => "expired".to_owned(),
        What::Triggered { trigger } => format!("triggered @ {}", n(trigger)),
    };
    format!("t{ms} {} {what}", o.coid)
}

fn then(t: Then) -> String {
    match t {
        Then::Market { band } => format!("market band {}", n(band)),
        Then::Within(by) => format!("within {}", n(by)),
    }
}

pub(crate) fn kind(k: Kind) -> String {
    match k {
        Kind::Limit(p) => format!("limit {}", n(p)),
        Kind::Market { band } => format!("market band {}", n(band)),
        Kind::Stop { trigger, then: t } => format!("stop {} then {}", n(trigger), then(t)),
        Kind::Trail { gap, step, then: t } => format!(
            "trail {} step {} then {}",
            match gap {
                Gap::Amount(by) => n(by),
                Gap::Fraction(f) => format!("{} %", n(f * 100)),
            },
            n(step),
            then(t)
        ),
    }
}

pub(crate) fn within(by: &str) -> Then {
    Then::Within(px(by))
}

pub(crate) fn market(band: &str) -> Then {
    Then::Market { band: px(band) }
}

pub(crate) fn stop(trigger: &str, then: Then) -> Kind {
    Kind::Stop {
        trigger: px(trigger),
        then,
    }
}

pub(crate) fn pct(gap: &str, step: &str, then: Then) -> Kind {
    Kind::Trail {
        gap: Gap::Fraction(px(gap)),
        step: px(step),
        then,
    }
}

pub(crate) fn by(gap: &str, step: &str, then: Then) -> Kind {
    Kind::Trail {
        gap: Gap::Amount(px(gap)),
        step: px(step),
        then,
    }
}

pub(crate) struct Print;

impl Sink for Print {
    fn put(&mut self, out: Out) {
        println!("    {}", line(&out));
    }
}

pub(crate) struct Quiet;

impl Sink for Quiet {
    fn put(&mut self, _: Out) {}
}

pub(crate) struct Store {
    slots: Vec<Slot>,
    index: Vec<Entry>,
    lanes: Vec<LaneState>,
}

impl Store {
    pub(crate) fn new(slots: usize, index: usize, lanes: usize) -> Store {
        Store {
            slots: vec![Slot::EMPTY; slots],
            index: vec![Entry::EMPTY; index],
            lanes: vec![LaneState::EMPTY; lanes],
        }
    }

    pub(crate) fn mem(&mut self) -> Mem<'_> {
        Mem {
            slots: &mut self.slots,
            index: &mut self.index,
            lanes: &mut self.lanes,
        }
    }

    pub(crate) fn engine(&mut self, queue: Queue) -> Engine<'_> {
        Engine::new(self.mem(), Config { queue }).expect("mem")
    }
}

fn levels(rows: &[(&str, &str)]) -> Vec<Level> {
    rows.iter()
        .map(|(p, qty)| Level {
            px: px(p),
            qty: q(qty),
            orders: None,
        })
        .collect()
}

fn ladder(b: &Book, side: Side) -> String {
    let rows: Vec<String> = b
        .levels(side)
        .map(|l| format!("{} x {}", n(l.px), n(l.qty)))
        .collect();
    if rows.is_empty() {
        "-".to_owned()
    } else {
        rows.join(", ")
    }
}

pub(crate) struct Desk {
    pub(crate) book: Book,
    pub(crate) lane: Lane,
    diff: Diff,
    attrib: Attrib,
    inferred: Vec<Inferred>,
    ms: i64,
}

impl Desk {
    pub(crate) fn new(e: &mut Engine<'_>) -> Desk {
        Desk {
            book: Book::new(id(), spec()).expect("spec"),
            lane: e.lane(id(), px("0.05")).expect("lane"),
            diff: Diff::default(),
            attrib: Attrib::default(),
            inferred: Vec::new(),
            ms: 0,
        }
    }

    fn now(&mut self) -> Time {
        self.ms += 1;
        at(self.ms)
    }

    pub(crate) fn set(&mut self, e: &mut Engine<'_>, bids: &[(&str, &str)], asks: &[(&str, &str)]) {
        self.packet(e, bids, asks, "0", None);
    }

    pub(crate) fn packet(
        &mut self,
        e: &mut Engine<'_>,
        bids: &[(&str, &str)],
        asks: &[(&str, &str)],
        traded: &str,
        last: Option<&str>,
    ) {
        let now = self.now();
        let (bids, asks) = (levels(bids), levels(asks));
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
        println!(
            "book: bids {} | asks {}",
            ladder(&self.book, Side::Buy),
            ladder(&self.book, Side::Sell)
        );
        self.attrib
            .run(
                self.diff.shrinks(),
                q(traded),
                last.map(px),
                &mut self.inferred,
            )
            .expect("attrib");
        for i in &self.inferred {
            match *i {
                Inferred::Trade { px, qty, aggressor } => {
                    println!("  trade {} @ {}, {aggressor} aggressor", n(qty), n(px));
                    e.trade(
                        now,
                        self.lane,
                        &self.book,
                        px,
                        qty,
                        Some(aggressor),
                        &mut Print,
                    );
                }
                Inferred::Cancel { side, px, qty } => {
                    println!("  cancel {side} {} @ {}", n(qty), n(px));
                    e.shrink(self.lane, &self.book, side, px, qty);
                }
                Inferred::Hidden { qty } => println!("  hidden {}", n(qty)),
            }
        }
        e.book(now, self.lane, &self.book, self.diff.changes(), &mut Print);
    }

    fn ask(&self, coid: u64, side: Side, qty: &str, kind: Kind, tif: Tif) -> Ask {
        Ask {
            coid: ClientOrderId(coid),
            lane: self.lane,
            side,
            qty: q(qty),
            kind,
            tif,
            post_only: false,
        }
    }

    pub(crate) fn order(
        &mut self,
        e: &mut Engine<'_>,
        coid: u64,
        side: Side,
        qty: &str,
        kind: Kind,
        tif: Tif,
    ) {
        let ask = self.ask(coid, side, qty, kind, tif);
        self.send(e, &ask);
    }

    pub(crate) fn limit(&mut self, e: &mut Engine<'_>, coid: u64, side: Side, qty: &str, p: &str) {
        let ask = self.ask(coid, side, qty, Kind::Limit(px(p)), Tif::Day);
        self.send(e, &ask);
    }

    pub(crate) fn hold(&mut self, e: &mut Engine<'_>, coid: u64, side: Side, kind: Kind) {
        let ask = self.ask(coid, side, "10", kind, Tif::Day);
        self.send(e, &ask);
    }

    pub(crate) fn posted(
        &mut self,
        e: &mut Engine<'_>,
        coid: u64,
        side: Side,
        qty: &str,
        kind: Kind,
    ) {
        let mut ask = self.ask(coid, side, qty, kind, Tif::Day);
        ask.post_only = true;
        self.send(e, &ask);
    }

    pub(crate) fn post(&mut self, e: &mut Engine<'_>, coid: u64, side: Side, qty: &str, p: &str) {
        let mut ask = self.ask(coid, side, qty, Kind::Limit(px(p)), Tif::Day);
        ask.post_only = true;
        self.send(e, &ask);
    }

    fn send(&mut self, e: &mut Engine<'_>, ask: &Ask) {
        let now = self.now();
        let what = kind(ask.kind);
        let tif = match ask.tif {
            Tif::Day => "day",
            Tif::Gtc => "gtc",
            Tif::Ioc => "ioc",
            Tif::Fok => "fok",
        };
        println!(
            "{} {} {} {what} {tif}{}",
            ask.coid,
            ask.side,
            n(ask.qty),
            if ask.post_only { " post-only" } else { "" }
        );
        e.submit(now, ask, &self.book, &mut Print);
    }

    pub(crate) fn trade(
        &mut self,
        e: &mut Engine<'_>,
        qty: &str,
        p: &str,
        aggressor: Option<Side>,
    ) {
        let now = self.now();
        let who = aggressor.map_or("unknown".to_owned(), |s| s.to_string());
        println!("trade {qty} @ {p}, {who} aggressor");
        e.trade(
            now,
            self.lane,
            &self.book,
            px(p),
            q(qty),
            aggressor,
            &mut Print,
        );
    }

    pub(crate) fn amend(
        &mut self,
        e: &mut Engine<'_>,
        coid: u64,
        p: Option<&str>,
        qty: Option<&str>,
    ) {
        let now = self.now();
        println!(
            "amend c{coid} px {} qty {}",
            p.unwrap_or("-"),
            qty.unwrap_or("-")
        );
        e.amend(
            now,
            ClientOrderId(coid),
            p.map(px),
            qty.map(q),
            &self.book,
            &mut Print,
        );
    }

    pub(crate) fn cancel(&mut self, e: &mut Engine<'_>, coid: u64) {
        let now = self.now();
        println!("cancel c{coid}");
        e.cancel(now, ClientOrderId(coid), &mut Print);
    }

    pub(crate) fn order_quiet(
        &mut self,
        e: &mut Engine<'_>,
        coid: u64,
        side: Side,
        kind: Kind,
        tif: Tif,
    ) {
        let now = self.now();
        let ask = self.ask(coid, side, "1", kind, tif);
        e.submit(now, &ask, &self.book, &mut Quiet);
    }

    pub(crate) fn cancel_quiet(&mut self, e: &mut Engine<'_>, coid: u64) {
        let now = self.now();
        e.cancel(now, ClientOrderId(coid), &mut Quiet);
    }

    pub(crate) fn cancel_all(&mut self, e: &mut Engine<'_>, lane: Option<Lane>) {
        let now = self.now();
        println!("cancel all");
        e.cancel_all(now, lane, &mut Print);
    }

    pub(crate) fn expire(&mut self, e: &mut Engine<'_>) {
        let now = self.now();
        println!("day end");
        e.expire(now, &mut Print);
    }
}

pub(crate) fn own(e: &Engine<'_>, coid: u64) {
    match e.open(ClientOrderId(coid)) {
        Some(o) if o.px.is_zero() => println!(
            "  c{coid}: {} {} held, {}",
            o.side,
            n(o.qty),
            o.trigger
                .map_or("no trigger".to_owned(), |t| format!("trigger {}", n(t)))
        ),
        Some(o) => println!(
            "  c{coid}: {} {} @ {}, filled {}, ahead {}",
            o.side,
            n(o.qty),
            n(o.px),
            n(o.filled),
            o.ahead.map_or("unknown".to_owned(), n)
        ),
        None => println!("  c{coid}: not open"),
    }
}
