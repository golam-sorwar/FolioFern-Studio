# Developer tools and contributions {#contribute-to-quirehut}

## Use Developer Tools

Open [Developer Tools](developer-tools.md) to find the same eight sections as in the desktop app. Start with [JSON Studio](developer-tools.md#json-studio) to explore data and generate models, [compare settings and logs](developer-tools.md#logs-env-compare) or [inspect browser traffic](developer-tools.md#har-jwt-inspector).

To [test emails locally](developer-tools.md#test-emails-locally), start **Email Sandbox** and keep QuireHut running. The [command line](cli.md#inspect-local-test-email) can connect to that sandbox or start a separate temporary one without the desktop app.

## Explore the source

Browse the [repository](https://github.com/golam-sorwar/QuireHut), [licence](https://github.com/golam-sorwar/QuireHut/blob/main/LICENSE) and [security policy](https://github.com/golam-sorwar/QuireHut/blob/main/SECURITY.md). [Report a bug or suggest a feature](https://github.com/golam-sorwar/QuireHut/issues/new/choose) with your version and a made-up example.

QuireHut uses Rust for its engines, Tauri for desktop integration and Vue for the interface. Read the [architecture overview](architecture.md) to trace a file from the window to the worker.

## Choose a first contribution

Try a guide with a made-up file, reproduce an [open issue](https://github.com/golam-sorwar/QuireHut/issues) or improve an error message. Discuss large changes before starting. Use [private reporting](https://github.com/golam-sorwar/QuireHut/security/advisories/new) for security issues.

## Run locally

Install the [platform prerequisites](https://github.com/golam-sorwar/QuireHut/blob/main/CONTRIBUTING.md#set-up). Fork the repository, then replace YOUR-LOGIN with your GitHub username.

```sh
git clone https://github.com/YOUR-LOGIN/QuireHut.git
cd QuireHut
git switch -c improve-guide
node scripts/setup.mjs
pnpm --dir apps/desktop install --frozen-lockfile
scripts/dev.sh
```

On Windows use `scripts\dev.cmd`. For documentation-only changes, you can skip the desktop setup and use the site commands below.

## Preview the documentation

From the repository root, use Node.js and npm to build the guides separately from the desktop app.

```sh
cd docs
npm ci --ignore-scripts
npm run build
npm run preview
```

Follow the printed local URL. Run `npm run dev` for live editing. Keep screenshots synthetic and check both themes at a narrow width. Commit the Markdown and relevant source files. Generated output stays local.

## Test and submit

Add a regression test for changes in behaviour. Use `scripts/test.sh` or `scripts\test.cmd` for the application suite. Include the steps you tried, expected and actual results, operating system and anything unverified in your pull request. Open it from your fork against **main**. Only the maintainer can push directly.

### GitHub checks

Every pull request needs **CI result**. Website changes under `docs/`, the Pages and website workflows, and edits limited to the README or changelog run the website build and link checks without starting desktop runners. Application changes run preflight checks followed by the Linux, Windows and macOS jobs. A pull request that changes the site and the application runs both.

Merging does not repeat the desktop suite. Pages builds and deploys site changes from `main`. For a direct push or release candidate, use **Actions → ci → Run workflow** on `main` to run both suites. Automated publication requires that full run on the exact release commit.

[Contribution rules](https://github.com/golam-sorwar/QuireHut/blob/main/CONTRIBUTING.md) · [Code of conduct](https://github.com/golam-sorwar/QuireHut/blob/main/CODE_OF_CONDUCT.md) · [Engineering constraints](https://github.com/golam-sorwar/QuireHut/blob/main/docs/specification-notes.md) · [Release process](https://github.com/golam-sorwar/QuireHut/blob/main/docs/signing.md)
