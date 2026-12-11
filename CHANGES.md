## Unreleased

## Release v0.2.0

- `Kind::Stop { trigger, then }` and `Kind::Trail { gap, step, then }`, held
  until the last trade reaches the trigger. `Then::Within(distance)` runs the
  order as a limit that far past the trigger, `Then::Market { band }` as a
  market order from the trade that fired it. The gap is `venue::Gap`: an
  amount or a fraction of the price.
- A trail keeps its trigger only. A sell trigger rounds down to the tick and
  moves up; a buy trigger rounds up and moves down; `step` is the least move.
- `What::Triggered { trigger }` before the fired order's fills.
  `Why::Through`: the trigger is already reached, at submit or at amend.
  `Why::BadGap`: a gap that is not positive or off the tick, a fraction not
  between 0 and 1, or a trigger at or under 0.
- One trade: resting orders fill, then sell stops fire from the highest
  trigger, buy stops from the lowest, then trails in arrival order. A fired
  order's own fills fire nothing.
- Amend of a held stop moves its trigger; of a held trail, its quantity only.
  Cancel, cancel all and expire take held orders too.
- `Open` gains `trigger`; a held order has no price yet.
- Changed: `Engine::trade` takes the book, after the lane, because a fired
  order runs against it in the same call.

## Release v0.1.1

- Depend on venue v0.4.0 and book v0.1.1.

## Release v0.1.0

- `Engine`, `Mem`, `Ask`, `Out`, `Sink`: limit and market orders with Day,
  Gtc, Ioc, Fok and post-only; amend, cancel, cancel all, expire.
- Taking against the shown book with a per-price memory of what was taken.
- Resting with a queue place: `trade`, `shrink`, `book`; `Queue::Behind` and
  `Queue::ProRata`.
