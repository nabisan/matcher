mod amend;
mod common;
mod random;
mod rest;
mod stops;
mod take;
mod trails;
mod waits;

use amend::{amends, cancels_and_reuse};
use random::{against_reference, stops_against_reference};
use rest::{cancels, cross, gap, out_of_view, queue};
use stops::{
    after_firing, both_sides, fired_whole_or_market, held_amends, held_ends, one_trade, protective,
    stop_arrives, stop_rejects,
};
use take::{limit_takes, market, memory, rejects, validity};
use trails::{trail_arrives, trail_rejects, trail_sides, trail_table};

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
    stop_arrives,
    stop_rejects,
    both_sides,
    one_trade,
    after_firing,
    fired_whole_or_market,
    held_amends,
    held_ends,
    protective,
    trail_arrives,
    trail_rejects,
    trail_table,
    trail_sides,
    against_reference,
    stops_against_reference,
);
