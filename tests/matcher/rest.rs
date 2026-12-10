use book::{Msg, Reason};
use expect_test::expect;
use matcher::Queue;
use venue::{Side, Ts};

use crate::common::{Desk, Print, Store, at, id, own};

const BIDS: [(&str, &str); 2] = [("100", "300"), ("99.95", "100")];
const ASKS: [(&str, &str); 2] = [("100.10", "40"), ("100.15", "60")];
const SELL: Option<Side> = Some(Side::Sell);
const BUY: Option<Side> = Some(Side::Buy);

pub(crate) fn queue() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    d.limit(&mut e, 1, Side::Buy, "50", "100");
    own(&e, 1);
    println!("buyers lifting the ask do not move a bid");
    d.trade(&mut e, "40", "100.10", BUY);
    println!("a sale above our bid never reached us");
    d.trade(&mut e, "40", "100.05", SELL);
    own(&e, 1);
    d.trade(&mut e, "100", "100", SELL);
    own(&e, 1);
    d.trade(&mut e, "220", "100", SELL);
    own(&e, 1);
    d.trade(&mut e, "500", "100", SELL);
    own(&e, 1);
    println!("two of our orders at one price share a trade in arrival order");
    d.limit(&mut e, 2, Side::Buy, "30", "99.95");
    d.limit(&mut e, 3, Side::Buy, "30", "99.95");
    d.trade(&mut e, "120", "99.95", SELL);
    own(&e, 2);
    own(&e, 3);
    d.trade(&mut e, "25", "99.95", SELL);
    own(&e, 2);
    own(&e, 3);
    println!("a trade through our price fills us whatever was ahead");
    d.limit(&mut e, 4, Side::Buy, "40", "100");
    d.trade(&mut e, "30", "99.95", SELL);
    own(&e, 4);
    println!("inside the spread nothing is ahead; side unknown counts for both sides");
    d.limit(&mut e, 5, Side::Sell, "20", "100.05");
    own(&e, 5);
    d.trade(&mut e, "15", "100.05", None);
    own(&e, 5);
    own(&e, 4);
    println!("the better price fills first");
    d.limit(&mut e, 6, Side::Sell, "10", "100.10");
    d.trade(&mut e, "12", "100.10", BUY);
    own(&e, 5);
    own(&e, 6);
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
        c1 buy 50 limit 100 day
            t2 c1 accepted
          c1: buy 50 @ 100, filled 0, ahead 300
        buyers lifting the ask do not move a bid
        trade 40 @ 100.10, buy aggressor
        a sale above our bid never reached us
        trade 40 @ 100.05, sell aggressor
          c1: buy 50 @ 100, filled 0, ahead 300
        trade 100 @ 100, sell aggressor
          c1: buy 50 @ 100, filled 0, ahead 200
        trade 220 @ 100, sell aggressor
            t6 c1 filled 20 @ 100 maker, leaves 30
          c1: buy 50 @ 100, filled 20, ahead 0
        trade 500 @ 100, sell aggressor
            t7 c1 filled 30 @ 100 maker, leaves 0
          c1: not open
        two of our orders at one price share a trade in arrival order
        c2 buy 30 limit 99.95 day
            t8 c2 accepted
        c3 buy 30 limit 99.95 day
            t9 c3 accepted
        trade 120 @ 99.95, sell aggressor
            t10 c2 filled 20 @ 99.95 maker, leaves 10
          c2: buy 30 @ 99.95, filled 20, ahead 0
          c3: buy 30 @ 99.95, filled 0, ahead 0
        trade 25 @ 99.95, sell aggressor
            t11 c2 filled 10 @ 99.95 maker, leaves 0
            t11 c3 filled 15 @ 99.95 maker, leaves 15
          c2: not open
          c3: buy 30 @ 99.95, filled 15, ahead 0
        a trade through our price fills us whatever was ahead
        c4 buy 40 limit 100 day
            t12 c4 accepted
        trade 30 @ 99.95, sell aggressor
            t13 c4 filled 30 @ 100 maker, leaves 10
          c4: buy 40 @ 100, filled 30, ahead 0
        inside the spread nothing is ahead; side unknown counts for both sides
        c5 sell 20 limit 100.05 day
            t14 c5 accepted
          c5: sell 20 @ 100.05, filled 0, ahead 0
        trade 15 @ 100.05, unknown aggressor
            t15 c5 filled 15 @ 100.05 maker, leaves 5
          c5: sell 20 @ 100.05, filled 15, ahead 0
          c4: buy 40 @ 100, filled 30, ahead 0
        the better price fills first
        c6 sell 10 limit 100.1 day
            t16 c6 accepted
        trade 12 @ 100.10, buy aggressor
            t17 c5 filled 5 @ 100.05 maker, leaves 0
          c5: not open
          c6: sell 10 @ 100.1, filled 0, ahead 33
        "
    );
}

pub(crate) fn cancels() {
    for queue in [Queue::Behind, Queue::ProRata] {
        println!("{queue:?}");
        let mut store = Store::new(8, 16, 1);
        let mut e = store.engine(queue);
        let mut d = Desk::new(&mut e);
        d.set(&mut e, &BIDS, &ASKS);
        d.limit(&mut e, 1, Side::Buy, "50", "100");
        println!("others join: the level grows, our place does not move");
        d.set(&mut e, &[("100", "450"), ("99.95", "100")], &ASKS);
        own(&e, 1);
        println!("150 cancel");
        d.set(&mut e, &[("100", "300"), ("99.95", "100")], &ASKS);
        own(&e, 1);
        println!("one packet: the level drops 200, 100 of it traded");
        d.packet(
            &mut e,
            &[("100", "100"), ("99.95", "100")],
            &ASKS,
            "100",
            Some("100"),
        );
        own(&e, 1);
        println!("the level empties and comes back");
        d.set(&mut e, &[("99.95", "100")], &ASKS);
        own(&e, 1);
        d.set(&mut e, &[("100", "500"), ("99.95", "100")], &ASKS);
        own(&e, 1);
    }
    expect!(
        r"
        Behind
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
        c1 buy 50 limit 100 day
            t2 c1 accepted
        others join: the level grows, our place does not move
        book: bids 100 x 450, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
          c1: buy 50 @ 100, filled 0, ahead 300
        150 cancel
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
          cancel buy 150 @ 100
          c1: buy 50 @ 100, filled 0, ahead 300
        one packet: the level drops 200, 100 of it traded
        book: bids 100 x 100, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
          trade 100 @ 100, sell aggressor
          cancel buy 100 @ 100
          c1: buy 50 @ 100, filled 0, ahead 100
        the level empties and comes back
        book: bids 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
          cancel buy 100 @ 100
          c1: buy 50 @ 100, filled 0, ahead 0
        book: bids 100 x 500, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
          c1: buy 50 @ 100, filled 0, ahead 0
        ProRata
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
        c1 buy 50 limit 100 day
            t2 c1 accepted
        others join: the level grows, our place does not move
        book: bids 100 x 450, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
          c1: buy 50 @ 100, filled 0, ahead 300
        150 cancel
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
          cancel buy 150 @ 100
          c1: buy 50 @ 100, filled 0, ahead 200
        one packet: the level drops 200, 100 of it traded
        book: bids 100 x 100, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
          trade 100 @ 100, sell aggressor
          cancel buy 100 @ 100
          c1: buy 50 @ 100, filled 0, ahead 50
        the level empties and comes back
        book: bids 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
          cancel buy 100 @ 100
          c1: buy 50 @ 100, filled 0, ahead 0
        book: bids 100 x 500, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
          c1: buy 50 @ 100, filled 0, ahead 0
        "
    );
}

pub(crate) fn cross() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    d.limit(&mut e, 1, Side::Buy, "50", "100.05");
    d.limit(&mut e, 2, Side::Buy, "50", "100.05");
    println!("the ask comes down to our bid: we fill at our own price");
    d.set(&mut e, &BIDS, &[("100.05", "20"), ("100.10", "40")]);
    println!("the same 20 are not ours twice");
    d.set(&mut e, &BIDS, &[("100.05", "20"), ("100.10", "40")]);
    println!("15 more arrive");
    d.set(&mut e, &BIDS, &[("100.05", "35"), ("100.10", "40")]);
    println!("a lower ask fills the first order, then the second");
    d.set(
        &mut e,
        &[("99.90", "10")],
        &[("99.95", "30"), ("100.05", "35")],
    );
    own(&e, 1);
    own(&e, 2);
    println!("a resting ask against a rising bid");
    d.limit(&mut e, 3, Side::Sell, "25", "100.20");
    d.set(
        &mut e,
        &[("100.25", "10"), ("100.20", "10")],
        &[("100.30", "5")],
    );
    own(&e, 3);
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
        c1 buy 50 limit 100.05 day
            t2 c1 accepted
        c2 buy 50 limit 100.05 day
            t3 c2 accepted
        the ask comes down to our bid: we fill at our own price
        book: bids 100 x 300, 99.95 x 100 | asks 100.05 x 20, 100.1 x 40
          cancel sell 60 @ 100.15
            t4 c1 filled 20 @ 100.05 maker, leaves 30
        the same 20 are not ours twice
        book: bids 100 x 300, 99.95 x 100 | asks 100.05 x 20, 100.1 x 40
        15 more arrive
        book: bids 100 x 300, 99.95 x 100 | asks 100.05 x 35, 100.1 x 40
            t6 c1 filled 15 @ 100.05 maker, leaves 15
        a lower ask fills the first order, then the second
        book: bids 99.9 x 10 | asks 99.95 x 30, 100.05 x 35
          cancel buy 300 @ 100
          cancel buy 100 @ 99.95
          cancel sell 40 @ 100.1
            t7 c1 filled 15 @ 100.05 maker, leaves 0
            t7 c2 filled 15 @ 100.05 maker, leaves 35
          c1: not open
          c2: buy 50 @ 100.05, filled 15, ahead 0
        a resting ask against a rising bid
        c3 sell 25 limit 100.2 day
            t8 c3 accepted
        book: bids 100.25 x 10, 100.2 x 10 | asks 100.3 x 5
          cancel buy 10 @ 99.9
          cancel sell 30 @ 99.95
          cancel sell 35 @ 100.05
            t9 c3 filled 20 @ 100.2 maker, leaves 5
          c3: sell 25 @ 100.2, filled 20, ahead 0
        "
    );
}

pub(crate) fn out_of_view() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    let five = [
        ("100", "300"),
        ("99.95", "100"),
        ("99.90", "150"),
        ("99.85", "500"),
        ("99.80", "75"),
    ];
    d.set(&mut e, &five, &ASKS);
    d.limit(&mut e, 1, Side::Buy, "40", "99.70");
    own(&e, 1);
    println!("a trade at a price we cannot see moves nothing");
    d.trade(&mut e, "60", "99.70", SELL);
    own(&e, 1);
    println!("the window slides down and shows our price");
    let lower = [
        ("99.90", "150"),
        ("99.85", "500"),
        ("99.80", "75"),
        ("99.75", "20"),
        ("99.70", "80"),
    ];
    d.set(&mut e, &lower, &ASKS);
    own(&e, 1);
    d.trade(&mut e, "100", "99.70", SELL);
    own(&e, 1);
    println!("a short window hides nothing: an empty price has no queue");
    d.set(&mut e, &BIDS, &ASKS);
    d.limit(&mut e, 2, Side::Buy, "40", "99.50");
    own(&e, 2);
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100, 99.9 x 150, 99.85 x 500, 99.8 x 75 | asks 100.1 x 40, 100.15 x 60
        c1 buy 40 limit 99.7 day
            t2 c1 accepted
          c1: buy 40 @ 99.7, filled 0, ahead unknown
        a trade at a price we cannot see moves nothing
        trade 60 @ 99.70, sell aggressor
          c1: buy 40 @ 99.7, filled 0, ahead unknown
        the window slides down and shows our price
        book: bids 99.9 x 150, 99.85 x 500, 99.8 x 75, 99.75 x 20, 99.7 x 80 | asks 100.1 x 40, 100.15 x 60
          cancel buy 300 @ 100
          cancel buy 100 @ 99.95
          c1: buy 40 @ 99.7, filled 0, ahead 80
        trade 100 @ 99.70, sell aggressor
            t5 c1 filled 20 @ 99.7 maker, leaves 20
          c1: buy 40 @ 99.7, filled 20, ahead 0
        a short window hides nothing: an empty price has no queue
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
          cancel buy 150 @ 99.9
          cancel buy 500 @ 99.85
          cancel buy 75 @ 99.8
          cancel buy 20 @ 99.75
          cancel buy 80 @ 99.7
        c2 buy 40 limit 99.5 day
            t7 c2 accepted
          c2: buy 40 @ 99.5, filled 0, ahead 0
        "
    );
}

pub(crate) fn gap() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    d.limit(&mut e, 1, Side::Buy, "40", "100.10");
    d.limit(&mut e, 2, Side::Buy, "10", "100.10");
    own(&e, 2);
    println!("the feed gaps: the book is cleared");
    d.book
        .apply(&Msg::Clear {
            instrument: id(),
            seq: 99,
            ts: Ts::local(at(50)),
            why: Reason::Gap,
        })
        .expect("clear");
    e.book(at(50), d.lane, &d.book, &[], &mut Print);
    d.limit(&mut e, 3, Side::Buy, "5", "100");
    own(&e, 3);
    d.order(
        &mut e,
        4,
        Side::Buy,
        "5",
        matcher::Kind::Limit(crate::common::px("100.10")),
        matcher::Tif::Ioc,
    );
    println!("the snapshot after the gap is a fresh book");
    d.set(&mut e, &BIDS, &ASKS);
    own(&e, 2);
    own(&e, 3);
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
        c1 buy 40 limit 100.1 day
            t2 c1 accepted
            t2 c1 filled 40 @ 100.1 taker, leaves 0
        c2 buy 10 limit 100.1 day
            t3 c2 accepted
          c2: buy 10 @ 100.1, filled 0, ahead 0
        the feed gaps: the book is cleared
        c3 buy 5 limit 100 day
            t4 c3 accepted
          c3: buy 5 @ 100, filled 0, ahead unknown
        c4 buy 5 limit 100.1 ioc
            t5 c4 accepted
            t5 c4 canceled
        the snapshot after the gap is a fresh book
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
            t6 c2 filled 10 @ 100.1 maker, leaves 0
          c2: not open
          c3: buy 5 @ 100, filled 0, ahead 300
        "
    );
}
