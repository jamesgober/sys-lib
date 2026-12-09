# sys-lib documentation

| Document | What it covers |
|---|---|
| [API.md](./API.md) | Every public item, the version it arrived in, its cost, and examples |
| [ARCHITECTURE.md](./ARCHITECTURE.md) | How the crate is built: the platform boundary, the parsers, caching |
| [SOURCES.md](./SOURCES.md) | Where each value comes from on each operating system |
| [PLATFORM-NOTES.md](./PLATFORM-NOTES.md) | What differs by platform, and the readings a platform cannot answer |
| [PERFORMANCE.md](./PERFORMANCE.md) | Measured costs against the crates people use instead, and the method |
| [SECURITY.md](./SECURITY.md) | What the crate guarantees, the threats and their tests, and how to report a vulnerability |
| [DEVICE-ID.md](./DEVICE-ID.md) | How the application-scoped device id is derived, and what it is not for |
| [STABILITY-1.0.md](./STABILITY-1.0.md) | What 1.x guarantees, the 1.0 checklist, and the test behind every requirement, edge case, and threat |
| [release/](./release/) | The notes for each release |

The design and the decision log are in [`dev/PLAN.md`](../dev/PLAN.md), the schedule in [`dev/ROADMAP.md`](../dev/ROADMAP.md), and every change in [`CHANGELOG.md`](../CHANGELOG.md).
