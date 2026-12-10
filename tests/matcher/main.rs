mod amend;
mod common;
mod random;
mod rest;
mod take;

use amend::{amends, cancels_and_reuse};
use random::against_reference;
use rest::{cancels, cross, gap, out_of_view, queue};
use take::{limit_takes, market, memory, rejects, validity};

expect_test::main!(
    memory,
    limit_takes,
    market,
    validity,
    rejects,
    queue,
    cancels,
    cross,
    out_of_view,
    gap,
    amends,
    cancels_and_reuse,
    against_reference,
);
