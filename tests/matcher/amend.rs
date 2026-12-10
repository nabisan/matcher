use expect_test::expect;
use matcher::{Kind, Queue, Tif};
use venue::{ClientOrderId, Side};

use crate::common::{Desk, Store, own, px};

const BIDS: [(&str, &str); 2] = [("100", "300"), ("99.95", "100")];
const ASKS: [(&str, &str); 2] = [("100.10", "40"), ("100.15", "60")];

pub(crate) fn amends() {
    let mut store = Store::new(8, 16, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    d.limit(&mut e, 1, Side::Buy, "50", "100");
    d.trade(&mut e, "100", "100", Some(Side::Sell));
    own(&e, 1);
    println!("a smaller quantity keeps its place");
    d.amend(&mut e, 1, None, Some("30"));
    own(&e, 1);
    println!("a larger quantity goes to the back");
    d.amend(&mut e, 1, None, Some("60"));
    own(&e, 1);
    println!("a new price goes to the back of that price");
    d.amend(&mut e, 1, Some("99.95"), None);
    own(&e, 1);
    println!("a marketable price takes first");
    d.amend(&mut e, 1, Some("100.10"), None);
    own(&e, 1);
    println!("the quantity is the new total, filled part included");
    d.amend(&mut e, 1, None, Some("40"));
    d.amend(&mut e, 1, None, Some("45"));
    own(&e, 1);
    d.amend(&mut e, 1, Some("100.15"), Some("105"));
    own(&e, 1);
    println!("refused");
    d.limit(&mut e, 2, Side::Buy, "10", "99.95");
    d.amend(&mut e, 9, Some("100"), None);
    d.amend(&mut e, 2, None, None);
    d.amend(&mut e, 2, Some("99.95"), Some("10"));
    d.amend(&mut e, 2, Some("99.93"), None);
    d.amend(&mut e, 2, None, Some("0"));
    d.post(&mut e, 3, Side::Sell, "10", "100.20");
    d.amend(&mut e, 3, Some("100"), None);
    d.amend(&mut e, 3, Some("100.05"), None);
    own(&e, 3);
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
        c1 buy 50 limit 100 day
            t2 c1 accepted
        trade 100 @ 100, sell aggressor
          c1: buy 50 @ 100, filled 0, ahead 200
        a smaller quantity keeps its place
        amend c1 px - qty 30
            t4 c1 amended 30 @ 100
          c1: buy 30 @ 100, filled 0, ahead 200
        a larger quantity goes to the back
        amend c1 px - qty 60
            t5 c1 amended 60 @ 100
          c1: buy 60 @ 100, filled 0, ahead 300
        a new price goes to the back of that price
        amend c1 px 99.95 qty -
            t6 c1 amended 60 @ 99.95
          c1: buy 60 @ 99.95, filled 0, ahead 100
        a marketable price takes first
        amend c1 px 100.10 qty -
            t7 c1 amended 60 @ 100.1
            t7 c1 filled 40 @ 100.1 taker, leaves 20
          c1: buy 60 @ 100.1, filled 40, ahead 0
        the quantity is the new total, filled part included
        amend c1 px - qty 40
            t8 c1 amend rejected: bad qty
        amend c1 px - qty 45
            t9 c1 amended 45 @ 100.1
          c1: buy 45 @ 100.1, filled 40, ahead 0
        amend c1 px 100.15 qty 105
            t10 c1 amended 105 @ 100.15
            t10 c1 filled 60 @ 100.15 taker, leaves 5
          c1: buy 105 @ 100.15, filled 100, ahead 0
        refused
        c2 buy 10 limit 99.95 day
            t11 c2 accepted
        amend c9 px 100 qty -
            t12 c9 amend rejected: unknown order
        amend c2 px - qty -
            t13 c2 amend rejected: no change
        amend c2 px 99.95 qty 10
            t14 c2 amend rejected: no change
        amend c2 px 99.93 qty -
            t15 c2 amend rejected: bad px
        amend c2 px - qty 0
            t16 c2 amend rejected: bad qty
        c3 sell 10 limit 100.2 day post-only
            t17 c3 accepted
        amend c3 px 100 qty -
            t18 c3 amend rejected: would take
        amend c3 px 100.05 qty -
            t19 c3 amended 10 @ 100.05
          c3: sell 10 @ 100.05, filled 0, ahead 0
        "
    );
}

pub(crate) fn cancels_and_reuse() {
    let mut store = Store::new(2, 4, 1);
    let mut e = store.engine(Queue::Behind);
    let mut d = Desk::new(&mut e);
    d.set(&mut e, &BIDS, &ASKS);
    d.limit(&mut e, 1, Side::Buy, "10", "99.95");
    d.limit(&mut e, 2, Side::Sell, "10", "100.20");
    d.limit(&mut e, 3, Side::Buy, "10", "99.90");
    d.cancel(&mut e, 1);
    d.cancel(&mut e, 1);
    d.limit(&mut e, 3, Side::Buy, "10", "99.90");
    d.cancel_all(&mut e, Some(d.lane));
    d.cancel_all(&mut e, None);
    println!("a finished order's id can be used again");
    d.limit(&mut e, 1, Side::Buy, "10", "99.95");
    d.cancel(&mut e, 1);
    let mut live = 0;
    for round in 0..5000_u64 {
        let coid = 100 + round;
        d.order_quiet(&mut e, coid, Side::Buy, Kind::Limit(px("99.90")), Tif::Gtc);
        if round % 2 == 1 {
            d.cancel_quiet(&mut e, coid - 1);
            d.cancel_quiet(&mut e, coid);
        }
        live = [coid - 1, coid]
            .iter()
            .filter(|c| e.open(ClientOrderId(**c)).is_some())
            .count();
    }
    println!("5000 orders through two slots, open at the end: {live}");
    expect!(
        r"
        book: bids 100 x 300, 99.95 x 100 | asks 100.1 x 40, 100.15 x 60
        c1 buy 10 limit 99.95 day
            t2 c1 accepted
        c2 sell 10 limit 100.2 day
            t3 c2 accepted
        c3 buy 10 limit 99.9 day
            t4 c3 rejected: full
        cancel c1
            t5 c1 canceled
        cancel c1
            t6 c1 cancel rejected: unknown order
        c3 buy 10 limit 99.9 day
            t7 c3 accepted
        cancel all
            t8 c3 canceled
            t8 c2 canceled
        cancel all
        a finished order's id can be used again
        c1 buy 10 limit 99.95 day
            t10 c1 accepted
        cancel c1
            t11 c1 canceled
        5000 orders through two slots, open at the end: 0
        "
    );
}
