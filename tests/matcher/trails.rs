use expect_test::expect;
use matcher::{Queue, Tif};
use venue::Side;

use crate::common::{Desk, Store, by, market, own, pct, within};

const BIDS: [(&str, &str); 2] = [("100", "300"), ("99.95", "100")];
const ASKS: [(&str, &str); 2] = [("100.10", "40"), ("100.15", "60")];

fn walk(d: &mut Desk, e: &mut matcher::Engine<'_>, coid: u64, trades: &[&str]) {
    for p in trades {
        d.trade(e, "1", p, None);
        own(e, coid);
    }
}

pub(crate) fn trail_arrives() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    println!("no trade seen yet: held with no trigger; the first trade sets it");
    d.hold(&mut e, 1, Side::Sell, pct("0.05", "0", within("0.5")));
    d.hold(&mut e, 2, Side::Buy, by("1", "0", market("0.1")));
    own(&e, 1);
    own(&e, 2);
    d.trade(&mut e, "5", "100", None);
    own(&e, 1);
    own(&e, 2);
    println!("with a last trade the trigger starts at once");
    d.hold(&mut e, 3, Side::Sell, by("0.5", "0", within("0")));
    own(&e, 3);
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
        no trade seen yet: held with no trigger; the first trade sets it
        c1 sell 10 trail 5 % step 0 then within 0.5 day
            t2 c1 accepted
        c2 buy 10 trail 1 step 0 then market band 0.1 day
            t3 c2 accepted
          c1: sell 10 held, no trigger
          c2: buy 10 held, no trigger
        trade 5 @ 100, unknown aggressor
          c1: sell 10 held, trigger 95
          c2: buy 10 held, trigger 101
        with a last trade the trigger starts at once
        c3 sell 10 trail 0.5 step 0 then within 0 day
            t5 c3 accepted
          c3: sell 10 held, trigger 99.5
        "
    );
}

pub(crate) fn trail_rejects() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    d.trade(&mut e, "5", "100", None);
    println!("a gap must be positive and on the tick, a fraction between 0 and 1");
    d.hold(&mut e, 4, Side::Sell, by("0", "0", within("0")));
    d.hold(&mut e, 5, Side::Sell, by("-1", "0", within("0")));
    d.hold(&mut e, 6, Side::Sell, by("0.02", "0", within("0")));
    d.hold(&mut e, 7, Side::Sell, pct("0", "0", within("0")));
    d.hold(&mut e, 8, Side::Sell, pct("1", "0", within("0")));
    d.hold(&mut e, 9, Side::Sell, pct("-0.05", "0", within("0")));
    println!("a trigger at or under 0");
    d.hold(&mut e, 10, Side::Sell, by("100", "0", within("0")));
    d.hold(&mut e, 11, Side::Sell, by("150", "0", within("0")));
    println!("the step and the distance are prices");
    d.hold(&mut e, 12, Side::Sell, by("1", "0.02", within("0")));
    d.hold(&mut e, 13, Side::Sell, by("1", "-0.05", within("0")));
    d.hold(&mut e, 14, Side::Sell, by("1", "0", within("0.02")));
    d.posted(&mut e, 15, Side::Sell, "10", by("1", "0", within("0")));
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
        trade 5 @ 100, unknown aggressor
        a gap must be positive and on the tick, a fraction between 0 and 1
        c4 sell 10 trail 0 step 0 then within 0 day
            t3 c4 rejected: bad gap
        c5 sell 10 trail -1 step 0 then within 0 day
            t4 c5 rejected: bad gap
        c6 sell 10 trail 0.02 step 0 then within 0 day
            t5 c6 rejected: bad gap
        c7 sell 10 trail 0 % step 0 then within 0 day
            t6 c7 rejected: bad gap
        c8 sell 10 trail 100 % step 0 then within 0 day
            t7 c8 rejected: bad gap
        c9 sell 10 trail -5 % step 0 then within 0 day
            t8 c9 rejected: bad gap
        a trigger at or under 0
        c10 sell 10 trail 100 step 0 then within 0 day
            t9 c10 rejected: bad gap
        c11 sell 10 trail 150 step 0 then within 0 day
            t10 c11 rejected: bad gap
        the step and the distance are prices
        c12 sell 10 trail 1 step 0.02 then within 0 day
            t11 c12 rejected: bad px
        c13 sell 10 trail 1 step -0.05 then within 0 day
            t12 c13 rejected: bad px
        c14 sell 10 trail 1 step 0 then within 0.02 day
            t13 c14 rejected: bad px
        c15 sell 10 trail 1 step 0 then within 0 day post-only
            t14 c15 rejected: would take
        "
    );
}

pub(crate) fn trail_table() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    d.trade(&mut e, "1", "100", None);
    d.order(
        &mut e,
        1,
        Side::Sell,
        "1",
        pct("0.05", "0", within("0.5")),
        Tif::Gtc,
    );
    own(&e, 1);
    walk(&mut d, &mut e, 1, &["104", "103", "110.5", "104.9"]);
    println!("the same order with step 1");
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    d.trade(&mut e, "1", "100", None);
    d.order(
        &mut e,
        2,
        Side::Sell,
        "1",
        pct("0.05", "1", within("0.5")),
        Tif::Gtc,
    );
    own(&e, 2);
    walk(&mut d, &mut e, 2, &["100.9", "101.1", "104"]);
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
        trade 1 @ 100, unknown aggressor
        c1 sell 1 trail 5 % step 0 then within 0.5 gtc
            t3 c1 accepted
          c1: sell 1 held, trigger 95
        trade 1 @ 104, unknown aggressor
          c1: sell 1 held, trigger 98.8
        trade 1 @ 103, unknown aggressor
          c1: sell 1 held, trigger 98.8
        trade 1 @ 110.5, unknown aggressor
          c1: sell 1 held, trigger 104.95
        trade 1 @ 104.9, unknown aggressor
            t7 c1 triggered @ 104.95
          c1: sell 1 @ 104.45, filled 0, ahead 0
        the same order with step 1
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
        trade 1 @ 100, unknown aggressor
        c2 sell 1 trail 5 % step 1 then within 0.5 gtc
            t3 c2 accepted
          c2: sell 1 held, trigger 95
        trade 1 @ 100.9, unknown aggressor
          c2: sell 1 held, trigger 95
        trade 1 @ 101.1, unknown aggressor
          c2: sell 1 held, trigger 96
        trade 1 @ 104, unknown aggressor
          c2: sell 1 held, trigger 98.8
        "
    );
}

pub(crate) fn trail_sides() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    d.trade(&mut e, "1", "100", None);
    println!("a buy trail: rounded up to the tick, moves down only");
    d.order(
        &mut e,
        1,
        Side::Buy,
        "10",
        pct("0.05", "0", within("0.5")),
        Tif::Gtc,
    );
    own(&e, 1);
    walk(&mut d, &mut e, 1, &["99.5", "101", "99.9", "104.45"]);
    println!("a gap as an amount, with a step");
    d.order(
        &mut e,
        2,
        Side::Sell,
        "10",
        by("2", "0.5", market("0.2")),
        Tif::Ioc,
    );
    own(&e, 2);
    walk(&mut d, &mut e, 2, &["104.75", "104.95", "102.95"]);
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
        trade 1 @ 100, unknown aggressor
        a buy trail: rounded up to the tick, moves down only
        c1 buy 10 trail 5 % step 0 then within 0.5 gtc
            t3 c1 accepted
          c1: buy 10 held, trigger 105
        trade 1 @ 99.5, unknown aggressor
          c1: buy 10 held, trigger 104.5
        trade 1 @ 101, unknown aggressor
          c1: buy 10 held, trigger 104.5
        trade 1 @ 99.9, unknown aggressor
          c1: buy 10 held, trigger 104.5
        trade 1 @ 104.45, unknown aggressor
          c1: buy 10 held, trigger 104.5
        a gap as an amount, with a step
        c2 sell 10 trail 2 step 0.5 then market band 0.2 ioc
            t8 c2 accepted
          c2: sell 10 held, trigger 102.45
        trade 1 @ 104.75, unknown aggressor
            t9 c1 triggered @ 104.5
            t9 c1 filled 10 @ 100.1 taker, leaves 0
          c2: sell 10 held, trigger 102.45
        trade 1 @ 104.95, unknown aggressor
          c2: sell 10 held, trigger 102.95
        trade 1 @ 102.95, unknown aggressor
            t11 c2 triggered @ 102.95
            t11 c2 canceled
          c2: not open
        "
    );
}
