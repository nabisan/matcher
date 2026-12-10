use crate::slot::Ix;

const SPREAD: u64 = 0x9E37_79B9_7F4A_7C15;

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    coid: u64,
    ix: Option<Ix>,
}

impl Entry {
    pub const EMPTY: Entry = Entry { coid: 0, ix: None };
}

#[derive(Debug)]
pub(crate) struct Index<'a> {
    table: &'a mut [Entry],
    shift: u32,
}

impl<'a> Index<'a> {
    pub(crate) fn new(table: &'a mut [Entry]) -> Option<Index<'a>> {
        let len = table.len();
        if len < 2 || !len.is_power_of_two() {
            return None;
        }
        table.fill(Entry::EMPTY);
        Some(Index {
            shift: u64::BITS - len.trailing_zeros(),
            table,
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.table.len()
    }

    fn home(&self, coid: u64) -> usize {
        usize::try_from(coid.wrapping_mul(SPREAD) >> self.shift).unwrap_or(0)
    }

    fn after(&self, i: usize) -> usize {
        (i + 1) & (self.table.len() - 1)
    }

    fn find(&self, coid: u64) -> Option<usize> {
        let mut i = self.home(coid);
        loop {
            let e = self.table[i];
            e.ix?;
            if e.coid == coid {
                return Some(i);
            }
            i = self.after(i);
        }
    }

    pub(crate) fn get(&self, coid: u64) -> Option<Ix> {
        self.find(coid).and_then(|i| self.table[i].ix)
    }

    pub(crate) fn insert(&mut self, coid: u64, ix: Ix) {
        let mut i = self.home(coid);
        while self.table[i].ix.is_some() {
            i = self.after(i);
        }
        self.table[i] = Entry { coid, ix: Some(ix) };
    }

    pub(crate) fn remove(&mut self, coid: u64) {
        let Some(mut hole) = self.find(coid) else {
            return;
        };
        let mut i = hole;
        loop {
            i = self.after(i);
            let e = self.table[i];
            if e.ix.is_none() {
                break;
            }
            let start = self.home(e.coid);
            let stays = if hole <= i {
                hole < start && start <= i
            } else {
                hole < start || start <= i
            };
            if !stays {
                self.table[hole] = e;
                hole = i;
            }
        }
        self.table[hole] = Entry::EMPTY;
    }
}
