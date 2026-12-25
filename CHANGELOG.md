# Changelog

## Website · Unreleased

- Follow illustrated examples for large logs, text encodings and printable label sheets.

- Find Developer Tools by task, with examples for cleaning text, inspecting requests, checking dates and reading saved codes.

- The Developer Tools guide follows the app's eight sections. Each has a direct link and examples. The Email Sandbox guide covers setup, message previews, retries and missing mail.
- A light new look in the logo's colours, with a calm moving background you can pause. The home page shows PDF editing, a picture comparison to drag, a payment check, video cutting and the Email Sandbox at work on sample files.
- The end of the home page shows what stays on your computer, answers common questions beside the help pages, and lets developers try four commands with their real replies.
- Everyday guides and technical pages are separate, each with its own menu. File limits and what QuireHut can't do yet are explained in plain words.
- Choose an installer for your computer, preview the desktop tools and follow step-by-step guides for common file tasks.

## Application · Unreleased

- Logs and masked reports hide the whole value after a secret name, also in JSON inside JSON, lines that were cut off and names you add yourself. Dates and long numbers stay readable. Very long lines no longer hold up the window.
- Data Studio never adds up different currencies in a repeated key. `usd` and `USD` count as one currency, and the totals follow each decision while you review.
- JSON Studio keeps line breaks inside CSV cells, converts larger CSV files to JSON and always shows the result of your latest edit.
- The Email Sandbox answers a sender whose message has a line that is too long, reads Windows-1252 characters such as € and curly quotes, and writes dates that other mail programs can read when you export a mailbox.
- Large logs keep stack traces with blank lines together, and reading stops with a message if the file changes.
- Markdown saved with its files no longer names folders of your computer, and a file that is both linked and drawn in a chart is found.
- **Markdown: next view** has a shortcut of its own, Alt+Shift+V (⌥⇧V on a Mac). Shortcuts with Option now work on a Mac when the key would type a symbol.

- Read large logs in sections, search ahead and save a masked report across the whole file. Open and convert UTF-16, Windows-1252 and ISO-8859-1 text without silently replacing characters.
- Export batches of QR, EAN-13 or Code 128 labels as a printable PDF. Preview the layout, choose A4, Letter or custom paper, skip used slots and review exclusions before saving.

- Switch between related text tools and diagnostic views while keeping separate drafts. Build text transformations, generate UUIDs, preview schedules and compare recorded requests.
- Ordinary log and settings reports keep recognised secrets masked after a temporary reveal. Review unverified expiry times in seconds without losing your earlier input.
- Preview HTML at two widths, check color contrast and gradients, read codes from PNG or JPEG pictures and check a list of labels.

- Every Developer Tool, including Email Sandbox, can fill the window. Restore the workspace without losing your input or the email you were reading. The separate Hide panel button is gone.
- **JSON Studio** joins Structured Data and Code from JSON. Inspect a tree, graph or table, review fixes, compare documents, convert formats and generate models without pasting the same data again.

- Bars of tools show an icon beside each name in a large window, and icons alone when the window is too narrow for every name. Hold the pointer over an icon to read its name.
- The names of buttons and tabs use a lighter, calmer weight in every tool.
- A pin icon on each card in All tools adds the tool to the sidebar or takes it out. Every card has the same space above and below its name.
- The Email Sandbox has a clearer list and reader. Each scrolls by itself, the email fits its pane, and attached files are listed below it. Star and delete are in the opened email. **Select emails** shows boxes for comparing or changing several. The extra filters and conversation grouping are no longer on this screen.
- Links and buttons in a captured email are copy-only and never open externally. A link that shows another address than it points to warns before copying.
- Attached files open in a large viewer that fits the whole picture or PDF page to the window.
- **Spam analysis** scores email using bundled Apache SpamAssassin rules and suggests improvements. It runs locally without online blacklist checks.
- **HTML checks** shows which parts of an email common mail apps don't support, and on which lines. **Headers** shows the SMTP transaction and marks Bcc recipients.

## 0.6.1 · Financial accuracy and post-release fixes

- Keep ambiguous currency signs such as `$` in their own totals bucket instead of folding them into a default currency like `EUR`, enforce `requireMatchingCurrency` for inline currency tokens, and report mixed, ambiguous or unlabeled currencies in Data Studio and `quirehut-cli data`.
- Apply least-privilege macOS entitlements per executable when packaging so only the desktop app keeps microphone access and only unsigned `quirehut-worker` builds allow loading `libpdfium.dylib`.
- Mask standard and custom IP headers such as `X-Upstream-IP` and `X-Forwarded-For` in `quirehut-cli har`.
- Report actual written ICO dimensions in conversion facts, exit cleanly on broken stdout pipes in `quirehut-cli languages`, broaden the top-level `quirehut-cli --help` summary, and note in `quirehut-cli ask --help` that `.md` is appended when omitted.
- Show `PDF` as the macOS document type name, print `hdiutil attach` error details when `packaging/install-mac.sh` cannot open a disk image, and drop the standalone "Every change" link line from the plain-text notes in `latest.json`.
- Update version references and align update-verification wording across help, release notes and known limits.

## 0.6.0 · Finding tools and protecting work

- Find tools by task, file type and approximate spelling. Open files from Home and see relevant actions while reading a PDF.
- Keep form filling, visible signatures and certificate signing distinct. Check pending edits before passing a document to another tool.
- Keep Markdown Undo predictable when the preview falls behind in everyday documents.
- Follow keyboard focus from file selection through saving. Confirm before discarding recovered work.
- Check that a saved result still matches the file you made before passing it to another tool.
- Keep image previews in step with edits and show what happens to transparency. Carry the saved edits into the next tool.
- Compress a PDF directly after scanning or combining pictures. Show files left out, failed or skipped alongside the results.
- In Data Studio, keep table review warnings and prevent stale exports. Show archive selection scope and keep sync results available for review.
- Complete copies before deleting mirror files. Keep conflict copies and protect unrelated files during cleanup.

- Keep a recording’s marks and size when another recording is opened.
- Keep new captures temporary when recovery is off and protect recordings active in another window.
- Block mirror deletions from hidden-only sources and confirm large deletions separately.
- Restrict local mail access and align sensitive-value masking across Developer Tools.
- Keep neighbouring tables separate, preserve editable rows in Word and flag ambiguous comparison dates.
- Recover raw scans and recording data after interrupted sessions when recovery is enabled.
- Keep a screen recording when the finished file cannot be saved, and follow free disk space instead of a fixed 4 GB limit.

- Add a local Email Sandbox in Developer Tools: loopback SMTP capture, SQLite inbox, projects, failure simulations, email validation, responsive previews, setup examples, REST API and `quirehut-cli mail`.
- Edit, merge and remove the password from PDFs with author restrictions without the permissions password.
- Preview sanitized HTML in Developer Tools with device widths, source, text, line-numbered local checks, email headers and tech info.
- Keep striped, wrapped and multi-page PDF tables together, keep dark header colours in Word, preserve merged cells and column widths in Excel, and name content left outside the tables for review with **Choose tables in a PDF**.
- Keep the picture stream as it is when adding or replacing a video's sound if the output format can hold it; a size limit, picture edit or incompatible format still converts the picture.
- Compare calendar dates using the chosen date convention and read plain thousands in Data Studio, while keeping ambiguous amounts such as `13,734` out of totals and transforms.
- Count every missing file in a folder comparison even when duplicate content hides it, block sync deletions when the source is unreadable or unexpectedly empty, and protect path conflicts, newer files, existing command-line outputs and source names.

- Restore queued and applied Data Studio steps separately after an interruption. Find and replace can target all columns.
- Report unreadable audio instead of displaying a silent waveform. Limit decoder threads for each input.
- Release viewer memory sooner after closing the last document.
- Give Mac permission guidance and announce recording state changes without reading each timer tick.
- Switch Mac app bundles in one step when updating from the terminal.
- Use the scan resolution or rendered PDF resolution for OCR previews and reports.
- Keep unrelated accessibility descriptions when changing PDF text or removing an object. Keep word boundaries and brackets when rotating mixed-direction text. Refuse changes that cannot preserve them.
- Keep Bengali, Hindi, Arabic and mixed-direction clusters together when editing PDF text, refuse unsupported emoji and glyphs instead of dropping them, keep multiple signature strokes apart, and refuse to sign over a damaged signature or a certification that forbids the changes already made.
- Mask HAR addresses on both sides of a request, webhook and reset-token URLs, and credentials under unexpected field names; report invisible, white, tiny, clipped, covered and transparent PDF text while marking OCR layers apart. Review every page of entries and save or copy the masked set. Inspect a local file with `quirehut-cli har`.
- Check the files in a Markdown ZIP and leave out names mentioned only in prose or ordinary code.
- Confirm replacements against reviewed copies. Protect batch recovery files and prevent manifest files from overwriting inputs.
- Keep Data Studio steps separate from reports, finish opening inputs before editing and recover an undo of the last saved decision.
- Keep consecutive print jobs apart, block repeated scan submissions and separate pending recording writes from a new take.
- Review hidden areas before starting a picture batch. Saved WebP sizes remember lossless output.
- Check time entries, recognise common tool searches and avoid reserved type names in generated code.
- Stage updates on disk and verify a replacement AppImage before switching files.

## 0.5.0 · Data, files and capture

- Saving, printing or passing a PDF on no longer leaves out typed text or a drawing that was not added yet
- Areas marked for redaction can't be left readable without your knowing: QuireHut asks whether to remove them first
- Page numbers read 1, 2, 3 again instead of 000001. Zeros are only added to Bates numbers
- The sidebar is Home, All tools, Batch, History and Settings. Pinned shortcuts sit under those, and every tool remains in All tools. An open PDF or picture stays in its tab when you choose an action that fits it. Home and All tools name that file before using it. Search for “compare folders” opens that panel in Files.
- **Files** compares two folders, plans a sync, packs ZIP, TAR and TAR.GZ, and prepares an offline copy from a list of checksums. 7z is not available. A password is used once and not kept.
- **Data Studio** opens CSV, TSV, Excel, JSON, XML, HTML and Markdown, matches columns and saves the rows that differ. Pasted cells open from the left or right table card, read only when you choose a side. Wide previews and mapping lists scroll without stretching the page or slowing down. HTML and Markdown use the first table. A reviewed PDF table can be opened there with its cells.
- **Settings → Updates** checks GitHub Releases by hand or once a day, can download in the background with progress and Cancel, shows release notes, verifies the signed package before asking to install and restart, and stops when unsaved work or a running job would be lost. Both network options are off by default.
- **Capture and record** takes a picture or recording of a screen or window, with the microphone if you turn it on. It opens pictures so you can annotate them, permanently cover or cut out an area, read text, pick colours and measure. On Windows it can also record only an area, and the computer's sound where the system offers it
- **Developer Tools** are under **All tools** and stay on this computer. They draw real QR codes and EAN-13 and Code 128 barcodes, keep every digit and every key of JSON, and ask before typed text is lost
- **Scan** chooses its output separately from the scan profile: PDF, searchable PDF, PDF/A, JPG, PNG, WebP, OCR text or Word, and tables, with Test connection, custom profiles, split previews and suspect-page rescanning
- **Print** adds page shortcuts, collation, orientation, borders, photo layouts, an independent Form values toggle, manual-duplex calibration, a batch queue with proof copies, and clipping/sheet previews
- **Read** adds offline read-aloud with installed voices, focus mode, view history, temporary rotation, auto-scroll, a magnifier, copy area, private reading places and search across open PDFs
- **PDFs** warn when the file changes on disk and keep edits as a working copy instead of replacing it silently; forms review issues before saving, hide password/no-export fields, and collect repeated widgets
- **Signatures** add visual draw/type/picture marks, approval helpers bound to the exact revision, offline OCSP evidence and verification reports; printer submission receipts are tracked per printer
- **Home** has a search box for tools and typed requests, with everyday tools such as **Edit PDF**, **Compress PDF**, **Split**, **PDF to Word** and **Compare documents** beside your favourites
- The desktop executable and macOS Dock now show QuireHut. The command-line tool is `quirehut-cli`.
- Batch is the one place for a new batch and for work that is already running. Settings is plainer, and its icon is a gear.
- A tool opened from a document you are editing works on it as you see it. Before, some said that the file was no longer available
- `quirehut-cli` starts on Windows again. It needed more room than Windows gives a program at first
- Settings, recipes, history and unsaved work of earlier versions are kept
- Diagrams have a calmer, softer look: rounded cards with a subtle shadow, quieter lines and labels on small pills. The grey print theme stays flat.

**Data Studio**

- Deciding on a repeated key accounts for every row. Rows without a partner are listed as left only or right only and saved with the exceptions
- Ignoring a difference or a repeated key no longer counts it as matched
- A comparison can't be saved after its tables, matching rules or transforms changed, and transform steps start from the table as opened
- Reviewed PDF cells are compared as reviewed, and columns that share a name are numbered
- Amounts such as 2,300.00, $250, USD 250 and (40.00) are compared and totalled. Different currencies are never matched or added together, and an amount that could mean two numbers is left out and listed
- Long numbers in JSON files keep every digit

**Files, recovery and updates**

- A copy counts as verified only after the file in the chosen folder was read again. Transfers say what was in conflict, skipped or failed, and `quirehut-cli` ends with an error when something did not arrive
- Folder sync never acts on an old preview, runs plans that only delete or keep both, and copies a file again when it changed without changing size
- A rename that is stopped or cut off puts the old names back without writing over newer files
- Recovered work stays on offer until its new copy is safely written
- A cancelled update download stays cancelled, idle pages no longer hold back the restart, and too little disk space is said plainly

**Conversion, repair and editing**

- PDF to Excel and CSV keep a table's dark header row and its columns
- Spreadsheet conversion names the formula cells it had to leave empty
- A typed signature is filled instead of striped
- Repair PDF recovers the whole pages of a cut-off file
- Text from Bengali and right-to-left pages reads much better, and says when to compare it. Added Hebrew text is no longer mirrored
- Sideways pages are turned before recognition. `quirehut-cli recognise --as-it-is` leaves them
- Old .doc, .xls, .ppt and .odp files that can't be read here say so when they are chosen
- Photos stored in an unusual wrapping can be compressed, and flattening keeps comments it can't draw
- No more names like `survey-.csv`, and notes say what their numbers count

**Finding your way and staying safe**

- Search understands everyday words, such as “make smaller”, “join files”, “rotate a picture” and “dark mode”, on Home, All tools and the search box
- Closing a tab or QuireHut while something is still working, or with form fields, review choices or table steps not saved, asks first
- Words typed in a box but not yet put on a page are no longer left out of a saved copy without notice
- A file that takes a moment to open is named on screen, and a double click opens it once
- The PDF tools stay on one row and panels fit in the smallest window
- A long comparison no longer holds up other clicks, and closing a document frees its pages
- Choosing high contrast no longer hides the window
- The background stays still unless Movement is set to More, so an idle window no longer keeps the processor busy
- Review decisions in Data Studio come back after a crash
- The rows you compare are the rows you see, you are told when a file changed since it was opened, and files with different delimiters can be joined
- An interrupted rename gives every file its own name back and says so at the next start. Rename and Pack accept any kind of file
- A sync preview and a folder comparison are no longer cut off at 40 lines, and a saved transfer list can be opened in the window
- After a stopped command-line run, `--retry-failed` makes only what is missing

**Right-to-left text, repair and printing**

- Editing right-to-left text no longer mirrors or doubles brackets
- Repairing a cut file no longer fills empty pages with unrelated data
- Arabic, Hebrew and Bengali text made from Markdown is drawn and read back in the right order
- Added text, stamps and plain-text files accept any writing that a font on this computer has
- PDF/A accepts forms whose standard fonts list their own signs
- Small drawn signatures are kept in Word and HTML, and printed sheets show notes and marks that carry no drawing
- Two-tier table headings stay with their table in Excel
- `quirehut-cli recognise` makes a searchable PDF from a picture
- Arabic taken from a PDF made by LibreOffice keeps its commas and question marks in place, and the editor no longer shows them as separate paragraphs
- Markdown made into PDF draws brackets around Arabic the right way round

## 0.4.1

- Saving, printing or handing a PDF to another tool no longer leaves out typed text or a drawing that was not added yet
- Areas marked for redaction can't be left readable without your knowing: QuireHut asks whether to remove them first
- Page numbers read 1, 2, 3 again instead of 000001. Zeros are only added to Bates numbers

## 0.4.0 · Markdown Studio

**Markdown**

- **Markdown Studio** is a new place in the sidebar to read and write Markdown files: the source with colours, a live preview beside it, and the pages as they are printed. Nothing in a document is run or loaded from the internet, and a file you don't change stays the same to the byte
- Tables can be sorted, extended, moved and aligned with commands, pasted from a spreadsheet after a look at the result, and repaired side by side. Lists continue, indent and number themselves, and an item takes everything in it along
- Find and replace with patterns shows every replacement first. There are several cursors, folding, an outline that moves sections, blocks with `/`, checks for links that lead nowhere, templates and a list of the documents in a folder
- Unsaved Markdown documents come back after a crash, with their undo steps. When another program changes a file, you compare both and can keep both
- **Markdown to PDF** is a tool of its own for .md, .markdown and .mdown files, with your pictures, notes, contents, formulas, sources, coloured code, settings under a name and a command for the command line
- Diagrams, charts and maps in Markdown are drawn on your computer: Mermaid, DOT and a part of PlantUML, charts from your numbers, and maps from your own shapes. A mistake is named with its line and column. Markdown Studio shows them while you write, has examples to start from, and saves one drawing as SVG, PNG or PDF
- Photos in Word documents and web pages made from Markdown lose their camera data, place and author. A chosen file that is no readable picture is named
- Letters that no font on the computer has are no longer copied and found in the PDF as other letters, and a drawing names them
- Markdown pages have templates for reports, technical documentation, README files, academic papers and plain pages, with cover, numbered contents, header, footer, own margins, turned sections and a safe part of your own style file. Wide tables turn their page, are divided with their first column repeated, or get smaller letters, and are never cut
- Markdown becomes Word documents, web pages, bundles with all files, pictures of pages and SVG drawings, in Markdown Studio, Convert, Batch and on the command line. What a format can't keep is said first
- Notes of a Markdown document stand at the foot of the page that mentions them, also when a table, a quote or a box does, or after the text when you choose so. Notes mentioned in tables of Word files, which were missing in the PDF, are there too
- What reaches over a margin in the print preview is named with its page and its line, and a click leads to either
- Batch takes the pictures, sources, data and style file that Markdown documents and saved web pages refer to
- Selected text of a Markdown document can be saved as a PNG or JPEG picture
- PDFs from Markdown hold their headings, lists, tables, links, notes and descriptions of pictures and drawings for screen readers, in the order of the document
- What the print preview shows is the finished file: the same bytes are saved and printed, and nothing is saved when something changed in between

**PDFs, Office files and recognition**

- Thai, Hindi, Bengali, Burmese and similar scripts are found and copied from new PDFs as they were written. Before, a letter could read as another syllable it stood in earlier
- Compress PDF shows what makes a file large, counts shared parts once, and says why a part keeps its size and which setting would change that
- Common size limits are one click away: 500 KB and 1, 2, 8, 10 and 25 MB, each as “at most” or “under”
- When a limit is out of reach, you see the smallest result tested and ways to go on
- Rebuilding pages as images first lists what this document would lose. The text can be recognised again in the new pages
- Black-and-white scans are packed as fax pictures. Pictures in print colours, 16 bits, Lab and indexed inks, and soft masks, get smaller too
- While you type, you are told when a paragraph runs over other content or has no room at the end of its page. The last lines can go on the next page, above a paragraph you choose or as the beginning of it, and both pages show the result before you apply it
- Cells, quotes and code taller than a page go on over the next pages in every document that becomes a PDF. Before, the words that had no room on the page were missing
- Letters a document never uses are taken out of its fonts when a size limit needs it, and with Email and Strong
- Undoing right after moving something with the arrow keys takes back that move, not the step before it
- Recognition reads print on grey boxes and marked lines, and notes that run up or down the edge of an upright page
- Numbers above a trillion in OpenDocument workbooks no longer print as 0. A print area that a formula works out is named instead of printing one cell
- Row lines of a table can be moved, added and removed like column lines, and you decide whether a part goes on with the table before it. A bank statement keeps its checked balances after such changes
- Charts in Word, Excel and PowerPoint files are drawn, also those of sheets that hold only a chart. What a result lost is named with its slide or sheet and read before saving

**Scanning and printing**

- Scans can be cleaned: turned upright, levelled, without dark edges and punch holes, with the first scan kept to compare. Profiles for ID cards in real size, receipts, photos and books, and guided backs for a scanner that reads one side
- A scan that breaks off after some pages says so. Before, it counted as complete
- Printing shows the printer's paper, trays, margins and state on Linux and macOS, keeps your own presets, fills a sheet without a white edge and guides printing the backs by hand

**Pictures**

- Animated AVIF pictures open with every frame, its time and its soft edges
- HDR pictures from AVIF, HEIC and PNG stay HDR in PNG and AVIF. In other formats they are brought down to an ordinary screen instead of looking grey, and this is said
- AVIF is written with 10 bits, wide colours and the camera details you keep. TIFF keeps its colour profile
- Before saving you read what a format can't hold: fine colour steps, wide colours, soft edges, more than 256 colours, exact frame times or the print resolution
- Compare a picture with its finished file behind a divider, side by side at 100, 200 and 400 %, or as their difference. The pixels, soft edges and frame times of both files are measured and shown in numbers
- A size of your own can hold the format, size limit and photo details a website asks for. An ID photo of 600 × 600 pixels under 200 KB is one choice
- A size limit is used up to quality 100, and a JPG keeps every colour when that looks closer to the picture
- Subjects before a green or blue wall are cut out by its colour, with its light taken off. This works on animations and needs no model
- New backgrounds: a gradient, or the old background out of focus without a glow around the subject. Hair no longer brings a bright rim along
- Copy a finished picture, or its file, to the clipboard

**Video and sound**

- Videos and sound can be divided, joined and repaired, and parts can be removed. Stills, contact sheets, watermarks, subtitles, a second sound and a new background in place of a green screen are new
- Before converting you see which tracks are copied, converted or left out, and can try five seconds. HDR and uneven frame times are kept
- Sound has AIFF, album covers, fades, constant and variable bitrates, and a loudness that is measured first

**Files and jobs**

- Copy files safely: a folder, stick or card is copied and every copy is read back and compared before it counts. Moving is a separate choice and removes an original only after that. A drive that is unplugged or full stops the transfer, which goes on later, and a list of the files can be saved as CSV, JSON or Markdown. `quirehut-cli copy` does the same
- Jobs show speed and remaining time once they can be told, can be put in another order, and are paused in the middle of a file on Linux and macOS
- Batches and transfers that a crash interrupted are offered on Home, to finish the rest. On Windows they are offered too when a leftover process still keeps a file of the ended application open, and so are unsaved documents
- Automatic, Eco, Balanced and Performance decide how much works at once. Automatic looks at the battery and free memory
- Temporary files can go to a folder you choose, and too little space is said before the work begins
- Find a tool suggests what suits the open file before you type. Ctrl or ⌘ and J opens the jobs
- Work can go on without the window. The symbol beside the clock shows it, pauses, resumes and stops
- Typing the whole name of a tool finds that tool first

## 0.3.0 · QuireHut

- Updated the desktop interface and installer artwork to use QuireHut.
- The installer kept settings, history, recipes and unsaved work
- One line in the Mac's Terminal installs or updates it without a visit to System Settings
- Updated the [screenshots](docs/screenshots) to show the current interface in both themes and at 1024 × 640.
- Bank statements become one Excel sheet with a row for every entry. Days without a year, two-digit years, CR and DR marks and wrapped descriptions are understood, and the printed balances are used to check every amount
- History: the files you opened and saved, by day, to open again, show in their folder, remove or clear
- Word, Excel, PowerPoint, CSV, RTF, OpenDocument texts and spreadsheets, and web pages become PDFs without LibreOffice. Each result names what it left out, such as charts. Older .doc, .xls and .ppt files still need LibreOffice
- Video and sound can be converted without installing FFmpeg. HEVC videos can only be copied or have their sound taken out
- 60 recognition languages and the models that enlarge pictures come with the installers
- Archive copies are checked against the main PDF/A rules without another program

## 0.2.0

**Editing PDFs**

- A paragraph is typed where it stands, drawn by the same engine that saves it. Opening and closing it changes no byte
- Text keeps its lines unless you ask it to wrap. It can also be widened, tightened, made smaller, or its long words split
- Before a missing letter is written in another font, you see the replacement and decide. Fonts can be added from files
- Columns can be edited as one text. Arabic, Hebrew and other right-to-left text can be changed in place
- Text in a scan, and letters drawn as shapes, can be turned into real text. The old letters are taken out of the picture
- Find and replace shows every match, lets you choose, and says why one was skipped
- Align, distribute, snap, guides, groups, locks, exact positions, picture cropping, masks and gradients
- Unsaved changes return after a crash, and the original can be compared at any time

**Reading, pages and review**

- Replies, decisions, filters and exchange of comments with other programs
- Comparing side by side or laid over each other, with a tolerance, ignored areas and reports
- Printing that keeps letters as letters, with a preview, several pages on a sheet, booklets and posters
- Nested bookmarks, linked contents pages, named places, layers, page boxes, margins for binding and picture watermarks
- Splitting shows its files before anything is written
- Reading structure can be added to a document and corrected

**Recognising text**

- The installers contain the recognition engine and English. 128 languages and 37 writing systems can be added from files, checked and tried without a connection
- Scans below typed text are read, and recognised words can be found in every script
- Uncertain words can be checked and missed ones added before saving. Results can also be JSON, Markdown, a web page or Word

**Forms, signatures and sharing**

- Every kind of field can be made, with suggested places, tab order, sums and checks
- One form per row of an Excel file, with doubles, gaps and refused values named first
- Clean before sharing shows what a file carries, removes what you choose and says what stays
- Redaction by pattern, repeated area and whole page, with a searchable copy made from the finished pictures
- Signatures: allowed changes, trust, revocation lists and time stamps, judged from files you add

**Translation, questions and enlarging**

- Translating PDF, text and Markdown on this computer in 111 directions, with models you add. Doubtful sentences are named with their page
- Ask a document quotes the passages that share most with a question
- Enlarging and cleaning pictures with a model you add
- All of them are added from files, checked and tried under Settings. See [docs/models.md](docs/models.md)

**Office files and scanners**

- PDF to Word keeps lists, tables, merged cells and links, or places every line where it was printed
- Tables can be marked by hand, their columns moved, and doubtful cells and totals are named before an Excel file is made
- PDF to PowerPoint keeps text, shapes and pictures apart
- Sheets, cells, repeated rows, notes and hidden slides can be chosen for PDF
- Saved web pages take along the files you choose
- Scanning from a device on Linux, with feeder and both sides

**Many files and requirements**

- Prepare for upload: written requirements, checked one by one on the saved file
- Typed requests such as “extract pages 5-12”, shown as steps before anything runs
- Batch preview, neutral names, exceptions for single files and one ZIP file
- Command line: folders, `--recursive`, `--zip`, `prepare`, `recognise` and `languages`
- Large tasks wait until enough memory is free
- Fixed limits on files, pages and cells were removed. The remaining ones are listed in [docs/limits.md](docs/limits.md)

**Pictures, video and installers**

- Curves, colour picker, pixel grid, picture marks, saved sizes and guides for faces
- Backgrounds: a brush to correct the edge, and another picture behind
- AVIF opens everywhere, HEIC with the codec of the system. Pages of TIFF files and finished pictures of Photoshop files
- Names from the capture date. A quality or resolution you set is never undercut to reach a size
- Smaller PDFs and pictures at the same limit, and rebuilding of pages where that is chosen
- Converting, trimming and cropping of video and sound, where FFmpeg is installed
- Queue with an order that can be changed. Installers with pictures of their own, and a setup window for Linux

**Fixed**

- A PDF that is compressed and then protected keeps below its size limit
- Arabic and Hebrew paragraphs keep their direction in PDF to Word
- A full disk is named when a ZIP file can't be finished

## 0.1.0

First public version.

- PDF reading, search, facing pages, full screen, printing and bookmarks
- Rewriting of original paragraphs with their own fonts, arranging of text, pictures and shapes, new content, comments, forms, form data exchange and verified redaction
- Page organisation, splitting, merging, imposition, stamps, compression, repair, protection, certificate signatures, comparison and PDF/A
- Picture resizing, exact size limits, cropping, colour, shapes, text, hiding, background removal and page scanning
- Conversion between PDF, Office, web, text and picture formats, with offline text recognition
- Batches, recipes, folder rules and a command line
