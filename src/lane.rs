use core::error::Error;
use core::fmt;

use book::Book;
use venue::{InstrumentId, Px, Side};

use crate::slot::{HELD, Ix, TRAIL};

pub const DEPTH: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Lane(pub(crate) u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneError {
    Full,
    Tick,
}

impl fmt::Display for LaneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            LaneError::Full => "no lane left",
            LaneError::Tick => "bad tick",
        })
    }
}

impl Error for LaneError {}

#[derive(Clone, Copy, Debug)]
struct Taken {
    px: i32,
    qty: i64,
}

const NOTHING: Taken = Taken { px: 0, qty: 0 };

#[derive(Clone, Copy, Debug)]
pub struct LaneState {
    pub(crate) instrument: Option<InstrumentId>,
    pub(crate) tick: i64,
    pub(crate) last: Option<i32>,
    pub(crate) heads: [Option<Ix>; 2],
    pub(crate) up: Option<Ix>,
    pub(crate) down: Option<Ix>,
    pub(crate) trails: Option<Ix>,
    taken: [[Taken; DEPTH]; 2],
}

pub(crate) fn row(side: Side) -> usize {
    match side {
        Side::Buy => 0,
        Side::Sell => 1,
    }
}

pub(crate) fn opposite(side: Side) -> Side {
    match side {
        Side::Buy => Side::Sell,
        Side::Sell => Side::Buy,
    }
}

pub(crate) fn better(side: Side, a: i32, b: i32) -> bool {
    match side {
        Side::Buy => a > b,
        Side::Sell => a < b,
    }
}

fn reaches(side: Side, level: i32, limit: i32) -> bool {
    match side {
        Side::Buy => level <= limit,
        Side::Sell => level >= limit,
    }
}

impl LaneState {
    pub const EMPTY: LaneState = LaneState {
        instrument: None,
        tick: 1,
        last: None,
        heads: [None; 2],
        up: None,
        down: None,
        trails: None,
        taken: [[NOTHING; DEPTH]; 2],
    };

    pub(crate) fn head(&mut self, held: u8, side: Side) -> &mut Option<Ix> {
        if held & HELD == 0 {
            &mut self.heads[row(side)]
        } else if held & TRAIL != 0 {
            &mut self.trails
        } else {
            match side {
                Side::Buy => &mut self.up,
                Side::Sell => &mut self.down,
            }
        }
    }

    pub(crate) fn tick_of(&self, px: Px) -> Option<i32> {
        let raw = px.raw();
        if raw % self.tick != 0 {
            return None;
        }
        i32::try_from(raw / self.tick).ok()
    }

    pub(crate) fn px_of(&self, t: i32) -> Px {
        Px::from_raw(i64::from(t).saturating_mul(self.tick))
    }

    fn used(&self, side: Side, t: i32) -> i64 {
        self.taken[row(side)]
            .iter()
            .find(|e| e.qty > 0 && e.px == t)
            .map_or(0, |e| e.qty)
    }

    fn claim(&mut self, side: Side, t: i32, qty: i64) -> bool {
        let table = &mut self.taken[row(side)];
        let mut spare = None;
        for (i, e) in table.iter_mut().enumerate() {
            if e.qty > 0 && e.px == t {
                e.qty = e.qty.saturating_add(qty);
                return true;
            }
            if e.qty == 0 && spare.is_none() {
                spare = Some(i);
            }
        }
        match spare {
            Some(i) => {
                table[i] = Taken { px: t, qty };
                true
            }
            None => false,
        }
    }

    pub(crate) fn forget(&mut self, side: Side, t: i32) {
        for e in &mut self.taken[row(side)] {
            if e.px == t {
                *e = NOTHING;
            }
        }
    }

    pub(crate) fn wipe(&mut self) {
        self.taken = [[NOTHING; DEPTH]; 2];
    }

    pub(crate) fn crosses(&self, book: &Book, side: Side, limit: i32) -> bool {
        book.best(opposite(side))
            .and_then(|l| self.tick_of(l.px))
            .is_some_and(|t| reaches(side, t, limit))
    }

    pub(crate) fn open(&self, book: &Book, side: Side, limit: i32, want: i64) -> i64 {
        let mut trial = *self;
        trial.sweep(book, side, limit, want, &mut |_, _| {})
    }

    pub(crate) fn sweep(
        &mut self,
        book: &Book,
        side: Side,
        limit: i32,
        want: i64,
        each: &mut impl FnMut(i32, i64),
    ) -> i64 {
        let from = opposite(side);
        let mut got = 0;
        for level in book.levels(from) {
            if got == want {
                break;
            }
            let Some(t) = self.tick_of(level.px) else {
                continue;
            };
            if !reaches(side, t, limit) {
                break;
            }
            let open = level.qty.raw() - self.used(from, t);
            if open <= 0 {
                continue;
            }
            let fill = open.min(want - got);
            if !self.claim(from, t, fill) {
                break;
            }
            got += fill;
            each(t, fill);
        }
        got
    }
}
