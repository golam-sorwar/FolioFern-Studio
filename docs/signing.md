# Signing the installers

This page is for maintainers preparing releases. If you are downloading QuireHut and see a warning from your computer, read the [download safety guide](download-safety.md) instead.

Operating system publisher checks are separate from Tauri updater signatures.

## Prepare and Publish Release

On `main`, check the version in the manifests, changelog and release notes. Complete the acceptance checklist or record the outstanding manual risks before authorising publication. In **Actions → Prepare and Publish Release → Run workflow**, select `main` and enter the version without a leading `v`. Leave publication off for a verified private draft. Select publication only to authorise making that exact version public after verification.

The workflow checks the owner and frozen commit, reuses matching production CI or runs it, and requests one private draft including Intel Mac. It checks all installer jobs, files, release notes, checksums and signed update entries. It can recover a confirmed infrastructure interruption before a draft write. With authorisation it promotes the verified draft without rebuilding and downloads the public files again. A later owner dispatch can promote an existing verified private draft while the original artifacts are available. If a promotion was attempted, inspect its outcome before using the manual procedure. Publication is never retried automatically.

The installer checks on disposable runners use checksum-pinned earlier releases. They open synthetic documents in 1.0.0, install the candidate and check the settings and file history again. They also check the candidate with a separate legacy profile. These checks do not establish that a live update works on every user device.

Before the first automated release, set up the download metadata PR once.

1. In **Settings → Environments**, create `release-metadata`. Under **Deployment branches and tags**, select **Selected branches and tags** and allow only the branch `main`.
2. Create a fine-grained personal access token for the repository owner. Limit access to QuireHut. Grant **Actions** read access and **Contents** and **Pull requests** read and write access. Keep the existing review rules. When code-owner review is required, a second eligible code owner must review the PR. Its author cannot approve it.
3. Save the token as the environment secret `RELEASE_PR_TOKEN` in `release-metadata`. Keep it out of repository and organisation secrets. The website job needs this credential to open the PR under the owner’s identity.

Publication and the website have separate results in the report. Without the token, the website step stops before writing a branch. The metadata PR changes the README sizes and the download index, follows the normal checks and independent approval rules and waits for Pages. After a timeout, use **Re-run failed jobs** on the original release run. If the metadata PR is already merged and its commit is still at the tip of `main`, the website job verifies the files and Pages without writing anything. A later unrelated commit stops this check.

## Trial builds and releases

In **Actions → release → Run workflow**, leave all options off for a trial on Linux, Windows and Apple silicon. Select **Include Intel Mac in a trial** to test all four targets on a branch or before freezing `main`. On a frozen release commit on `main`, a single run with **Create a private draft only** checked builds, signs, and runs every installer test on all four targets (including Intel Mac) and creates the private draft only if every platform passes — so a separate Intel trial on the identical frozen commit is unnecessary.

To publish, never turn on the draft option and the promotion option in the same run. After reviewing and accepting the private draft, open **Actions → release → Run workflow** on **main**, check **Promote an accepted draft run without rebuilding**, and enter all five values printed in the draft run summary: `promote_run_id`, `promote_run_attempt`, `promote_sha`, `promote_draft_id`, and `promote_manifest_sha256`. Promotion never rebuilds, re-signs, creates a draft, or replaces files. It downloads the exact `installer-*` artifacts from that draft run within the 7-day retention window, verifies the updater signatures, reconstructs `latest.json` and `SHA256SUMS.txt`, asserts the digest matches `promote_manifest_sha256`, and promotes the draft only if `main` has not moved, the version tag does not exist yet and all required jobs passed. It compares the checksum of every file in the draft just before and just after publishing. A draft run and a promotion never write to a release at the same time.

Use a new version with matching release notes. Before promoting, open **Actions → ci → Run workflow**, select `main` and start the full suite. Publication requires a successful manual run on the exact release commit, including every platform job. If `main` changes, review the stale private draft and resolve it before creating a new draft on a freshly verified commit. Existing releases are never overwritten. The workflow rejects an already published version before building or promoting. If CI is still running, promotion waits up to 30 minutes and checks that `main` has not moved before making the draft public. If the wait expires, re-run the failed publish job once CI passes. The draft stays private until all checks pass.

The Mac release jobs use installed tools when available and build missing NASM or pkgconf from checksum-verified sources in the runner’s temporary directory. They require no Homebrew installation.

The workflow saves the pinned engines separately before compiling the app. A trial with Intel enabled on `main` can prepare caches for a release. The cache keys separate the platforms. A change to an engine or its build script can require another build.

## Tauri updater signatures

Updater verification is free and independent of operating system certificates. The release workflow reads the existing Actions secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Only the public key belongs in `tauri.conf.json`.

Before drafting a release, add a `## New in X.Y.Z` section to `docs/release-notes.md` matching the desktop package version. The workflow signs and verifies both Mac archives, the Windows setup executable, AppImage and Debian package. `scripts/updates.mjs` builds `latest.json` from these assets and their signatures. Check the draft contains the manifest and all five matching packages before you promote the draft. Promotion creates the `vX.Y.Z` tag.

After publishing a release, refresh `docs/.vitepress/release-assets.json` with `node scripts/release-meta.mjs --dir <folder> --version X.Y.Z --published YYYY-MM-DD` (or `--gh-json <file>`) so download sizes and dates on the website match the published files without runtime API calls. Update the version and approximate sizes in the README download table at the same time.

## macOS

Apple charges a yearly fee for the [Apple Developer Program](https://developer.apple.com/programs/). A free Apple account can't do this.

1. Join the Apple Developer Program.
2. In *Certificates, Identifiers & Profiles*, create a **Developer ID Application** certificate and open it on a Mac.
3. In *Keychain Access*, export it with its private key as a `.p12` file with a password.
4. At [account.apple.com](https://account.apple.com), create an app-specific password.
5. On GitHub, open **Settings → Secrets and variables → Actions** and add:

| Secret | Value |
| --- | --- |
| `APPLE_CERTIFICATE` | The result of `base64 -i certificate.p12` |
| `APPLE_CERTIFICATE_PASSWORD` | The password of the `.p12` file |
| `APPLE_ID` | The e-mail address of the Apple account |
| `APPLE_PASSWORD` | The app-specific password, not the normal one |
| `APPLE_TEAM_ID` | The Team ID under *Membership details* |

The next version is then signed, sent to Apple for checking, and tested with the same check a Mac makes before opening a download. Nothing else has to change. If a secret is missing, the build stops and says so.

## Windows

| Way | Cost | Note |
| --- | --- | --- |
| [SignPath Foundation](https://signpath.org/) | Free for open-source projects it accepts | Windows shows *SignPath Foundation* as the publisher. The owner applies, uses two-step sign-in and approves each version |
| [Azure or a certificate seller](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options) | Paid | Windows shows the owner's name |

The build is not connected to either yet. That is done once one is chosen. A new signature can still show the warning until enough people have used it.

## Rules

- Never put a certificate, key or password in the repository, an issue or a chat. GitHub's secrets are the only place for them.
- Keep a copy of the `.p12` file somewhere safe. Revoke the certificate at Apple if it is ever lost.
