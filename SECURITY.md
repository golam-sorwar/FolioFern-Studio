# Security policy

## Report a vulnerability

[Send a private vulnerability report to the maintainer](https://github.com/golam-sorwar/QuireHut/security/advisories/new). Sign in to GitHub and select **Report a vulnerability**. Avoid public issues, discussions and pull requests for suspected security problems.

Include the affected version, operating system, expected behaviour, observed impact and the shortest steps to reproduce it. Use fabricated examples. Remove personal details, credentials, private paths and document content from logs and screenshots.

If you accidentally exposed a credential, revoke or rotate it immediately. Never include the credential in your report.

## Opening files from the desktop in the next release

The desktop accepts native paths and local file URLs. It rejects URLs with remote hosts and never downloads a document. Only file URLs are decoded. The broker still gives the page handles and sends documents to a worker for reading.

For an icon containing an opaque RGB PNG, the worker requires one matching size and checks the entry boundaries and picture dimensions before reading pixels.

## JSON Studio

File handles travel through the broker. The worker bounds UTF-8 reads and rejects XML document types and external entities. The editor treats text as data. Schema references are refused and generated code and SQL are never run. Copy and save are explicit and can include secrets. CSV export prefixes potential spreadsheet formulas with an apostrophe. Review exported data before opening it elsewhere.

## Developer Tools

The desktop masks recognised values in ordinary log and environment reports even during a local reveal. The HAR export uses the full masked recording across filters and pages. Masking can miss private fields. JWT claims are unverified, and exporting them can expose personal information. A Wi-Fi code or its exported text can disclose the password.

Log sections are read through broker handles. The broker checks source identity before and after each read. Changed files must be reopened. Text conversion rejects malformed input and unrepresentable characters. Label PDFs are staged and reopened before publication. Cancelling an active export discards its staging file.

Code images are read in the isolated worker. The reader checks the file size, image type and dimensions before decoding. A decoded link stays inactive. HTML previews use a sandboxed frame with remote content blocked. Replacement previews run in the same time-limited worker as regular expression searches.

## Supported versions

Security fixes target the [latest stable release](https://github.com/golam-sorwar/QuireHut/releases/latest). Older versions have no guaranteed backports. Reports affecting the development branch are welcome. If you use 0.4.0, update before relying on redaction.

## What happens next

The maintainer reviews the private report, may ask for more detail and coordinates a fix and disclosure with the reporter. Please keep details private while a fix is prepared. Fixes and advisories can be followed through [releases](https://github.com/golam-sorwar/QuireHut/releases) and [security advisories](https://github.com/golam-sorwar/QuireHut/security/advisories).

[Security model and platform limits](docs/security.md) · [Privacy and local storage](docs/privacy.md) · [Verify a download](docs/start.md#check-the-download)

## Release automation

Publication requires an explicit owner dispatch on the current main commit. The controller checks the draft identity and signed updater payloads independently. The final publication job checks the release again before making it public. Failure recovery reads GitHub metadata and logs from the trusted workflow without running proposed code or retrying publication. A designated merge requires clean checks and any reviews required by the repository rules. Keep the metadata PR credential separate from the signing keys and limit it to this repository.
