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
