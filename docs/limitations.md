# QuireHut limits

## Not built

| Requirement | Why | Next step |
| --- | --- | --- |
| Written answers and summaries (C03) | Models small enough for an ordinary computer invent facts | Passages and key sentences are quoted from the document with their pages |
| Scanning on Windows, and photographing with a camera (C01) | Needs WIA, which exists only on Windows | Build and test there. Phone photos and scanner files work today |
| Camera RAW files (I01) | The available decoders have a licence that doesn't fit this project | Develop the photo in another program first |
| Import from a web address (C02) | Left out on purpose: the application makes no connection of its own | Save the page in a browser, then open it here |
| Signing with a system keychain (S02) | macOS and Windows only | A .p12 or .pfx file works |

## Media and background jobs

Clips can be joined one after the other, but there is no timeline with several layers. Subtitles can be moved, added and drawn, but their words are not edited here.

**A person can't be cut out of an ordinary room in a video.** The background model for pictures was tried on made-up frames: it took about two seconds for each, and its outline changed by up to 17 % of the figure from one frame to the next. Replacing an evenly lit green or blue wall works.

Pausing the queue holds pending items. An active encode can continue. Interrupted jobs cannot be resumed from an arbitrary frame after restarting.

## Works with gaps

| Area | Gap |
| --- | --- |
| Editing original text | Columns can be edited as one text, but only a single paragraph can go on the next page: the last one on its page, outside frames and tables, onto one page, and only where that page has room. A link can’t move there with its words. A table is edited cell by cell. Split words keep a real hyphen after saving. Vertical writing can't be edited, and other unusual text says why |
| Compressing a PDF | Inks with their own names, pictures with see-through colours, and pictures inside comments, stamps and patterns stay exact. Unused letters are taken out of TrueType and CFF fonts, not out of Type 1 fonts or fonts of form fields. The sizes shown before compressing are estimates. Tried with made-up documents |
| Text in scans | Rebuilt text uses the closest of three bundled font families, not the scan's own letters. Turned text and text over a photograph are refused. A scan stored as JPEG is saved once more, at high quality |
| Letters missing from a font | The same font is looked for in the document and then on this computer, if its licence allows embedding. Otherwise you see a similar one and decide. A PDF often holds only the letters it uses, so this can't be avoided without the original font |
| Arranging a page | PDF has no groups, locks or guides, so they last while the document is open. Opacity applies to pictures and shapes. Things inside a clipped area can't leave it |
| Forms | Existing radio groups can be filled, not changed. No XFA. Scripts in a form never run; sums and checks are stored as data |
| Redaction | Redacted pages become pictures. Words can be recognised again in the finished pictures, so nothing hidden returns |
| Accessibility | A reading structure is made from the layout, so check it before relying on it |
| Printing | Letters stay letters on Linux and macOS. Windows, and the system dialog, print pages as pictures. Trays, paper and state are what the system says about a printer. Margins are only known where its description may be read, and nothing is known on Windows. Printing to the very edge needs a printer that names such paper |
| Office to PDF, built in | Lines can break in other places than in Office. Charts become an empty frame, equations plain text, and tracked changes are shown as accepted. Embedded objects, Windows drawings (EMF, WMF), shadows and some fills are left out. RTF and OpenDocument lose drawings, and RTF shows a table inside a table as text. Every result names what it lost |
| Web pages to PDF | Free positions, background pictures and drawings are left out. Boxes beside each other are kept in simple cases |
| Markdown Studio | Documents up to 32 MB. The preview can't be written in. Diagrams are shown as their source. Beyond 3,000 lines the text field holds only the lines around the visible ones, so the spelling check and screen readers know those only. Very long tables are drawn in stretches with columns of equal width. Undo is given up beyond 24 MB of changes. Files are checked for outside changes every two seconds while they are open. Opening .md files with QuireHut by default is not set up by the installer; they can be opened from the application, dropped on it, or handed to it. A document can't be renamed or attached files copied from inside the application, except for pictures |
| Markdown to PDF | Diagrams, charts and maps are shown as their source and named. Formulas cover letters, fractions, roots, limits, brackets, accents, matrices, cases and aligned lines, but no macros, colours or script letters; one that isn't understood is shown as its source with its line. Sources come from BibTeX and CSL JSON files in two styles, author and year or numbers; style files (.csl) aren't read. Containers with `:::`, notes written inline as `^[…]` and names of emoji such as `:smile:` stay as written. Links to other files on the computer become plain text |
| PDF to Office | Spacing differs in the version for writing on. The version that looks the same keeps every line where it was, so its text doesn't reflow. Results were opened in LibreOffice, not in Microsoft Office |
| Tables from a PDF | Columns can be moved, rows can't. Doubtful cells and totals are named, never corrected. Bank statements were tried with seven made-up layouts, not with every bank's; headings in other languages than the common European ones and Bengali are not recognised |
| Scanners | Tried with a simulated scanner only. Scanners in the network are not searched for. A missing side is noticed by counting, not by reading page numbers. An open book is cut in the middle, and its curve stays. A white card or receipt on a white lid is not found by itself and has to be marked |
| Cleaning scans | Pages turn upright only when their letters are clear. Lines are levelled up to about 8 degrees. Punch holes disappear when at least two dark ones lie in a row |
| Photoshop files | The finished picture is read, not single layers |
| Signatures | Trust, revocation lists and time stamps are judged from files you add, never through the internet. Without them the answer is “unknown”. OCSP answers aren't read |
| Translation | Small models, added by you. Numbers, references and lost text are checked, wrong words are not. Not fit for contracts or medicine without a person who reads both languages. The page layout is not rebuilt |
| Enlarging with a model | Fine detail is made up, and it is slow without a graphics card. Every result says so |
| Prepare for upload | Checks files on this computer only and can't promise acceptance. Page corners can't be corrected there. Recognised words need a person's check |
| Text recognition | 60 languages are included; others are added from files. Results were measured on generated pages only. Shaded Arabic and Persian, small Korean and Thai lose text. No handwriting. A word the engine misses entirely can't be added while checking. See [recognition](recognition.md) |
| Video and sound | HEVC videos, such as those of recent phones, can only be copied, or have their sound taken out, until the patents on HEVC are decided. Writing HEVC needs macOS, or a graphics card on Windows. HDR is kept as AV1; drawing on an HDR video needs ordinary colours. Joining clips with Original writes the sound again. A damaged MP4 whose description of the tracks is missing can't be repaired. A new speed moves sound by up to 25 ms. The encoders of macOS and Windows were not tried with the newer tools. See [formats](formats.md) |
| Folder rules | Run only while the application is open, and don't check requirements |
| Language | English only |

## Not verified

- **Network block on Windows:** Linux and macOS refuse connections to the process that opens documents. Windows has no such block yet; building one needs a Windows computer to test it. That process contains no code for networking, and every build checks this.
- **macOS and Windows:** the published 0.2.0 packages passed automated installation, conversion and PDF opening checks. The rebranded packages need separate verification. Nobody has used the application there by hand.
- **Installers** are not signed or notarised, so both systems ask for confirmation at the first start.
- **Screen readers:** names, roles and keyboard order are tested automatically. VoiceOver and NVDA have not been used.
- **Printing** on a real printer.
- **Memory at rest** is 211 MiB on Linux, slightly above the 200 MiB target.
- **Performance** on the reference Mac and Windows laptop.
