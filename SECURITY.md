# Security policy

## Reporting

Please report security problems privately through the repository's private vulnerability reporting page, not in a public issue. Use a synthetic file. Never send a real document.

## What the application protects against

| Risk | Measure |
| --- | --- |
| A malicious PDF, image or Office file | Files are parsed in separate worker processes with no network and with memory and time limits. A crash ends the worker, not the application. |
| Scripts in documents | PDF scripts, launch actions, Office macros, linked files and XML external entities are never run or loaded. |
| A compromised page | The page has a strict content policy and can only send typed commands. It holds random handles, never file paths, and has no file, shell or network permission. |
| Damage to originals | Results are written beside the destination, read back, compared and then moved into place. An input that changed since it was opened stops the save. Signed originals are never replaced. |
| Active content in Markdown | Documents are read in the worker. The preview is built from the tree, element by element; written HTML passes a list of allowed elements twice, in the worker and in the page. Scripts, frames, styles from the document and addresses on the internet are never used. |
| Files beside a Markdown document | Pictures and linked documents are read only from files and folders a person allowed. A screenshot is written to `assets` beside the document only after a question, and never over another file. |
| Screen, microphone and computer sound | Used only after a button press; the system asks what to share (on Linux the app lets WebKit pass the request to it). Nothing is sent anywhere. |
| Leaked secrets | Passwords reach workers through a pipe. They are never logged, saved, put in recipes or placed on a command line. |
| Weak redaction | Redacted pages are rebuilt as pictures, and the result is searched for the removed text before it is offered. |

## Differences between systems

- **Linux:** workers cannot open network sockets (seccomp), cannot gain privileges, and have an address space limit.
- **macOS:** workers start under a sandbox profile that denies networking. This has not yet been verified on a Mac.
- **Windows:** workers have a memory limit through a job object. **Their network access is not blocked by the system**, only unused by the code. An AppContainer is the planned remedy. This has not yet been verified on Windows.

Because isolation is not verified on every system, importing from a web address is deliberately not offered.

LibreOffice, Tesseract and veraPDF run only from fixed install locations, inside the worker's limits, with a clean environment and a private folder.

## Accepted risks

- RSA signing uses a pure Rust implementation. Timing attacks on it need precise local measurement, and keys are used only on this computer for a moment. See `docs/architecture.md`.
- `ttf-parser`, `rustybuzz`, `paste` and the `zbus` family are marked unmaintained in the RustSec database. No known vulnerability applies to the locked versions as of 22 December 2026.
