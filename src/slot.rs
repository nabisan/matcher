use core::num::NonZeroU16;

use venue::Side;

use crate::order::Tif;

pub(crate) const UNKNOWN: i64 = i64::MAX;
pub(crate) const HELD: u8 = 1;
pub(crate) const TRAIL: u8 = 2;
pub(crate) const FRACTION: u8 = 4;
pub(crate) const MARKET: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ix(NonZeroU16);

impl Ix {
    pub(crate) fn new(i: usize) -> Option<Ix> {
        u16::try_from(i)
            .ok()
            .and_then(|n| n.checked_add(1))
            .and_then(NonZeroU16::new)
            .map(Ix)
    }

    pub(crate) fn get(self) -> usize {
        usize::from(self.0.get()) - 1
    }
}

#[repr(C, align(64))]
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub(crate) coid: u64,
    pub(crate) qty: i64,
    pub(crate) filled: i64,
    pub(crate) ahead: i64,
    pub(crate) px: i32,
    pub(crate) trigger: i32,
    pub(crate) gap: i32,
    pub(crate) step: i32,
    pub(crate) within: i32,
    pub(crate) next: Option<Ix>,
    pub(crate) prev: Option<Ix>,
    pub(crate) lane: u16,
    pub(crate) side: Side,
    pub(crate) tif: Tif,
    pub(crate) post: bool,
    pub(crate) held: u8,
}

impl Slot {
    pub const EMPTY: Slot = Slot {
        coid: 0,
        qty: 0,
        filled: 0,
        ahead: 0,
        px: 0,
        trigger: 0,
        gap: 0,
        step: 0,
        within: 0,
        next: None,
        prev: None,
        lane: 0,
        side: Side::Buy,
        tif: Tif::Day,
        post: false,
        held: 0,
    };

    pub(crate) fn is(&self, how: u8) -> bool {
        self.held & how != 0
    }
}

const _: () = assert!(size_of::<Slot>() == 64);
const _: () = assert!(size_of::<Option<Ix>>() == 2);
const _: () = assert!(core::mem::offset_of!(Slot, held) == 61);
