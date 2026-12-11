use venue::{ClientOrderId, Gap, Px, Qty, Side};

use crate::lane::Lane;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    Market { band: Px },
    Within(Px),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Limit(Px),
    Market { band: Px },
    Stop { trigger: Px, then: Then },
    Trail { gap: Gap, step: Px, then: Then },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tif {
    Day,
    Gtc,
    Ioc,
    Fok,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask {
    pub coid: ClientOrderId,
    pub lane: Lane,
    pub side: Side,
    pub qty: Qty,
    pub kind: Kind,
    pub tif: Tif,
    pub post_only: bool,
}
