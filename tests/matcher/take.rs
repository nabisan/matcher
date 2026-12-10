use book::Book;
use expect_test::expect;
use matcher::{Config, Engine, Kind, LaneError, Queue, Slot, Tif};
use venue::Side;

use crate::common::{Desk, Print, Store, at, id, other, own, px, q, spec};

const BIDS: [(&str, &str); 2] = [("100", "300"), ("99.95", "100")];
const ASKS: [(&str, &str); 3] = [("100.10", "40"), ("100.15", "60"), ("100.20", "80")];

pub(crate) fn memory() {
    println!("slot bytes: {}", size_of::<Slot>());
    let config = Config {
        queue: Queue::Behind,
    };
    for (slots, index, lanes) in [(0, 16, 1), (4, 6, 1), (4, 4, 1), (4, 8, 0), (4, 8, 1)] {
        let mut store = Store::new(slots, index, lanes);
        let made = Engine::new(store.mem(), config);
        println!(
            "slots {slots} index {index} lanes {lanes}: {}",
            made.map_or_else(|e| e.to_string(), |_| "ok".to_owned())
        );
    }
    let mut store = Store::new(4, 8, 2);
    let mut e = store.engine(Queue::Behind);
    let show = |r: Result<matcher::Lane, LaneError>| match r {
        Ok(lane) => format!("{lane:?}"),
        Err(why) => why.to_string(),
    };
    println!("SBIN tick 0.05: {}", show(e.lane(id(), px("0.05"))));
    println!("SBIN again: {}", show(e.lane(id(), px("0.05"))));
    println!("SBIN tick 0.10: {}", show(e.lane(id(), px("0.10"))));
    println!("INFY tick 0: {}", show(e.lane(other(), px("0"))));
    println!("INFY tick 0.10: {}", show(e.lane(other(), px("0.10"))));
    let third = venue::InstrumentId {
        symbol: venue::Symbol::new("TCS").expect("symbol"),
        ..id()
    };
    println!("TCS: {}", show(e.lane(third, px("0.10"))));
    expect!(
        r"
        slot bytes: 64
        slots 0 index 16 lanes 1: slots: need 1 to 65534
        slots 4 index 6 lanes 1: index: need a power of two, at least twice the slots
        slots 4 index 4 lanes 1: index: need a power of two, at least twice the slots
        slots 4 index 8 lanes 0: lanes: need 1 to 65535
        slots 4 index 8 lanes 1: ok
        SBIN tick 0.05: Lane(0)
        SBIN again: Lane(0)
        SBIN tick 0.10: bad tick
        INFY tick 0: bad tick
        INFY tick 0.10: Lane(1)
        TCS: no lane left
        "
    );
}

pub(crate) fn limit_takes() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    d.limit(&mut e, 1, Side::Buy, "70", "100.15");
    own(&e, 1);
    d.limit(&mut e, 2, Side::Buy, "50", "100.15");
    own(&e, 2);
    d.limit(&mut e, 3, Side::Sell, "500", "99.95");
    own(&e, 3);
    println!("the same book again fills nothing");
    d.set(&mut e, &BIDS, &ASKS);
    println!("100.10 leaves the book and comes back");
    d.set(&mut e, &BIDS, &[("100.15", "60"), ("100.20", "80")]);
    d.set(&mut e, &BIDS, &[("100.10", "25"), ("100.15", "60")]);
    own(&e, 2);
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60, 100.2 x 80
        c1 buy 70 limit 100.15 day
            t2 c1 accepted
            t2 c1 filled 40 @ 100.1 taker, leaves 30
            t2 c1 filled 30 @ 100.15 taker, leaves 0
          c1: not open
        c2 buy 50 limit 100.15 day
            t3 c2 accepted
            t3 c2 filled 30 @ 100.15 taker, leaves 20
          c2: buy 50 @ 100.15, filled 30, ahead 0
        c3 sell 500 limit 99.95 day
            t4 c3 accepted
            t4 c3 filled 300 @ 100 taker, leaves 200
            t4 c3 filled 100 @ 99.95 taker, leaves 100
          c3: sell 500 @ 99.95, filled 400, ahead 0
        the same book again fills nothing
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60, 100.2 x 80
        100.10 leaves the book and comes back
        book: bids 100 x 300, 99.95 x 100 | asks 100.15 x 60, 100.2 x 80
          cancel sell 40 @ 100.1
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 25, 100.15 x 60
          cancel sell 80 @ 100.2
            t7 c2 filled 20 @ 100.15 maker, leaves 0
          c2: not open
        "
    );
}

pub(crate) fn market() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    let band = |s: &str| Kind::Market { band: px(s) };
    d.order(&mut e, 1, Side::Buy, "10", band("0.10"), Tif::Day);
    d.set(&mut e, &BIDS, &ASKS);
    println!("no trade yet: the band is measured from the best ask");
    d.order(&mut e, 2, Side::Buy, "200", band("0.10"), Tif::Day);
    own(&e, 2);
    d.cancel(&mut e, 2);
    d.trade(&mut e, "5", "100.05", None);
    println!("last {:?}", e.last(d.lane).map(crate::common::n));
    println!("after a trade the band is measured from the last price");
    d.order(&mut e, 3, Side::Sell, "350", band("0.05"), Tif::Ioc);
    d.order(&mut e, 4, Side::Sell, "10", band("0.07"), Tif::Ioc);
    d.order(&mut e, 5, Side::Sell, "10", band("-0.05"), Tif::Ioc);
    d.order(&mut e, 6, Side::Sell, "10", band("0"), Tif::Day);
    own(&e, 6);
    expect!(
        r#"
        c1 buy 10 market band 0.1 day
            t1 c1 rejected: no market
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60, 100.2 x 80
        no trade yet: the band is measured from the best ask
        c2 buy 200 market band 0.1 day
            t3 c2 accepted
            t3 c2 filled 40 @ 100.1 taker, leaves 160
            t3 c2 filled 60 @ 100.15 taker, leaves 100
            t3 c2 filled 80 @ 100.2 taker, leaves 20
          c2: buy 200 @ 100.2, filled 180, ahead 0
        cancel c2
            t4 c2 canceled
        trade 5 @ 100.05, unknown aggressor
        last Some("100.05")
        after a trade the band is measured from the last price
        c3 sell 350 market band 0.05 ioc
            t6 c3 accepted
            t6 c3 filled 300 @ 100 taker, leaves 50
            t6 c3 canceled
        c4 sell 10 market band 0.07 ioc
            t7 c4 rejected: bad px
        c5 sell 10 market band -0.05 ioc
            t8 c5 rejected: bad px
        c6 sell 10 market band 0 day
            t9 c6 accepted
          c6: sell 10 @ 100.05, filled 0, ahead 0
        "#
    );
}

pub(crate) fn validity() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    let limit = |s: &str| Kind::Limit(px(s));
    d.order(&mut e, 1, Side::Buy, "50", limit("100.10"), Tif::Ioc);
    own(&e, 1);
    d.order(&mut e, 2, Side::Buy, "150", limit("100.20"), Tif::Fok);
    d.order(&mut e, 3, Side::Buy, "140", limit("100.20"), Tif::Fok);
    d.order(&mut e, 4, Side::Buy, "10", limit("99.90"), Tif::Day);
    d.order(&mut e, 5, Side::Buy, "10", limit("99.90"), Tif::Gtc);
    d.order(&mut e, 6, Side::Sell, "10", limit("100.30"), Tif::Day);
    d.expire(&mut e);
    own(&e, 4);
    own(&e, 5);
    own(&e, 6);
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60, 100.2 x 80
        c1 buy 50 limit 100.1 ioc
            t2 c1 accepted
            t2 c1 filled 40 @ 100.1 taker, leaves 10
            t2 c1 canceled
          c1: not open
        c2 buy 150 limit 100.2 fok
            t3 c2 accepted
            t3 c2 canceled
        c3 buy 140 limit 100.2 fok
            t4 c3 accepted
            t4 c3 filled 60 @ 100.15 taker, leaves 80
            t4 c3 filled 80 @ 100.2 taker, leaves 0
        c4 buy 10 limit 99.9 day
            t5 c4 accepted
        c5 buy 10 limit 99.9 gtc
            t6 c5 accepted
        c6 sell 10 limit 100.3 day
            t7 c6 accepted
        day end
            t8 c4 expired
            t8 c6 expired
          c4: not open
          c5: buy 10 @ 99.9, filled 0, ahead 0
          c6: not open
        "
    );
}

pub(crate) fn rejects() {
    let mut store = Store::new(2, 4, 2);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    d.limit(&mut e, 1, Side::Buy, "0", "100");
    d.limit(&mut e, 1, Side::Buy, "-5", "100");
    d.limit(&mut e, 1, Side::Buy, "10", "100.12");
    d.limit(&mut e, 1, Side::Buy, "10", "0");
    d.limit(&mut e, 1, Side::Buy, "10", "99.90");
    d.limit(&mut e, 1, Side::Sell, "10", "100.30");
    d.post(&mut e, 2, Side::Buy, "10", "100.10");
    d.post(&mut e, 2, Side::Buy, "10", "100.05");
    own(&e, 2);
    println!("both slots are in use");
    d.limit(&mut e, 3, Side::Buy, "10", "99.85");
    d.order(
        &mut e,
        3,
        Side::Buy,
        "10",
        Kind::Limit(px("100.10")),
        Tif::Ioc,
    );
    println!("a book for another instrument");
    let wrong = Book::new(other(), spec()).expect("spec");
    let ask = matcher::Ask {
        coid: venue::ClientOrderId(4),
        lane: d.lane,
        side: Side::Buy,
        qty: q("10"),
        kind: Kind::Limit(px("100")),
        tif: Tif::Ioc,
        post_only: false,
    };
    e.submit(at(99), &ask, &wrong, &mut Print);
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60, 100.2 x 80
        c1 buy 0 limit 100 day
            t2 c1 rejected: bad qty
        c1 buy -5 limit 100 day
            t3 c1 rejected: bad qty
        c1 buy 10 limit 100.12 day
            t4 c1 rejected: bad px
        c1 buy 10 limit 0 day
            t5 c1 rejected: bad px
        c1 buy 10 limit 99.9 day
            t6 c1 accepted
        c1 sell 10 limit 100.3 day
            t7 c1 rejected: duplicate
        c2 buy 10 limit 100.1 day post-only
            t8 c2 rejected: would take
        c2 buy 10 limit 100.05 day post-only
            t9 c2 accepted
          c2: buy 10 @ 100.05, filled 0, ahead 0
        both slots are in use
        c3 buy 10 limit 99.85 day
            t10 c3 rejected: full
        c3 buy 10 limit 100.1 ioc
            t11 c3 accepted
            t11 c3 filled 10 @ 100.1 taker, leaves 0
        a book for another instrument
            t99 c4 rejected: unknown lane
        "
    );
}
