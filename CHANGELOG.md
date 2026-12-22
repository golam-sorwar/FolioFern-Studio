# Changelog

## Unreleased

**Editing PDFs**

- A paragraph is typed where it stands, drawn by the same engine that saves it. Opening and closing it changes no byte
- Text keeps its lines unless you ask it to wrap. It can also be widened, tightened, made smaller, or its long words split
- Before a missing letter is written in another font, you see the replacement and decide. Fonts can be added from files
- Columns can be edited as one text. Arabic, Hebrew and other right-to-left text can be changed in place
- Text in a scan, and letters drawn as shapes, can be turned into real text. The old letters are taken out of the picture
- Find and replace shows every match, lets you choose, and says why one was skipped
- Align, distribute, snap, guides, groups, locks, exact positions, picture cropping, masks and gradients
- Unsaved changes return after a crash, and the original can be compared at any time

**Recognising text**

- The installers contain the recognition engine and English. 128 languages and 37 writing systems can be added from files, checked and tried without a connection
- Scans below typed text are read, and recognised words can be found in every script
- Uncertain words can be checked before saving. Results can also be JSON, Markdown, a web page or Word

**Many files and requirements**

- Prepare for upload: written requirements, checked one by one on the saved file
- Typed requests such as “extract pages 5-12”, shown as steps before anything runs
- Batch preview, neutral names, exceptions for single files and one ZIP file
- Command line: folders, `--recursive`, `--zip`, `prepare`, `recognise` and `languages`
- Large tasks wait until enough memory is free
- Fixed limits on files, pages and cells were removed. The remaining ones are listed in [docs/limits.md](docs/limits.md)

**Fixed**

- A full disk is named when a ZIP file can't be finished

## 0.1.0

First public version.

- PDF reading, search, facing pages, full screen, printing and bookmarks
- Rewriting of original paragraphs with their own fonts, arranging of text, pictures and shapes, new content, comments, forms, form data exchange and verified redaction
- Page organisation, splitting, merging, imposition, stamps, compression, repair, protection, certificate signatures, comparison and PDF/A
- Picture resizing, exact size limits, cropping, colour, shapes, text, hiding, background removal and page scanning
- Conversion between PDF, Office, web, text and picture formats, with offline text recognition
- Batches, recipes, folder rules and a command line
