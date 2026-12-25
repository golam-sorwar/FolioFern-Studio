# Specification notes

The owner's implementation brief 1.0 is the master specification. This page keeps the rules that must hold in every change.

## Never

- Accounts, activation, quotas, adverts, telemetry or remote calls except for GitHub release checks and downloads the user requests or enables.
- Changing an original, unless the person chose Replace after a clear warning. Signed originals are never replaced. Redacted, protected and repaired results are always new files.
- Silently flattening, dropping pages, lowering resolution, substituting fonts, removing transparency or discarding animation.
- Adding the author's name, the application's name, a logo, a hidden identifier or the system user name to any output, including metadata, sidecars, archives, reports and print titles. The default comment author is "Reviewer".
- Removing matching names that were already in a person's document.
- Passwords or document text in logs, recipes, command lines or the environment.
- Claims of universal compatibility, or performance numbers that were not measured.

## Always

- Work offline. Parse files in restricted worker processes.
- Save through a private file that is read back, then moved into place.
- Keep the source stem in names: `photo-600x600.jpg`, `invoice (2).pdf`. New documents are `Untitled.pdf`.
- Say what a conversion could not keep. Mark partial support as partial.
- Show the personal credit “© Golam Sorwar” linking to https://golamsorwar.com/ only in the sidebar footer. Preserve required legal notices. Never put personal or application branding in user output.

## Needs the owner's approval

Publishing a version, buying or using signing certificates, registering accounts, changing the Apache-2.0 licence, and changing a requirement above.

## Performance targets

Home within 2 s warm and 200 MiB; idle processor use below 1%; first page within 1.5 s; a 12 MP photo to 1920 px within 3 s; normal work below 512 MiB; cancellation acknowledged within 150 ms and finished within 2 s; no growth after 30 openings. Measured values are in [performance.md](performance.md).
