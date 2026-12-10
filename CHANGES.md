## Unreleased

## Release v0.1.0

- `Engine`, `Mem`, `Ask`, `Out`, `Sink`: limit and market orders with Day,
  Gtc, Ioc, Fok and post-only; amend, cancel, cancel all, expire.
- Taking against the shown book with a per-price memory of what was taken.
- Resting with a queue place: `trade`, `shrink`, `book`; `Queue::Behind` and
  `Queue::ProRata`.
