# FolioFern Studio

A desktop application for PDFs and pictures that works entirely on your computer. No account, no uploads, no limits, no tracking.

- **PDFs:** read, search, change existing text and pictures, comment, fill and build forms, redact, organise, compress, protect, sign, compare, archive and print.
- **Pictures:** resize to exact sizes, compress below an exact number of bytes, crop, straighten, adjust, mark up, remove backgrounds, clean up photographed pages, and convert JPG, PNG, WebP, AVIF, TIFF, BMP, GIF, ICO, SVG and HEIC.
- **Documents:** Office files, web pages and Markdown to PDF; PDF to Word, PowerPoint, Excel, CSV, Markdown, HTML and text.
- **Many files at once:** batches, saved recipes, folder rules and a command line.

Your originals are never changed unless you choose Replace.

![Editing original text in a PDF](docs/screenshots/edit-pdf.png)

## Status

This is a development version, not a release. It has been built and tested on Linux only. **macOS and Windows have not been run yet.** See [progress](docs/progress.md), [coverage of every requirement](docs/coverage.md) and [known limits](docs/limitations.md).

## Run it

[CONTRIBUTING.md](CONTRIBUTING.md) lists what to install. Then:

```sh
node scripts/setup.mjs                 # PDF engine and background model, checked against pinned hashes
cd apps/desktop && pnpm install && cd ../..
scripts/dev.sh                         # Windows: scripts\dev.cmd
scripts/test.sh                        # Windows: scripts\test.cmd
```

Office conversion needs LibreOffice and text recognition needs Tesseract. Everything else is built in.

## Command line

```sh
foliofern resize --width 600 --height 600 --mode cover photo.jpg -o out
foliofern compress --max 200KB scan.pdf -o out
foliofern run --recipe recipe.json *.jpg -o out --dry-run
```

`foliofern help` lists every command. Results can be printed as JSON, and passwords are asked for, never taken as arguments.

## Documentation

| For | Read |
| --- | --- |
| Using the application | [Help](docs/help.md), [supported formats](docs/formats.md), [limits](docs/limitations.md) |
| Working on it | [Architecture](docs/architecture.md), [contributing](CONTRIBUTING.md), [rules](docs/specification-notes.md) |
| Checking it | [Progress](docs/progress.md), [coverage](docs/coverage.md), [performance](docs/performance.md), [security](SECURITY.md) |

## Licence

© 2026 Golam Sorwar. Proposed under [Apache-2.0](LICENSE), subject to the owner's approval before publication. Third-party components are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and `sbom.cdx.json`.
