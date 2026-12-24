# QuireHut limits

This page describes the source code, which is ahead of the 0.4.0 downloads. [What only the next version has](../README.md#in-the-next-version)

## Not built

| Requirement | Why | Next step |
| --- | --- | --- |
| Written answers and summaries (C03) | Models small enough for an ordinary computer invent facts | Passages and key sentences are quoted from the document with their pages |
| Scanning on Windows, and photographing with a camera (C01) | Needs WIA, which exists only on Windows | Build and test there. Phone photos and scanner files work today |
| Camera RAW files (I01) | The available decoders have a licence that doesn't fit this project | Develop the photo in another program first |
| Import from a web address (C02) | Left out on purpose: the application makes no connection of its own | Save the page in a browser, then open it here |
| Signing with a system keychain (S02) | macOS and Windows only | A .p12 or .pfx file works |
| 7z archives | No 7z engine is bundled | Extract it with another program |
| Nearby transfer between a phone and this computer | Needs a network, which stays off until you allow it | Copy with the offline file list |

## Media and background jobs

Clips can be joined one after the other, but there is no timeline with several layers. Subtitles can be moved, added and drawn, but their words are not edited here.

**A person can't be cut out of an ordinary room in a video.** The background model for pictures was tried on made-up frames: it took about two seconds for each, and its outline changed by up to 17 % of the figure from one frame to the next. Replacing an evenly lit green or blue wall works.

Pausing holds a file in progress on Linux and macOS. Windows has no safe way to do that, so the file is finished first. After closing the app or a crash, an unfinished file always starts from its beginning.

Remaining time is told for the present step of a file, not for a whole batch: files differ too much for an honest guess.

A batch is only offered again after a crash when its results go straight into a folder, and it has no password and no pasted or scanned files. A partial hidden file with the ending `.tmp` can stay in that folder.

**Copy files safely** copies contents, the time of the last change and, on Linux and macOS, who may read, write and run the file. Access lists, extended attributes, Mac tags and resource forks, second streams on Windows, empty folders and links are not copied, and moving leaves the empty folders behind.

When moving, an original with such details stays, and the list says why. This looks at extended attributes and POSIX access lists on Linux, extended attributes with tags and resource forks on macOS, and streams on Windows. It is **not** checked for access lists on macOS and Windows, extended attributes of NTFS, or owners. The checks on macOS and Windows were never run. These details count as made by the system or a browser and are lost: `security.selinux`, `security.ima`, `security.evm`, `security.SMACK64`, `user.xdg.origin.url`, `user.xdg.referrer.url`, `user.DOSATTRIB`, everything under `system.` but POSIX access lists, `com.apple.provenance`, `com.apple.lastuseddate#PS`, `com.apple.quarantine`, `com.apple.macl`, `com.apple.TextEncoding`, the download address and date on a Mac, and `Zone.Identifier` on Windows.

On Linux and macOS the folders a copy stands in are also written to the drive before an original goes. Windows is not asked for that. The copy is read back past the memory of the system on Linux and macOS where the drive allows it; on Windows the system may answer from memory. Real USB sticks and SD cards, FAT and exFAT, and unplugging one by hand were not tried: the tests use drives in memory that are removed while files are copied. An interrupted `quirehut-cli copy` can't be continued, and can leave one hidden partial file.

**Automatic** reads the battery on Linux and Windows. On a Mac it only looks at processor and memory. The symbol beside the clock was tried on Linux with a stand-in for the desktop's panel, not on macOS or Windows.

## Works with gaps

| Area | Gap |
| --- | --- |
| Editing original text | Columns can be edited as one text, but only a single paragraph can go on the next page: the last one on its page, outside frames and tables, onto one page, and only where that page has room. A link can’t move there with its words. A table is edited cell by cell. Split words keep a real hyphen after saving. Vertical writing can't be edited, and other unusual text says why |
| Compressing a PDF | Inks with their own names, pictures with see-through colours, and pictures inside comments, stamps and patterns stay exact. Unused letters are taken out of TrueType and CFF fonts, not out of Type 1 fonts or fonts of form fields. The sizes shown before compressing are estimates. Tried with made-up documents |
| Text in scans | Rebuilt text uses the closest of three bundled font families, not the scan's own letters. Turned text and text over a photograph are refused. A scan stored as JPEG is saved once more, at high quality |
| Text of joined scripts | In new PDFs, Thai, Indic and similar syllables read as written with TrueType fonts. With an OpenType font that keeps PostScript outlines, a letter that begins several syllables can be copied as another of them. Points of Arabic and Hebrew letters can be copied beside their letter |
| Letters missing from a font | The same font is looked for in the document and then on this computer, if its licence allows embedding. Otherwise you see a similar one and decide. A PDF often holds only the letters it uses, so this can't be avoided without the original font |
| Arranging a page | PDF has no groups, locks or guides, so they last while the document is open. Opacity applies to pictures and shapes. Things inside a clipped area can't leave it |
| Forms | Existing radio groups can be filled, not changed. No XFA. Scripts in a form never run; sums and checks are stored as data |
| Redaction | Redacted pages become pictures. Words can be recognised again in the finished pictures, so nothing hidden returns |
| Accessibility | For PDFs from elsewhere, a reading structure is made from the layout, so check it before relying on it |
| Printing | Letters stay letters on Linux and macOS. Windows, and the system dialog, print pages as pictures. Trays, paper and state are what the system says about a printer. Margins are only known where its description may be read, and nothing is known on Windows. Printing to the very edge needs a printer that names such paper |
| Office to PDF, built in | Lines can break in other places than in Office. Charts are drawn from the numbers stored in the file, but the automatic scale of an axis can differ, and 3D charts are drawn flat. Surface charts and the newest kinds, such as waterfalls, become an empty frame, equations plain text, and tracked changes are shown as accepted. Embedded objects, Windows drawings (EMF, WMF), shadows and some fills are left out. RTF and OpenDocument lose drawings, and RTF shows a table inside a table as text. Every result names what it lost |
| Web pages to PDF | Free positions, background pictures and drawings are left out. Boxes beside each other are kept in simple cases |
| Markdown Studio | Documents up to 32 MB. The preview can't be written in. Drawings are made for an A4 page and stay light in the dark look. Beyond 3,000 lines the text field holds only the lines around the visible ones, so the spelling check and screen readers know those only. Very long tables are drawn in stretches with columns of equal width. Undo is given up beyond 24 MB of changes. Files are checked for outside changes every two seconds while they are open. Opening .md files with QuireHut by default is not set up by the installer; they can be opened from the application, dropped on it, or handed to it. A document can't be renamed or attached files copied from inside the application, except for pictures |
| Markdown to PDF | Diagrams, charts and maps are drawn from a part of each grammar; [the list](diagrams.md) says which. One with a mistake or a kind that isn't supported, such as D2 or full Vega, is shown as its source and named. No map of the world comes with the app. The reading structure for screen readers comes from the document, but was not tried with a screen reader. A picture without a description has none there either, and the language is only known when the front matter names it with `lang:`. Lists nested deeper than 20 levels go on at the last one. A selection saved as a picture counts its notes, figures and tables from 1, and one longer than a page gives several pictures. A note that only another note mentions follows it, and in a Word document its number stands in the text. A table that stays too wide in the smallest allowed letters is divided. Formulas cover letters, fractions, roots, limits, brackets, accents, matrices, cases and aligned lines, but no macros, colours or script letters; one that isn't understood is shown as its source with its line. Sources come from BibTeX and CSL JSON files in two styles, author and year or numbers; style files (.csl) aren't read. Containers with `:::`, notes written inline as `^[…]` and names of emoji such as `:smile:` stay as written. Links to other files on the computer become plain text. Emoji are drawn in one colour, and one made of several signs, such as a family or a flag, can fall into its parts; Word documents and web pages leave them to the program that opens them |
| Markdown to other formats | A Word document lays its lines out itself, so pages can end elsewhere. Page numbers in its contents appear when the word processor renews the fields, for example with F9. Formulas in it are pictures, and your style file isn't used. Results were opened in LibreOffice, not in Microsoft Word. A web page has no pages, margins, headers or footers. A bundle takes only files you allowed; others are named. Style files may set fonts, colours, distances and borders; everything else, and every address, is left out and named |
| PDF to Office | Spacing differs in the version for writing on. The version that looks the same keeps every line where it was, so its text doesn't reflow. Results were opened in LibreOffice, not in Microsoft Office |
| Tables from a PDF | Parts with a different number of columns are not joined, and that is said. Doubtful cells and totals are named, never corrected. Bank statements were tried with seven made-up layouts, not with every bank's; headings in other languages than the common European ones and Bengali are not recognised |
| Scanners | Tried with a simulated scanner only. Scanners in the network are not searched for. A missing side is noticed by counting, not by reading page numbers. An open book is cut in the middle, and its curve stays. A white card or receipt on a white lid is not found by itself and has to be marked |
| Cleaning scans | Pages turn upright only when their letters are clear. Lines are levelled up to about 8 degrees. Punch holes disappear when at least two dark ones lie in a row |
| Pictures | A result can't be dragged out of the window, because this needs another component; Copy file does the same through the clipboard. HEIC is read, not written. The extra brightness of phone photos for HDR screens, and the movement of a Live Photo, are left out, which is said. AVIF animations are read, not written. An HDR picture is previewed as an ordinary one. Tried with made-up pictures, not with files of a real phone |
| Cutting out a subject | Glass, smoke and hair in front of a busy background are guesses. The colour of a wall is told apart only from other colours: green clothes before a green wall become transparent, and need the brush |
| Photoshop files | The finished picture is read, not single layers |
| Signatures | Trust, revocation lists and time stamps are judged from files you add, never through the internet. Without them the answer is “unknown”. OCSP answers are read only when the file holds them |
| Translation | Small models, added by you. Numbers, references and lost text are checked, wrong words are not. Not fit for contracts or medicine without a person who reads both languages. The page layout is not rebuilt |
| Enlarging with a model | Fine detail is made up, and it is slow without a graphics card. Every result says so |
| Prepare for upload | Checks files on this computer only and can't promise acceptance. Page corners can't be corrected there. Recognised words need a person's check |
| Text recognition | 60 languages are included; others are added from files. Results were measured on generated pages only. Arabic under a shadow, small Korean and Thai lose text. Notes that run up or down a page are read when they stand in narrow strips. No handwriting. See [recognition](recognition.md) |
| Video and sound | HEVC videos, such as those of recent phones, can only be copied, or have their sound taken out, until the patents on HEVC are decided. Writing HEVC needs macOS, or a graphics card on Windows. HDR is kept as AV1; drawing on an HDR video needs ordinary colours. Joining clips with Original writes the sound again. A damaged MP4 whose description of the tracks is missing can't be repaired. A new speed moves sound by up to 25 ms. The encoders of macOS and Windows were not tried with the newer tools. See [formats](formats.md) |
| Folder rules | Run only while the application is open, and don't check requirements |
| Language | English only |
| Archives | ZIP, TAR and TAR.GZ can be listed, extracted and created. A lone .gz file is one stream, not a folder of files. 7z is named as unavailable and nothing is written |
| Data Studio | The window can open CSV, TSV, Excel, JSON, XML, HTML and Markdown, and paste cells from the left or right table card. Wide previews and mapping lists show a window at a time. HTML and Markdown use the first table. Nested JSON or XML can name where the records are after the file opens. A single line before CSV headings is skipped with a note. A PDF or OCR table comes from the table review. Recovered review decisions have no undo history, and are not applied if a source file or the comparison has changed |
| Updates | Checks GitHub Releases only when you ask, or once a day if enabled. Both network options start off. Installation needs a packaged build and a signed published release; this development copy stays unchanged. The local update download, signature check and disposable macOS install passed; a published feed and Windows or Linux packages were not tried. A package is held in memory while it downloads and installs. On Linux AppImage, losing power during installation can leave the program incomplete |
| Developer Tools | The tested engines live in the program. The page still previews with its own copy, so the two can disagree |
| Screen capture | The system's chooser picks a screen or window. Computer sound and recording only an area are not available on macOS or Linux; on Windows they are untested on a real computer, and the system may give no sound for a whole screen. No scrolling pictures, shortcut from other programs or pointer choice. A recording is limited to 4 GB. On Linux, recordings can't play in the app and need repair before editing. Not yet tried on a real Windows, macOS or Linux desktop |
| Repair and text | Repair can't recover a cut-off file whose page list and page entries are all lost. Arabic, Hebrew, Indic and South-East Asian text taken from a PDF should be compared with the original. Ticked boxes are drawings and may not appear in text exports. Added text and plain text files need a font on the computer for scripts the included fonts lack. PDF/A may refuse forms whose field font has its own letter table. In a left-to-right paragraph, brackets around a single Hebrew word can read swapped, `f(x)` inside an Arabic paragraph can be taken out as `(x)f`, other programs can take brackets out swapped from right-to-left PDFs made here, a turned right-to-left block that reaches into another line can read with a bracket flipped, and wrapped Chinese or Japanese lines can gain a space when text is taken out |
| Barcodes | Code 128 holds up to 80 ASCII characters, and no digits are printed under barcodes |

## Not verified

- **Network block on Windows:** Linux and macOS refuse connections to the process that opens documents. Windows has no such block yet; building one needs a Windows computer to test it. That process contains no code for networking, and every build checks this.
- **macOS and Windows:** the 0.4.0 packages passed automatic checks of installing, updating, converting and opening a PDF. Nobody has used the application there by hand.
- **Linux with a broken desktop portal:** when `xdg-desktop-portal` is installed but never answers, the window appears after about 30 seconds. GTK waits for it before QuireHut has any say.
- **Settings of 0.4.0 and earlier** are not taken over by the next version, which keeps its settings in another folder.
- **Installers** are not signed or notarised, so both systems ask for confirmation at the first start.
- **Screen readers:** names, roles and keyboard order are tested automatically. VoiceOver and NVDA have not been used.
- **Printing** on a real printer.
- **Memory at rest** is 211 MiB on Linux, slightly above the 200 MiB target.
- **Performance** on the reference Mac and Windows laptop.
