# Stage 2: stops and trails

- STATUS: CLOSED
- PRIORITY: 80
- TAGS: stage

Kind::Stop and Kind::Trail, triggered off the last trade. Needs the venue
model additions (v0.4.0) and venue_upstox emitting MarketEvent::Trade.

2026-12-11: chosen to do. The model additions are venue task 20261206-280004;
the trades are venue_upstox task 20261211-400006.

2026-12-11: done in v0.2.0, as on the design page (group "stops and trails").
`Engine::trade` now takes the book: a fired order runs against it in the same
call. The gap type is venue's `Gap`, not a copy.

Checked: 13 transcripts, one per rule and for both trail tables; the reference
matcher in tests/ holds and fires stops its own way and gives the same events
on six random streams of 40000 steps (621 to 699 stops fired in each); the 13
earlier transcripts are unchanged.

Bench on gt-algo (m7i-flex.xlarge, nice 19, load about 6, least of 5 runs):
a trade costs 27 to 32 ns with no, 1 or 16 held stops, against 22 to 25 ns in
v0.1.1; 2 to 4 ns of that is the call no longer being inlined into the bench
loop. 16 held trails: 88 to 94 ns, about 4 ns a trail. Submit a stop, fire it
and trade back: 152 ns.
