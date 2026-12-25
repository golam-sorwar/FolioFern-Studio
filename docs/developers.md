# Contribute to QuireHut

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

Follow the printed local URL including `/QuireHut/`. Run `npm run dev` for live editing. Keep screenshots synthetic and check both themes at a narrow width. Commit the Markdown and relevant source files. Generated output stays local.

## Test and submit

Add a regression test for changes in behaviour. Use `scripts/test.sh` or `scripts\test.cmd` for the application suite. Include the steps you tried, expected and actual results, operating system and anything unverified in your pull request. Open it from your fork against **main**. Only the maintainer can push directly.

[Contribution rules](https://github.com/golam-sorwar/QuireHut/blob/main/CONTRIBUTING.md) · [Code of conduct](https://github.com/golam-sorwar/QuireHut/blob/main/CODE_OF_CONDUCT.md) · [Engineering constraints](https://github.com/golam-sorwar/QuireHut/blob/main/docs/specification-notes.md) · [Release process](https://github.com/golam-sorwar/QuireHut/blob/main/docs/signing.md)
