use core::fmt;

use time_ns::Time;
use venue::{ClientOrderId, Liquidity, Px, Qty};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    UnknownLane,
    UnknownOrder,
    Duplicate,
    BadQty,
    BadPx,
    NoMarket,
    WouldTake,
    NoChange,
    Full,
    Through,
    BadGap,
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Why::UnknownLane => "unknown lane",
            Why::UnknownOrder => "unknown order",
            Why::Duplicate => "duplicate",
            Why::BadQty => "bad qty",
            Why::BadPx => "bad px",
            Why::NoMarket => "no market",
            Why::WouldTake => "would take",
            Why::NoChange => "no change",
            Why::Full => "full",
            Why::Through => "through",
            Why::BadGap => "bad gap",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Accepted,
    Rejected(Why),
    Filled {
        px: Px,
        qty: Qty,
        leaves: Qty,
        liquidity: Liquidity,
    },
    Amended {
        px: Px,
        qty: Qty,
    },
    AmendRejected(Why),
    Canceled,
    CancelRejected(Why),
    Expired,
    Triggered {
        trigger: Px,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Out {
    pub coid: ClientOrderId,
    pub at: Time,
    pub what: What,
}

pub trait Sink {
    fn put(&mut self, out: Out);
}
