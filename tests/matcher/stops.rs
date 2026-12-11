use book::{Msg, Reason};
use expect_test::expect;
use matcher::{Kind, Queue, Tif};
use venue::{Side, Ts};

use crate::common::{Desk, Print, Store, at, by, id, market, n, own, px, stop, within};

const BIDS: [(&str, &str); 2] = [("100", "300"), ("99.95", "100")];
const ASKS: [(&str, &str); 3] = [("100.10", "40"), ("100.15", "60"), ("100.20", "80")];
const SELL: Option<Side> = Some(Side::Sell);
const BUY: Option<Side> = Some(Side::Buy);

pub(crate) fn stop_arrives() {
    let mut store = Store::new(4, 8, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    println!("no trade seen yet: held whatever the trigger; the first trade is tested");
    d.hold(&mut e, 1, Side::Sell, stop("101", within("0.5")));
    d.hold(&mut e, 2, Side::Buy, stop("99", within("0.5")));
    own(&e, 1);
    own(&e, 2);
    d.trade(&mut e, "5", "100.05", None);
    own(&e, 1);
    own(&e, 2);
    println!("already reached: a sell at or above the last trade, a buy at or below it");
    d.hold(&mut e, 3, Side::Sell, stop("100.05", within("0")));
    d.hold(&mut e, 4, Side::Sell, stop("100.10", within("0")));
    d.hold(&mut e, 5, Side::Buy, stop("100.05", within("0")));
    d.hold(&mut e, 6, Side::Buy, stop("100", within("0")));
    println!("away from the last trade: held");
    d.hold(&mut e, 7, Side::Sell, stop("100", within("0")));
    d.order(
        &mut e,
        8,
        Side::Buy,
        "10",
        stop("100.10", market("0.1")),
        Tif::Ioc,
    );
    own(&e, 7);
    own(&e, 8);
    println!("a held stop needs a slot whatever its validity");
    d.order(
        &mut e,
        9,
        Side::Sell,
        "10",
        stop("99", within("0")),
        Tif::Ioc,
    );
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60, 100.2 x 80
        no trade seen yet: held whatever the trigger; the first trade is tested
        c1 sell 10 stop 101 then within 0.5 day
            t2 c1 accepted
        c2 buy 10 stop 99 then within 0.5 day
            t3 c2 accepted
          c1: sell 10 held, trigger 101
          c2: buy 10 held, trigger 99
        trade 5 @ 100.05, unknown aggressor
            t4 c1 triggered @ 101
            t4 c2 triggered @ 99
          c1: sell 10 @ 100.5, filled 0, ahead 0
          c2: buy 10 @ 99.5, filled 0, ahead 0
        already reached: a sell at or above the last trade, a buy at or below it
        c3 sell 10 stop 100.05 then within 0 day
            t5 c3 rejected: through
        c4 sell 10 stop 100.1 then within 0 day
            t6 c4 rejected: through
        c5 buy 10 stop 100.05 then within 0 day
            t7 c5 rejected: through
        c6 buy 10 stop 100 then within 0 day
            t8 c6 rejected: through
        away from the last trade: held
        c7 sell 10 stop 100 then within 0 day
            t9 c7 accepted
        c8 buy 10 stop 100.1 then market band 0.1 ioc
            t10 c8 accepted
          c7: sell 10 held, trigger 100
          c8: buy 10 held, trigger 100.1
        a held stop needs a slot whatever its validity
        c9 sell 10 stop 99 then within 0 ioc
            t11 c9 rejected: full
        "
    );
}

pub(crate) fn stop_rejects() {
    let mut store = Store::new(4, 8, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    d.trade(&mut e, "5", "100.05", None);
    d.hold(&mut e, 1, Side::Sell, stop("99.97", within("0")));
    d.hold(&mut e, 2, Side::Sell, stop("0", within("0")));
    d.hold(&mut e, 3, Side::Sell, stop("99", within("0.02")));
    d.hold(&mut e, 4, Side::Sell, stop("99", within("-0.05")));
    d.hold(&mut e, 5, Side::Sell, stop("99", market("-0.05")));
    d.order(
        &mut e,
        6,
        Side::Sell,
        "0",
        stop("99", within("0")),
        Tif::Day,
    );
    d.posted(&mut e, 7, Side::Sell, "10", stop("99", within("0")));
    d.hold(&mut e, 8, Side::Sell, stop("99", within("0")));
    d.hold(&mut e, 8, Side::Sell, stop("98", within("0")));
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60, 100.2 x 80
        trade 5 @ 100.05, unknown aggressor
        c1 sell 10 stop 99.97 then within 0 day
            t3 c1 rejected: bad px
        c2 sell 10 stop 0 then within 0 day
            t4 c2 rejected: bad px
        c3 sell 10 stop 99 then within 0.02 day
            t5 c3 rejected: bad px
        c4 sell 10 stop 99 then within -0.05 day
            t6 c4 rejected: bad px
        c5 sell 10 stop 99 then market band -0.05 day
            t7 c5 rejected: bad px
        c6 sell 0 stop 99 then within 0 day
            t8 c6 rejected: bad qty
        c7 sell 10 stop 99 then within 0 day post-only
            t9 c7 rejected: would take
        c8 sell 10 stop 99 then within 0 day
            t10 c8 accepted
        c8 sell 10 stop 98 then within 0 day
            t11 c8 rejected: duplicate
        "
    );
}

pub(crate) fn one_trade() {
    let mut store = Store::new(16, 32, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &[("100", "300"), ("99.5", "100")], &ASKS);
    d.trade(&mut e, "5", "100.05", None);
    d.limit(&mut e, 1, Side::Buy, "50", "100");
    d.hold(&mut e, 2, Side::Sell, stop("99.9", within("0.5")));
    d.hold(&mut e, 3, Side::Sell, stop("100", within("0")));
    d.hold(&mut e, 4, Side::Sell, stop("99.9", within("0.05")));
    d.hold(&mut e, 5, Side::Sell, by("0.1", "0", market("0.1")));
    d.hold(&mut e, 6, Side::Sell, by("0.05", "0", within("0")));
    d.hold(&mut e, 7, Side::Buy, stop("100.2", within("0")));
    d.hold(&mut e, 8, Side::Sell, stop("99.6", market("1")));
    println!(
        "resting orders first, then sell stops from the highest trigger, then trails as they came"
    );
    d.trade(&mut e, "400", "99.9", SELL);
    own(&e, 7);
    own(&e, 8);
    println!("a fired order's own fills are not trades: c8 at 99.6 stays held");
    d.order(
        &mut e,
        9,
        Side::Sell,
        "300",
        stop("99.75", within("0.5")),
        Tif::Day,
    );
    d.trade(&mut e, "1", "99.7", SELL);
    own(&e, 8);
    println!("  last trade {}", e.last(d.lane).map_or("-".to_owned(), n));
    expect!(
        r"
        book: bids 100 x 300, 99.5 x 100 | asks 100.1 x 40, 100.15 x 60, 100.2 x 80
        trade 5 @ 100.05, unknown aggressor
        c1 buy 50 limit 100 day
            t3 c1 accepted
        c2 sell 10 stop 99.9 then within 0.5 day
            t4 c2 accepted
        c3 sell 10 stop 100 then within 0 day
            t5 c3 accepted
        c4 sell 10 stop 99.9 then within 0.05 day
            t6 c4 accepted
        c5 sell 10 trail 0.1 step 0 then market band 0.1 day
            t7 c5 accepted
        c6 sell 10 trail 0.05 step 0 then within 0 day
            t8 c6 accepted
        c7 buy 10 stop 100.2 then within 0 day
            t9 c7 accepted
        c8 sell 10 stop 99.6 then market band 1 day
            t10 c8 accepted
        resting orders first, then sell stops from the highest trigger, then trails as they came
        trade 400 @ 99.9, sell aggressor
            t11 c1 filled 50 @ 100 maker, leaves 0
            t11 c3 triggered @ 100
            t11 c3 filled 10 @ 100 taker, leaves 0
            t11 c2 triggered @ 99.9
            t11 c2 filled 10 @ 100 taker, leaves 0
            t11 c4 triggered @ 99.9
            t11 c4 filled 10 @ 100 taker, leaves 0
            t11 c5 triggered @ 99.95
            t11 c5 filled 10 @ 100 taker, leaves 0
            t11 c6 triggered @ 100
            t11 c6 filled 10 @ 100 taker, leaves 0
          c7: buy 10 held, trigger 100.2
          c8: sell 10 held, trigger 99.6
        a fired order's own fills are not trades: c8 at 99.6 stays held
        c9 sell 300 stop 99.75 then within 0.5 day
            t12 c9 accepted
        trade 1 @ 99.7, sell aggressor
            t13 c9 triggered @ 99.75
            t13 c9 filled 250 @ 100 taker, leaves 50
            t13 c9 filled 50 @ 99.5 taker, leaves 0
          c8: sell 10 held, trigger 99.6
          last trade 99.7
        "
    );
}

pub(crate) fn both_sides() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    println!("before any trade both sides can be reached by the first one");
    d.hold(&mut e, 1, Side::Buy, stop("99.5", within("0.6")));
    d.hold(&mut e, 2, Side::Buy, stop("99", within("1.1")));
    d.hold(&mut e, 3, Side::Sell, stop("100.5", within("0.5")));
    d.hold(&mut e, 4, Side::Sell, stop("101", within("1")));
    println!("sell stops from the highest trigger, then buy stops from the lowest");
    d.trade(&mut e, "5", "100.05", None);
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60, 100.2 x 80
        before any trade both sides can be reached by the first one
        c1 buy 10 stop 99.5 then within 0.6 day
            t2 c1 accepted
        c2 buy 10 stop 99 then within 1.1 day
            t3 c2 accepted
        c3 sell 10 stop 100.5 then within 0.5 day
            t4 c3 accepted
        c4 sell 10 stop 101 then within 1 day
            t5 c4 accepted
        sell stops from the highest trigger, then buy stops from the lowest
        trade 5 @ 100.05, unknown aggressor
            t6 c4 triggered @ 101
            t6 c4 filled 10 @ 100 taker, leaves 0
            t6 c3 triggered @ 100.5
            t6 c3 filled 10 @ 100 taker, leaves 0
            t6 c2 triggered @ 99
            t6 c2 filled 10 @ 100.1 taker, leaves 0
            t6 c1 triggered @ 99.5
            t6 c1 filled 10 @ 100.1 taker, leaves 0
        "
    );
}

pub(crate) fn after_firing() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    let asks = [("100.10", "40"), ("100.15", "60")];
    d.set(&mut e, &[("100", "30"), ("99.95", "100")], &asks);
    d.trade(&mut e, "1", "100.05", None);
    println!("gtc: what does not fill rests at the limit");
    d.order(
        &mut e,
        1,
        Side::Sell,
        "50",
        stop("100", within("0")),
        Tif::Gtc,
    );
    d.trade(&mut e, "1", "100", SELL);
    own(&e, 1);
    println!("ioc: the rest is canceled");
    d.order(
        &mut e,
        2,
        Side::Sell,
        "200",
        stop("99.95", within("0.05")),
        Tif::Ioc,
    );
    d.trade(&mut e, "1", "99.95", SELL);
    own(&e, 2);
    expect!(
        r"
        book: bids 100 x 30, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
        trade 1 @ 100.05, unknown aggressor
        gtc: what does not fill rests at the limit
        c1 sell 50 stop 100 then within 0 gtc
            t3 c1 accepted
        trade 1 @ 100, sell aggressor
            t4 c1 triggered @ 100
            t4 c1 filled 30 @ 100 taker, leaves 20
          c1: sell 50 @ 100, filled 30, ahead 0
        ioc: the rest is canceled
        c2 sell 200 stop 99.95 then within 0.05 ioc
            t5 c2 accepted
        trade 1 @ 99.95, sell aggressor
            t6 c2 triggered @ 99.95
            t6 c2 filled 100 @ 99.95 taker, leaves 100
            t6 c2 canceled
          c2: not open
        "
    );
}

pub(crate) fn fired_whole_or_market() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    let asks = [("100.10", "40"), ("100.15", "60")];
    d.set(&mut e, &[("99.9", "50"), ("99.85", "10")], &asks);
    d.trade(&mut e, "1", "99.95", None);
    println!("fok: whole or nothing");
    d.order(
        &mut e,
        3,
        Side::Sell,
        "80",
        stop("99.85", within("0.1")),
        Tif::Fok,
    );
    d.trade(&mut e, "1", "99.85", SELL);
    d.order(
        &mut e,
        4,
        Side::Sell,
        "40",
        stop("99.8", within("0.1")),
        Tif::Fok,
    );
    d.trade(&mut e, "1", "99.8", SELL);
    println!("then market: from the trade that fired it, the rest rests at the band price");
    d.order(
        &mut e,
        5,
        Side::Buy,
        "120",
        stop("100", market("0.1")),
        Tif::Day,
    );
    d.trade(&mut e, "1", "100.05", BUY);
    own(&e, 5);
    expect!(
        r"
        book: bids 99.9 x 50, 99.85 x 10 | asks 100.1 x 40, 100.15 x 60
        trade 1 @ 99.95, unknown aggressor
        fok: whole or nothing
        c3 sell 80 stop 99.85 then within 0.1 fok
            t3 c3 accepted
        trade 1 @ 99.85, sell aggressor
            t4 c3 triggered @ 99.85
            t4 c3 canceled
        c4 sell 40 stop 99.8 then within 0.1 fok
            t5 c4 accepted
        trade 1 @ 99.8, sell aggressor
            t6 c4 triggered @ 99.8
            t6 c4 filled 40 @ 99.9 taker, leaves 0
        then market: from the trade that fired it, the rest rests at the band price
        c5 buy 120 stop 100 then market band 0.1 day
            t7 c5 accepted
        trade 1 @ 100.05, buy aggressor
            t8 c5 triggered @ 100
            t8 c5 filled 40 @ 100.1 taker, leaves 80
            t8 c5 filled 60 @ 100.15 taker, leaves 20
          c5: buy 120 @ 100.15, filled 100, ahead 0
        "
    );
}

fn held(d: &mut Desk, e: &mut matcher::Engine<'_>) {
    d.set(e, &BIDS, &ASKS);
    d.trade(e, "5", "100.05", None);
    d.hold(e, 1, Side::Sell, stop("99.5", within("0.5")));
    d.order(
        e,
        2,
        Side::Sell,
        "10",
        stop("99.6", within("0.5")),
        Tif::Gtc,
    );
    d.order(e, 3, Side::Sell, "10", by("1", "0", within("0")), Tif::Gtc);
    d.hold(e, 4, Side::Buy, stop("100.5", within("0")));
}

pub(crate) fn held_amends() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    held(&mut d, &mut e);
    println!("a held stop: the price is its trigger, tested like a new stop");
    d.amend(&mut e, 1, Some("99.7"), None);
    d.amend(&mut e, 1, Some("100.05"), None);
    d.amend(&mut e, 1, Some("100.2"), None);
    d.amend(&mut e, 1, Some("99.7"), None);
    d.amend(&mut e, 1, Some("99.72"), None);
    d.amend(&mut e, 1, None, Some("0"));
    d.amend(&mut e, 1, None, Some("25"));
    d.amend(&mut e, 4, Some("100.05"), None);
    d.amend(&mut e, 4, Some("100.3"), Some("20"));
    println!("a held trail: quantity only");
    d.amend(&mut e, 3, Some("99"), None);
    d.amend(&mut e, 3, None, Some("5"));
    for coid in 1..=4 {
        own(&e, coid);
    }
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60, 100.2 x 80
        trade 5 @ 100.05, unknown aggressor
        c1 sell 10 stop 99.5 then within 0.5 day
            t3 c1 accepted
        c2 sell 10 stop 99.6 then within 0.5 gtc
            t4 c2 accepted
        c3 sell 10 trail 1 step 0 then within 0 gtc
            t5 c3 accepted
        c4 buy 10 stop 100.5 then within 0 day
            t6 c4 accepted
        a held stop: the price is its trigger, tested like a new stop
        amend c1 px 99.7 qty -
            t7 c1 amended 10 @ 99.7
        amend c1 px 100.05 qty -
            t8 c1 amend rejected: through
        amend c1 px 100.2 qty -
            t9 c1 amend rejected: through
        amend c1 px 99.7 qty -
            t10 c1 amend rejected: no change
        amend c1 px 99.72 qty -
            t11 c1 amend rejected: bad px
        amend c1 px - qty 0
            t12 c1 amend rejected: bad qty
        amend c1 px - qty 25
            t13 c1 amended 25 @ 99.7
        amend c4 px 100.05 qty -
            t14 c4 amend rejected: through
        amend c4 px 100.3 qty 20
            t15 c4 amended 20 @ 100.3
        a held trail: quantity only
        amend c3 px 99 qty -
            t16 c3 amend rejected: bad px
        amend c3 px - qty 5
            t17 c3 amended 5 @ 99.05
          c1: sell 25 held, trigger 99.7
          c2: sell 10 held, trigger 99.6
          c3: sell 5 held, trigger 99.05
          c4: buy 20 held, trigger 100.3
        "
    );
}

pub(crate) fn held_ends() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    held(&mut d, &mut e);
    println!("the amended trigger is the one that fires");
    d.amend(&mut e, 1, Some("99.7"), None);
    d.trade(&mut e, "1", "99.65", SELL);
    d.cancel(&mut e, 2);
    d.cancel(&mut e, 2);
    println!("day end takes the day orders, held or not");
    d.expire(&mut e);
    d.cancel_all(&mut e, None);
    for coid in 1..=4 {
        own(&e, coid);
    }
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60, 100.2 x 80
        trade 5 @ 100.05, unknown aggressor
        c1 sell 10 stop 99.5 then within 0.5 day
            t3 c1 accepted
        c2 sell 10 stop 99.6 then within 0.5 gtc
            t4 c2 accepted
        c3 sell 10 trail 1 step 0 then within 0 gtc
            t5 c3 accepted
        c4 buy 10 stop 100.5 then within 0 day
            t6 c4 accepted
        the amended trigger is the one that fires
        amend c1 px 99.7 qty -
            t7 c1 amended 10 @ 99.7
        trade 1 @ 99.65, sell aggressor
            t8 c1 triggered @ 99.7
            t8 c1 filled 10 @ 100 taker, leaves 0
        cancel c2
            t9 c2 canceled
        cancel c2
            t10 c2 cancel rejected: unknown order
        day end takes the day orders, held or not
        day end
            t11 c4 expired
        cancel all
            t12 c3 canceled
          c1: not open
          c2: not open
          c3: not open
          c4: not open
        "
    );
}

pub(crate) fn protective() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    d.trade(&mut e, "5", "100.05", None);
    println!("closing by hand: cancel the stop, see Canceled, then send the closing order");
    d.order(
        &mut e,
        1,
        Side::Sell,
        "10",
        stop("99", market("0.5")),
        Tif::Gtc,
    );
    d.cancel(&mut e, 1);
    d.order(
        &mut e,
        2,
        Side::Sell,
        "10",
        Kind::Limit(px("100")),
        Tif::Ioc,
    );
    println!("the feed gaps: the book is cleared, a held stop stays");
    d.order(
        &mut e,
        3,
        Side::Sell,
        "10",
        stop("99", within("0.5")),
        Tif::Gtc,
    );
    d.book
        .apply(&Msg::Clear {
            instrument: id(),
            seq: 99,
            ts: Ts::local(at(50)),
            why: Reason::Gap,
        })
        .expect("clear");
    e.book(at(50), d.lane, &d.book, &[], &mut Print);
    own(&e, 3);
    d.trade(&mut e, "1", "98.9", SELL);
    own(&e, 3);
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60, 100.2 x 80
        trade 5 @ 100.05, unknown aggressor
        closing by hand: cancel the stop, see Canceled, then send the closing order
        c1 sell 10 stop 99 then market band 0.5 gtc
            t3 c1 accepted
        cancel c1
            t4 c1 canceled
        c2 sell 10 limit 100 ioc
            t5 c2 accepted
            t5 c2 filled 10 @ 100 taker, leaves 0
        the feed gaps: the book is cleared, a held stop stays
        c3 sell 10 stop 99 then within 0.5 gtc
            t6 c3 accepted
          c3: sell 10 held, trigger 99
        trade 1 @ 98.9, sell aggressor
            t7 c3 triggered @ 99
          c3: sell 10 @ 98.5, filled 0, ahead unknown
        "
    );
}
