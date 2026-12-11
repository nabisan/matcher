use std::hint::black_box;
use std::time::Instant;

use book::{Book, Change, Depth, Diff, Level, Spec, Top};
use matcher::{
    Ask, Config, Engine, Entry, Kind, Lane, LaneState, Mem, Out, Queue, Sink, Slot, Then, Tif,
};
use time_ns::Time;
use venue::{ClientOrderId, Gap, InstrumentId, Px, Qty, Side, Symbol, Ts, VenueId};

const CALLS: u32 = 2_000_000;

struct Count(u64);

impl Sink for Count {
    fn put(&mut self, out: Out) {
        self.0 += black_box(out).coid.0 & 1;
    }
}

fn report(name: &str, calls: u32, mut call: impl FnMut(u32)) {
    let start = Instant::now();
    for i in 0..calls {
        call(black_box(i));
    }
    let tenths = start.elapsed().as_nanos() * 10 / u128::from(calls);
    println!("{name:<40} {:>5}.{} ns/call", tenths / 10, tenths % 10);
}

fn level(px: &str, qty: i64) -> Level {
    Level {
        px: Px::lit(px),
        qty: Qty::from_int(qty).expect("qty"),
        orders: None,
    }
}

fn at(i: u32) -> Time {
    Time::from_unix_ns(1_800_000_000_000_000_000 + i64::from(i))
}

fn id() -> InstrumentId {
    InstrumentId {
        venue: VenueId(7),
        symbol: Symbol::new("SBIN").expect("symbol"),
    }
}

struct Feed {
    books: [Book; 2],
    changes: [Vec<Change>; 2],
}

fn feed() -> Feed {
    let spec = Spec {
        tick: Px::lit("0.05"),
        depth: Depth::Top(5),
        span: 4096,
    };
    let asks = [
        level("100.10", 40),
        level("100.15", 60),
        level("100.20", 80),
        level("100.25", 20),
        level("100.30", 90),
    ];
    let one = [
        level("100", 300),
        level("99.95", 100),
        level("99.90", 150),
        level("99.85", 500),
        level("99.80", 75),
    ];
    let two = [
        level("100", 280),
        level("99.95", 120),
        level("99.90", 150),
        level("99.85", 450),
        level("99.80", 75),
    ];
    let top = |bids| Top { bids, asks: &asks };
    let mut diff = Diff::default();
    let mut first = Book::new(id(), spec).expect("spec");
    first
        .replace(Ts::local(at(0)), top(&one), &mut diff)
        .expect("one");
    let mut second = first.clone();
    second
        .replace(Ts::local(at(1)), top(&two), &mut diff)
        .expect("two");
    let forward = diff.changes().to_vec();
    let mut back = second.clone();
    back.replace(Ts::local(at(2)), top(&one), &mut diff)
        .expect("back");
    Feed {
        books: [first, second],
        changes: [diff.changes().to_vec(), forward],
    }
}

fn ask(coid: u64, lane: Lane, side: Side, px: &str) -> Ask {
    Ask {
        coid: ClientOrderId(coid),
        lane,
        side,
        qty: Qty::from_int(10).expect("qty"),
        kind: Kind::Limit(Px::lit(px)),
        tif: Tif::Day,
        post_only: true,
    }
}

fn rest(e: &mut Engine<'_>, lane: Lane, book: &Book, orders: u64, sink: &mut Count) {
    let bids = ["100", "99.95", "99.90", "99.85"];
    let asks = ["100.10", "100.15", "100.20", "100.25"];
    for i in 0..orders {
        let k = usize::try_from(i / 2 % 4).expect("small");
        let a = if i % 2 == 0 {
            ask(1000 + i, lane, Side::Buy, bids[k])
        } else {
            ask(1000 + i, lane, Side::Sell, asks[k])
        };
        e.submit(at(0), &a, book, sink);
    }
}

fn waiting(coid: u64, lane: Lane, side: Side, kind: Kind, tif: Tif) -> Ask {
    Ask {
        coid: ClientOrderId(coid),
        lane,
        side,
        qty: Qty::from_int(10).expect("qty"),
        kind,
        tif,
        post_only: false,
    }
}

fn trades(e: &mut Engine<'_>, lane: Lane, book: &Book, name: &str, sink: &mut Count) {
    report(name, CALLS, |i| {
        let (side, px) = if i & 1 == 0 {
            (Side::Buy, Px::lit("100.05"))
        } else {
            (Side::Sell, Px::lit("100"))
        };
        e.trade(at(i), lane, book, px, Qty::from_raw(1), Some(side), sink);
    });
}

fn held(feed: &Feed, sink: &mut Count) {
    let book = &feed.books[0];
    let then = Then::Within(Px::lit("0.5"));
    for (what, count) in [
        ("stops", 0_u64),
        ("stops", 1),
        ("stops", 16),
        ("trails", 1),
        ("trails", 16),
    ] {
        let mut slots = vec![Slot::EMPTY; 64];
        let mut index = vec![Entry::EMPTY; 128];
        let mut lanes = vec![LaneState::EMPTY; 4];
        let mem = Mem {
            slots: &mut slots,
            index: &mut index,
            lanes: &mut lanes,
        };
        let queue = Queue::Behind;
        let mut e = Engine::new(mem, Config { queue }).expect("mem");
        let lane = e.lane(id(), Px::lit("0.05")).expect("lane");
        let one = Qty::from_raw(1);
        e.trade(at(0), lane, book, Px::lit("100.05"), one, None, sink);
        for i in 0..count {
            let away = Px::from_raw(i64::try_from(i / 2 + 1).expect("small") * 1_000_000_000);
            let (side, trigger) = if i % 2 == 0 {
                (Side::Sell, Px::lit("100") - away)
            } else {
                (Side::Buy, Px::lit("100") + away)
            };
            let kind = if what == "stops" {
                Kind::Stop { trigger, then }
            } else {
                Kind::Trail {
                    gap: Gap::Amount(away),
                    step: Px::lit("0"),
                    then,
                }
            };
            e.submit(
                at(0),
                &waiting(2000 + i, lane, side, kind, Tif::Day),
                book,
                sink,
            );
        }
        trades(
            &mut e,
            lane,
            book,
            &format!("trade, {count} held {what}"),
            sink,
        );
        if count == 0 {
            report("stop: submit, fire, trade back", CALLS / 4, |i| {
                let kind = Kind::Stop {
                    trigger: Px::lit("100"),
                    then,
                };
                let ask = waiting(u64::from(i) + 9000, lane, Side::Sell, kind, Tif::Ioc);
                e.submit(at(i), &ask, book, sink);
                e.trade(
                    at(i),
                    lane,
                    book,
                    Px::lit("100"),
                    one,
                    Some(Side::Sell),
                    sink,
                );
                e.trade(
                    at(i),
                    lane,
                    book,
                    Px::lit("100.05"),
                    one,
                    Some(Side::Buy),
                    sink,
                );
            });
        }
    }
}

fn main() {
    let feed = feed();
    let mut sink = Count(0);
    for orders in [0_u64, 1, 16] {
        let mut slots = vec![Slot::EMPTY; 64];
        let mut index = vec![Entry::EMPTY; 128];
        let mut lanes = vec![LaneState::EMPTY; 4];
        let mem = Mem {
            slots: &mut slots,
            index: &mut index,
            lanes: &mut lanes,
        };
        let mut e = Engine::new(
            mem,
            Config {
                queue: Queue::Behind,
            },
        )
        .expect("mem");
        let lane = e.lane(id(), Px::lit("0.05")).expect("lane");
        rest(&mut e, lane, &feed.books[0], orders, &mut sink);
        report(&format!("book, {orders} own orders"), CALLS, |i| {
            let k = usize::try_from(i & 1).expect("bit");
            e.book(at(i), lane, &feed.books[k], &feed.changes[k], &mut sink);
        });
        report(&format!("trade, {orders} own orders"), CALLS, |i| {
            let side = if i & 1 == 0 { Side::Buy } else { Side::Sell };
            e.trade(
                at(i),
                lane,
                &feed.books[0],
                Px::lit("100.05"),
                Qty::from_raw(1),
                Some(side),
                &mut sink,
            );
        });
        report(&format!("submit + cancel, {orders} resting"), CALLS, |i| {
            let coid = u64::from(i) + 5000;
            let a = ask(coid, lane, Side::Buy, "99.90");
            e.submit(at(i), &a, &feed.books[0], &mut sink);
            e.cancel(at(i), ClientOrderId(coid), &mut sink);
        });
        let a = ask(4000, lane, Side::Buy, "99.95");
        e.submit(at(0), &a, &feed.books[0], &mut sink);
        report(&format!("amend qty, {orders} resting"), CALLS, |i| {
            let qty = Qty::from_int(i64::from(i & 1) + 10).expect("qty");
            e.amend(
                at(i),
                ClientOrderId(4000),
                None,
                Some(qty),
                &feed.books[0],
                &mut sink,
            );
        });
    }
    held(&feed, &mut sink);
    println!("events seen: {}", black_box(sink.0));
}
