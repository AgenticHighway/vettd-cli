# Tasks

- [x] 1.1 Logs are followed as they grow, and always match a whole read. Verify: `cargo test live::`.
- [x] 1.2 The page is served to this computer only. Verify: `cargo test --test live`, `scripts/check-no-network.sh`.
- [x] 1.3 The page changes in place and says whether it is live. Verify: `npm run test:live` in `tui-tests`.
- [x] 1.4 A new request shows within 2 seconds on a large set of logs. Verify: `scripts/measure-live.mjs`; on 170,000 made-up requests, about 1 second in the middle and 1.7 at most.
- [x] 1.5 Watch it in a real browser on a person's own Windows computer: a request appears, nothing moves, and it says when it isn't live. Done by hand on made-up logs, and three faults fixed. No test opens a real browser.
