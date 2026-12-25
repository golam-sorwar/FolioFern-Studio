# Security model

[Report a suspected vulnerability privately](https://github.com/golam-sorwar/QuireHut/security/advisories/new). For storage choices and update preferences, see [Privacy](privacy.md).

These safeguards describe the development branch. They depend on the platform and cannot guarantee safe handling of every file. Work on a copy and verify sensitive results independently.

## What the application protects against

| Risk | Measure |
| --- | --- |
| Folder mirroring | The preview checks source readability. Copies run before deletions. A file returning on the source side blocks removal of its counterpart. Cleanup on same-plan resume checks a private receipt, file identity and matching bytes before removing a partial copy. |
| Screen captures | New captures use the private working folder when recovery is off. Previously retained captures remain local until discarded. The macOS screenshot picker stages files inside the working folder. A second instance checks the recording owner’s workspace lock before allowing recovery or removal. |
| Sharing a traffic recording | The HAR preview hides sensitive headers, query fields, webhook and reset links, credentials under unexpected names and bodies by default. Copy and Save mask them even after a reveal. Paths, unusual custom fields and ordinary data may still identify someone. |
| Unrelated attachments | A Markdown bundle uses parsed references among permitted files. A plain mention of a filename grants no access. |
| Reusing a saved result | The queue records the file identity at save time. The broker checks that identity before opening the result as an input. An existing file skipped during saving cannot become an input through that result. |
| Replacing a copy | The desktop checks the reviewed destination before it starts a replacement and checks its contents again before committing. Retrying or restarting a transfer does not renew approval. A progress file cannot be a payload name. |
| Interrupted writes | The command line uses private staging receipts for cleanup. A path in the progress list alone cannot authorise deletion. AppImage updates check the signed bytes, executable and filesystem extent, then read back the staged file before renaming it on the same volume. |
| Interrupted Mac terminal upgrade | The installer stages and verifies the bundle on the destination volume. It checks the previous directory identity before swapping the two bundles atomically. First installation refuses an occupied destination. |
| Table recovery | Local recovery can include pasted rows and transform parameters. The page checks for likely credentials in headers, rows, formulas, steps and decision notes. This check is incomplete. Disable recovery before working with sensitive data. The broker rejects missing or password-protected source handles for transform drafts. |
| A modified update | The desktop app accepts versioned packages from the QuireHut GitHub release path. Tauri verifies the signature and signed version against the bundled public key. Update checks and downloads require a user request or opt-in. GitHub receives normal request metadata, including the IP address. Documents and settings stay local. |
| A malicious PDF, image or Office file | Worker processes handle document parsing. Resource and network restrictions vary by platform as described below. |
| Scripts in documents | PDF scripts, launch actions, Office macros, linked files and XML external entities are never run or loaded. |
| A compromised page | The page has a strict content policy and can only send typed commands. It holds random handles, never file paths, and has no file, shell or network permission. |
| Damage to originals | Results are written beside the destination, read back, compared and then moved into place. An input that changed since it was opened stops the save. Signed originals are never replaced. |
| Active content in Markdown | Documents are read in the worker. The preview is built from the tree, element by element; written HTML passes a list of allowed elements twice, in the worker and in the page. Scripts, frames, styles from the document and addresses on the internet are never used. |
| Sharing logs and environment settings | [Logs & .env Compare](developer-tools.md#logs-env-compare) masks recognised secrets by default. In the development build, temporary reveal changes only the displayed result. Ordinary copies and saved reports still mask recognised values, including matches from other sections. The reader stops if the file changes between reads. Older builds can include revealed values. Review paths, identifiers and custom fields before sharing. |
| Active content in Developer Tools HTML preview | [HTML Preview](developer-tools.md#design-web-helpers) removes scripts, event handlers, active tags and remote URLs. The sandboxed frame blocks scripts, forms and network requests. |
| Captured test email in Email Sandbox | The SMTP server listens only on loopback, never forwards or delivers messages, and stores raw messages and attachments in a local SQLite file. The local REST API validates one loopback Host, rejects browser origins and fetch metadata and never forwards requests. On Unix the private mailbox directory uses 0700 and the database and journals use 0600. As before, it has no separate token, so local programs that can reach loopback are trusted. Captured HTML is sanitized and shown in a sandboxed frame with scripts and remote images blocked unless embedded images are chosen locally. The frame can run nothing; the page only reads where its links are so they can be copied explicitly. Links never open externally, attachments never open automatically, and no DNS or blacklist lookups leave the computer. Captured passwords and tokens may appear in message content, so ordinary logs omit message contents and users should be careful when sharing captured EML files. |
| Files beside a Markdown document | Pictures and linked documents are read only from files and folders a person allowed. A screenshot is written to `assets` beside the document only after a question, and never over another file. |
| Screen, microphone and computer sound | Used only after a button press; the system asks what to share (on Linux the app lets WebKit pass the request to it). Nothing is sent anywhere. |
| Leaked secrets | Passwords reach workers through a pipe. They are never logged, saved, put in recipes or placed on a command line. |
| Weak redaction | Redacted pages are rebuilt as pictures, and the result is searched for the removed text before it is offered. |
| Hidden text in a PDF | Check reports invisible, white, tiny, clipped, covered and transparent text, and marks text-recognition layers apart. A finding calls for review; it is not a guarantee that every covered or malformed word was found. |

## Differences between systems

- **Linux:** workers cannot open network sockets (seccomp), cannot gain privileges, and have an address space limit. Not run on this macOS host.
- **macOS:** workers deny networking themselves under a sandbox profile, and the parent also starts them under a denying profile. A subprocess test on this Apple silicon Mac confirmed IPv4, IPv6 and UDP network access fail while local files still open.
- **Windows:** workers have a memory limit through a job object. **Their network access is not blocked by the system**, only unused by the code. An AppContainer is the planned remedy. This has not yet been verified on Windows.

Because isolation is not verified on every system, importing from a web address is deliberately not offered.

LibreOffice, Tesseract and veraPDF run only from fixed install locations, inside the worker's limits, with a clean environment and a private folder.

## Accepted risks

- RSA signing uses a pure Rust implementation. Timing attacks on it need precise local measurement, and keys are used only on this computer for a moment. See the [architecture](architecture.md).
- `ttf-parser`, `rustybuzz`, `paste` and the `zbus` family are marked unmaintained in the RustSec database. Review current advisories against the locked versions before each release.
