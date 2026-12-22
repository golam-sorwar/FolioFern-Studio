# FolioFern Studio engineering guide

## Resume and deliver

- Check `git status -sb`, HEAD, the relevant diff and any active builds first. Preserve uncommitted changes. Never reset, clean, push, publish or tag without authorization.
- Pick a user-visible outcome and a reproducible acceptance check. For a defect, reproduce it first. Carry a change through its interface, processing, saved output and independent verification. Record unsupported cases explicitly.
- Use targeted searches and read the smallest relevant sections. Keep long logs outside the repo. Report the first actionable error, elapsed time, verified results and remaining risks. Avoid repeating plans or pasting logs. See CONTRIBUTING.md for setup and docs/architecture.md for boundaries.
- When parallel work is requested, divide by disjoint files. One owner integrates shared contracts, generated bindings and docs. Keep independent work moving while tests run. Check claims against the actual diff and results.

## Build efficiently

- Use one Cargo coordinator per target directory. Reuse a warm cache, stable toolchain, profile and feature set. Never hard-link target trees, remove locks, or run cargo clean to resolve contention. Serialize shared builds. If targets were hard-linked, switch to a persistent private target per checkout. Check CPU, RAM, logs and Cargo timings before retrying slow builds.
- Batch necessary ff-core changes. Use `cargo check --locked -p <crate>` for types or `cargo test --locked -p <crate> --test <suite> <filter>` for regressions. Skip redundant builds. Regenerate TypeScript through the corresponding Rust export tests. Never hand-edit bindings.
- CLI work uses `node scripts/test-cli.mjs` from the root after setup. It builds the real worker and runs the CLI integration suite. Keep the same HEIF option throughout a task.
- Vue work uses `pnpm test`, `pnpm build` and `pnpm format:check` in apps/desktop. At integration run Rust formatting, Clippy, full platform tests and relevant browser flows per .github/workflows/ci.yml. Package only when relevant. Recheck affected tests after fixes. A filtered run is not release evidence.

## Protect user data

Keep processing offline. Keep external helpers sandboxed and paths behind broker grants. Never log document text, credentials or sensitive paths. Preserve originals by default. Stage, verify and commit outputs safely. Never weaken permissions, remove safety checks or introduce branding in exports. Review dependencies, licences, notices and SBOM when changing distribution.

Maintain docs/progress.md and docs/coverage.md for feature milestones. Separate local results, packaged results and untested platforms. At handoff record revision, outstanding edits, active commands, blocker and next test. Keep instructions here as the single source for all agents.
