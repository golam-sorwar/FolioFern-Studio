# Instructions for AI agents

Rules for any AI agent that changes this repository. People follow the same ones; [CONTRIBUTING.md](CONTRIBUTING.md) explains the set-up. What the owner says in a conversation comes before this file, except that a safety rule is never dropped without saying so first.

QuireHut is a desktop application for PDFs and pictures. Three promises decide every design question: **it works offline, it never damages a person's file, and it says honestly what it could not do.**

## Before you change anything

1. Read [docs/architecture.md](docs/architecture.md) and [docs/specification-notes.md](docs/specification-notes.md). The second lists what must never happen.
2. Run `node scripts/setup.mjs` once. It fetches the pinned engines and turns on the checks before a commit and a push.
3. Look for existing code that does the job. Most helpers already exist in `crates/core`, `crates/pdf` or `apps/desktop/src/lib`.
4. Check [docs/limitations-reference.md](docs/limitations-reference.md) before calling something a bug or a missing feature.

5. Look at `git status -sb`, the latest commit and running builds. Keep changes that are not yours. Never reset, clean, push, publish or tag without being asked.

## Work quickly

- Choose a result a person can see and a check that proves it. Reproduce a defect before fixing it. Take a change through its interface, processing, saved file and an independent check.
- Read only what you need. Keep long logs outside the repository and report the first error that can be acted on, the time taken, verified results and what is left.
- When several people or agents work at once, divide by files. One of them joins shared types, generated bindings and documents, and compares every claim with the change itself.
- One builder for each target folder, with the same toolchain, profile and features throughout. Never hard-link target folders, remove locks or run `cargo clean` to get past waiting. Look at processor, memory and logs before trying a slow build again.
- Collect changes to `ff-core` before building; everything depends on it. Use `cargo check --locked -p <crate>` for types, or one `cargo test --locked -p <crate> --test <suite> <filter>`, not both. `node scripts/test-cli.mjs` builds the real worker and tests the command line. A filtered run is no evidence for a release; [ci.yml](.github/workflows/ci.yml) (`.github/workflows/ci.yml`) shows the complete set.

## Where things belong

| Place | Holds | Must not |
| --- | --- | --- |
| `crates/core` | Operations, page selections, units, warnings, errors, recipes. Plain data | Read files or depend on another crate here |
| `crates/mail` | Local email sandbox: SMTP capture on loopback, SQLite message store, MIME parsing, validation, simulations and the local REST API | Deliver mail, open external links, use the network beyond loopback, or know about the page |
| `crates/pdf` | Reading, drawing, editing and checking PDFs | Know about windows, sessions or paths |
| `crates/imaging` | Pictures: decoding, geometry, colour, encoding | The same |
| `crates/resize` | Resampling pictures. Kept apart because it takes long to compile | Depend on other crates here |
| `crates/convert` | Conversion between formats | The same |
| `crates/translate` | The translation engine: reads a model and its vocabulary, and turns sentences into sentences | Depend on anything, or know about files |
| `crates/export` | Naming results and saving them safely | Write to an input in place |
| `crates/worker` | The process that opens untrusted files. `pipeline.rs` runs every operation | Use the network |
| `crates/jobs` | Worker processes and the queue | Parse documents |
| `crates/broker` | Opened files, sessions, settings. The only part that knows paths | Parse documents, show a path to the page, or use the network |
| `crates/cli` | The `quirehut-cli` command | Have logic of its own |
| `crates/harness` | Serves the real page to a browser for tests | Be packaged |
| `apps/desktop/src` | The page: `views` are screens, `editor` the PDF editor, `markdown` the Markdown workspace, `lib` logic without markup | Hold paths, or reach files or the network |
| `apps/desktop/src/bindings` | Types generated from Rust | Be edited by hand |
| `apps/desktop/src-tauri` | The window, menus and packaging | Have document logic |
| `tests/ui` | Complete workflows in a browser | |
| `scripts` | `setup`, `dev`, `test`, `package`, `notices`, `languages`, `models`, `mail-support`, `spam-rules`, `measure`, `rules`, `tesseract`, `ffmpeg`, `installer-art`, `collect`, `release-meta`, `updates`, `try-package`, `mac-build-tools`; checks: `test-cli`, `test-linux-setup`, `test-publish`, `check-agent-docs` | |

Do not add a crate, a top-level folder or a dependency when an existing one will do. A new dependency needs a permissive licence, must work offline, and is followed by `node scripts/notices.mjs`.

### Adding an operation

Always in this order, so the editor, batches, recipes and the command line all get it:

1. Describe it as data in `crates/core/src/ops.rs`.
2. Write the work in `crates/pdf`, `crates/imaging` or `crates/convert`, with a test.
3. Connect it in `crates/worker/src/pipeline.rs`.
4. Run `cargo test -p ff-core -p ff-broker --lib` to generate the TypeScript types.
5. Add it to the page, starting in `apps/desktop/src/lib`.
6. If a result loses anything, add a warning code in the engine and plain words in `apps/desktop/src/lib/format.ts`.

## Rules for code

- Copy the style of the file you are in. Formatters decide the layout: `cargo fmt` and `pnpm format`.
- No warnings. Fix the cause instead of adding `allow`.
- Files people open are hostile. Limit sizes, depths and counts, return an error, and never panic on input.
- `unwrap` and `expect` belong in tests, or where a comment proves that failure is impossible.
- Comments say why, not what. Plain words, no history, no names of people or tools.
- Words on the screen are short and calm. They say what happened and what to do next.
- Every control has a name, works from the keyboard, and fits at 1024 × 640 in light and dark.
- Delete what your change made unused. Do not leave old code in comments, and do not reformat or rename things you were not asked about.

### PDF editing

This is the most delicate part. An edit may change only what the person chose.

- Keep the embedded font. The order is: own font, same font in the document, same font on the computer, then a similar one with a warning.
- Unchanged lines keep their bytes. `checked()` in `crates/pdf/src/reflow.rs` reads the page again and refuses an edit that touched anything else. **Never loosen it to make an edit succeed.**
- After a change, run `cargo test -p ff-pdf` and try random edits: `cargo run -p ff-pdf --example stress crates/pdf/tests/made/writer.pdf 1 100`, for each file in that folder. "bad" must be 0.

## Tests

| What you test | Where | Run |
| --- | --- | --- |
| One function | `mod tests` in the same Rust file | `cargo test -p ff-<crate>` |
| What a crate promises | `crates/<crate>/tests` | the same |
| Editing a page | `crates/pdf/tests/editing.rs` | `cargo test -p ff-pdf --test editing` |
| A defect that was fixed | Beside the related tests, or `crates/pdf/tests/regressions.rs` | the same |
| Logic of the page | `apps/desktop/tests` | `cd apps/desktop && pnpm test` |
| A complete workflow | `tests/ui/run.mjs` | `node tests/ui/run.mjs <name>` |

- Every change in behaviour comes with a test. A fix comes with a test that fails without it.
- Name a test as a sentence about the behaviour: `a_deleted_picture_leaves_the_file`.
- Check results with a second, independent reader where possible, such as PDFium, qpdf or pdftotext.
- Test files are made up: generated in the test, by `tests/fixtures/make.py`, or synthetic in `crates/pdf/tests/made`. **Never use a real person's document.**
- Workflow tests start the built programs. Run `cargo all` and `pnpm build` first, or you test old code.
- Never weaken, skip or delete a test to make it pass. If the test itself is wrong, say why in the commit.

### Before every commit

```sh
cargo fmt --check
cargo check-all                                      # lints, warnings are errors
scripts/test.sh                                      # builds, then every Rust and page test
(cd apps/desktop && pnpm format:check && pnpm build)
node tests/ui/run.mjs                                # after a change to the page or an operation
node scripts/notices.mjs --check                     # after a change to dependencies
node scripts/rules.mjs                               # the rules in this file that a program can check
```

Report what you ran and what happened. If something failed or was not run, say so. Passing on Linux says nothing about macOS or Windows; only the **ci** and **release** workflows do.

## Commits

- One purpose for each commit, and every commit builds and passes.
- **Subject:** a plain sentence that starts with a verb and says what gets better, at most 72 characters, no full stop, and no prefix such as `feat:`. Good: `Read very dense pages faster`.
- **Body**, when the reason is not obvious: why, and what a reader should know. Wrap at 80 characters.
- **No trace of tools.** No `Co-Authored-By`, session links, "Generated with" lines, or names of AI models or assistants in commits, code, comments, documents or pull requests. This is the owner's decision and comes before a tool's defaults. The commit check removes such lines.
- Commit as the person you work for, with their own Git name and e-mail address. Do not set the author to a tool, and never publish an e-mail address they keep private.
- Never commit personal files, keys, certificates, passwords or build results.
- Do not rewrite or force-push shared history unless the owner asks for it.
- A push cancels checks that are still running on the same branch. Collect commits and push once, because a cancelled run saves nothing for the next one. A new trial build of the installers replaces the old one, but a build for a draft always finishes. `[skip ci]` is only for documents.

Use a branch and a pull request unless the owner asked for a direct push. Fill in the pull request template.

## Documents to keep true

| When you change | Update |
| --- | --- |
| Something people see or use | `CHANGELOG.md`, `docs/help.md`, and the README if it is a main feature |
| What is supported, or a gap | `docs/limitations-reference.md` in full, and `docs/limitations.md` and `docs/formats.md` in plain words |
| A limit | `docs/limits-reference.md` with its source, and `docs/limits.md` in plain words |
| Structure or an engine | `docs/architecture.md` and the table above |
| Protection, permissions or parsing | `SECURITY.md` |
| Speed or memory | `docs/performance.md` and `docs/benchmarks.md`, with numbers you measured |
| Working notes, progress and release evidence | `.private/`, which Git ignores. Never `docs` or a commit. A gap that people notice also goes in `docs/limitations.md` |

Keep two kinds of readers apart. Everyday pages explain what a person sees and does, without code, file paths or developer terms. Technical details go to the technical pages. `docs/.vitepress/audience.mjs` lists both, and the site build checks the words.

Write short sentences in plain English. Mark partial things as partial. Never write a number, a test result or a supported system that you have not seen.

## Versions

1. Set the same version in `Cargo.toml` and `apps/desktop/package.json`. Update `CHANGELOG.md` and the links in `docs/release-notes.md`.
2. Use a trial run of **release** (`draft` and `publish` off) for pre-freeze or branch packaging checks. On a frozen release commit on `main`, a single run with **draft** turned on already builds, installs, signs and tests every installer (including Intel Mac) and leaves the release private only if every platform passes — no duplicate Intel trial on the identical frozen commit is needed.
3. **Only the owner decides to publish**, by asking for a run on `main` with only **publish** turned on for that version and the five values from the summary of the accepted draft run. That run builds nothing. The script `publish` makes the accepted draft public only when all tests passed on the same commit, `main` still stands there and every file is the one that was accepted. Never turn it on without being asked for that version. Never push a version tag: a version whose tag exists already is refused.
   Push nothing to `main` until the version is public. If `main` moved, the draft can't be published this way. Make a new one for the new commit.
4. Never replace the files of a published version. Fix the problem and publish a new one.
5. Installer names stay the same in every version, because the download links in the README depend on them.

## Ask the owner first

Publishing a version, spending money, creating accounts, certificates and signing, changing the licence, adding anything that uses the network, and changing a rule in `docs/specification-notes.md`.
