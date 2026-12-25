# QuireHut help

Document processing happens on this computer. See [Privacy and local storage](privacy.md) for optional connections. Results are new files unless you choose Replace.

This guide follows the development branch. Check the [release notes](https://github.com/golam-sorwar/QuireHut/releases) for your version. If you still have 0.4.0, [update](start.md) before you rely on redaction.

[Step-by-step guides](tools.md) · [Edit a PDF](#edit-a-pdf) · [Fill and sign](tools.md#fill-and-sign-a-pdf) · [Compress a PDF](#compress-a-pdf) · [Scans](#recognise-text-in-scans) · [Bank statements](#bank-statements-to-excel) · [Markdown](#markdown-studio) · [Pictures](#compress-a-picture) · [Video and sound](#convert-video-or-extract-audio) · [Print](#print) · [Many files](#many-files) · [Email Sandbox](#email-sandbox) · [Problems](#when-something-is-missing)

## Start

On **Home**, choose **Open files…**, drop a file on the window or press **Ctrl+O** (**⌘O** on Mac). Search for a task such as “smaller” or “PDF to Word”. Press **Ctrl+K** (**⌘K** on Mac) to find a tool from another tab.

Check the suggested tool, file, format and size before running. If a word was missed or the results are unexpected, search by tool name or browse **All tools**. For a visible signature, search for “add my signature”. For a digital signature with a certificate, choose **Sign with a certificate**. You can fill existing fields in **Fill & Sign**.

When you leave an open document for Home, check its name or choose **Choose another**. Finish pending edits before sending a PDF to another tool. If the source changes, open the tool again from the document. Save a copy of an edited picture before using it elsewhere. If another program replaces the saved file, open the new file yourself to review it. For a scan or several pictures saved as one PDF, choose **Compress PDF** in the result. Save any copies you want to keep.

Check the list of files left out before you start. A result can have both saved files and unfinished work. Resolve the file problems before retrying. On Home, choose **Keep** to cancel discarding changes or forgetting an interrupted job.

The sidebar is **Home**, **All tools**, **Batch**, **History** and **Settings**. Shortcuts you pin sit under those. Unpinning only removes the shortcut. **All tools** still lists every operation. An open PDF or picture stays in its tab when the next action fits it.

![QuireHut home and tool shortcuts](screenshots/home-light.webp)

### Save and find a copy

- **PDF and picture editors** offer **Save a copy**. Pick a folder and a new filename. **Undo** changes the open work. It leaves copies already saved on disk alone.
- **Conversion tools** show a result before you save it. Read warnings and choose **Save as…** for a single result or the button showing the number of files for several. Keep the tab open until saving finishes.
- **After saving**, use the folder icon (**Show in folder**) beside a saved result when available. Otherwise, check the folder you chose or look in **History** if enabled.

See [keyboard shortcuts](shortcuts.md) and [what stays on disk](privacy.md#what-can-remain-on-disk).

## Compress a PDF

Choose **Compress PDF** and open a file. **What makes it large** lists pictures, scans, fonts and other parts with their size. A part used on several pages counts once. Each large part says whether it gets smaller, or which setting would change that.

For a size limit, choose **Custom target size**, pick a common size or type your own, then choose **At most** or **Under**. See [how to compress a PDF to 500 KB](tools.md#compress-a-pdf-to-500-kb). The clearest result that fits is kept. If none fits, **What you can do** offers the smallest size that was tested and other ways.

**Rebuild as page images** turns every page into a picture. It lists what your document would lose and starts only after you agree. **Recognise text in the new pages** makes them searchable again.

## Let a paragraph go on the next page

Under **Edit → Type**, a note above the paragraph says when lines have no room at the end of the page. Choose **Continue on page…**, then the place: above a paragraph, or joined with the one that carries on the sentence. Both pages show the result before you press Apply. Nothing goes to the next page unless you choose it.

## Compress a picture

Choosing **Lossless** for WebP clears any byte limit. A saved size with format settings remembers this choice. Changing the output format clears the previous limit.

**Use these settings on many images** starts from the originals. Covered, blurred and pixelated areas are visible again in the batch. Cancel and save each picture separately if those areas must stay hidden.

For offline image compression without cropping, start with a JPG, PNG or WebP picture.

1. Open **Compress image**, add the picture and choose a **Format** the recipient accepts.
2. Select **Size limit** and enter the **Largest file allowed**. For a limit below 200 KB, choose **Under** and enter 200 KB. This allows at most 199,999 bytes.
3. Compare the preview with the original. Check the measured size and choose **Save a copy**.

If the image loses too much detail, check whether you can [resize the picture](tools.md#resize-an-image) before compressing it.

![A divider compares the original portrait and the smaller JPG in Compress image](screenshots/compress.webp)

**Divider**, **Side by side** and **Difference** show both pictures at the same spot, at 100, 200 or 400 %. Difference is black where nothing changed; 8× and 32× make small changes visible. The line below says how many pixels differ and by how much, measured in the two files. In the picture editor, **Compare** does the same with your edited picture before and after it is packed into its format.

## A picture for a website that sets rules

1. Open **Resize image** and choose a ready-made size, such as the ID photo of 600 × 600 pixels under 200 KB, or enter your own.
2. Choose the limit and what happens to the photo details under **Export**. The place where a photo was taken is removed unless you keep everything.
3. **Save … for later** keeps the size under a name, with its format, limit and details if you like.

## Change the background of a picture

Under **Background**, **Remove the background** finds the subject with a model on this computer. For a subject before an evenly lit green or blue wall, choose **Remove a green or blue wall**; it also works on animations. Then choose nothing, a colour, a gradient, the old background out of focus, or another picture. The brush brings parts back or takes them away. **Clean soft edges** takes the old background out of hair.

**Copy picture** puts the pixels on the clipboard, **Copy file** the finished file. Copy the file again if you close QuireHut before pasting something you have not saved.

## Capture and record

Search for **Capture and record**. Try *screenshot*, *screen recorder*, *scrolling screenshot* or *eyedropper*. [Check recording support on your system](#capture) before you start.

- **Screenshot:** Choose **Area**, **Window** or **Display**, set an optional delay (3, 5 or 10 seconds), and pick PNG, JPEG or WebP. On macOS, QuireHut hides briefly and lets you select directly over other apps, with optional pointer and window shadow. **Guided scrolling capture** stitches frames you scroll yourself while skipping sticky headers and unchanged frames.
- **Record video:** Pick a preset (**Everyday**, **Tutorial**, **Smooth demo**, **Vertical** or **Square**), turn on the microphone or computer sound where your system supports it, and optionally set a countdown or timed stop. While recording, use the persistent status bar, the floating always-on-top recording bar or the **Capture** menu to **Pause**, **Resume**, **Mute mic**, **Add bookmark** or **Stop**. Choose Stop to keep the take, then check playback and save a copy.
- **Inspect & annotate:** Open or paste any picture to **Copy image**, **Save**, **Annotate or redact** (irreversible redaction in Picture Studio), **Crop**, sample **Colour** values (HEX, RGB, HSL), **Measure** distances in pixels, cut or copy an **Area**, or **Read the text** with offline OCR.
- **Recent captures & recovery:** Repeated screenshots and recordings stay independent in the **Recent captures** tray with their own status (**Unsaved**, **Saved**, **Recoverable** or **Incomplete**). When **Keep unfinished work** is on, reopen unsaved takes here after a restart. When it is off, new takes use the temporary working folder and cannot be recovered after closing. Changing the setting leaves earlier takes where they started. Use **Discard** to remove a local capture without deleting an exported file.

## Convert video or extract audio

Open **All tools → Video Tools → Convert and compress video** or **All tools → Audio Tools → Convert and extract audio**. Choose a file, output format and any trim settings. Nothing else needs to be installed. To save the soundtrack, select a video in the audio tool.

- **See what happens first.** Below the settings, every track is listed as copied, converted or left out. **Try 5 seconds** makes a short sample and estimates the size.
- **Cut.** Drag **Start** and **End**, or type a time such as `1:05.5`. **Remove this range** takes the marked range out, and you can mark the next one.
- **If the player stays empty**, choose **Prepare a preview**. It makes a small copy for looking only. The result always comes from the original.
- **Email and messaging** are choices under **Quality**. Change their size and height to what your service allows; the values are kept.

More tools are under **All tools → Video Tools** and **Audio Tools**:

| To | Open |
| --- | --- |
| Divide a file by length, size, chapters, silence or times | Split video, Split audio |
| Put clips or songs together | Join videos, Join audio |
| Add music or speech | Add sound to a video |
| Draw, add, move or save subtitles | Subtitles |
| Save stills or a contact sheet | Pictures from a video |
| Lay a text or logo over a video | Watermark video |
| Put a picture or video behind a person in front of a green wall | Replace a green screen |
| Save what is left of a damaged file | Repair video or audio |

**Original** copies without loss, so it is quick, but parts then begin at the nearest key frame. The other choices cut exactly.

**Add sound to a video** copies the picture stream as it is when the output format can hold its video codec, so only the sound is written again. Another output format that cannot hold the video codec, a quality choice that resizes the picture, or a picture setting converts the picture. **Original** is refused for adding, mixing or replacing sound because the new sound still has to be written.

## See work that is running

**Batch** in the sidebar is one place for both. **Set up** runs the same steps on many files. **What’s running** lists what works and what waits, with speed and remaining time once they can be told. A number on Batch means something is still going. **Ctrl+J** (**⌘J** on a Mac) opens What’s running.

- **Pause** holds everything. On Linux and macOS, a file in progress goes on where it stopped; on Windows it is finished first. After closing the app, an unfinished file starts again.
- The arrows change the order of tasks. **Files** shows what waits in a task, and **Next** puts one file first.
- **Retry** runs failed and cancelled files again.
- To close the window without stopping, choose **Keep working in the background**. The symbol beside the clock brings the window back, and pauses, resumes or stops all work. Some Linux desktops don't show such symbols; the choice is missing there.
- If the app ended unexpectedly, **Home** offers to finish the rest of batches and transfers. Work with passwords isn't noted, on purpose.

**Settings**, **General**, **Speed** decides how much runs at once. **Settings**, **Privacy** has the folder for temporary files.

## Copy a card, stick or folder safely

1. Open **Copy files safely** and choose where the files come from and where they go.
2. Look at the summary: what is there already, which names are taken and what is left out. Links are never followed.
3. If you choose **Replace**, review the names and confirm. If the files change, check the list again. Retrying or resuming after restart does not renew replacement approval. Start a new transfer to approve replacements again.
4. Choose **Copy**. Each copy is read back from the destination and compared before it counts.

Originals stay unless you choose **Move instead of copy**. Then each one is removed after its copy was compared and the original was read once more. An original with tags or other details that can't be copied stays, and the list says so. If the drive is unplugged or full, connect it or make space, and choose **Go on**. Eject a drive before you unplug it.

From the command line: `quirehut-cli copy /media/card --to ~/Pictures --report copied.csv`

## Make a photo an exact size

1. Open the photo and choose **Resize**.
2. Type a width and height in pixels, %, mm, cm or inches, or pick a ready-made size.
3. If the shape is different, choose **Fill and crop**, **Add borders**, **Fit inside** or **Stretch**.
4. For a limit such as "under 200 KB", open **Export** and set **Size limit**. If the photo cannot fit, you see the smallest size reached.
5. **Save a copy**.

Check the rules of whoever asked for the photo. The passport sizes are common sizes, not official approval.

## Turn a phone photo into a clean page

Open it and choose **Scan**, then **Straighten the page**. Drag the corners if needed, choose **Show the result**, and pick a **White paper** setting. For many photos at once, use **Images to PDF** and turn on **Straighten photographed pages** and **Recognise text**.

## Meet the rules of an upload form

**Prepare for upload** makes files that meet written requirements and checks each one. It only saves files on this computer.

1. Add the files and enter the rules, such as "PDF, at most 2 MB, searchable".
2. Check the plan and start.
3. Every requirement shows whether the saved file meets it. Check the rules of the website too.

## Type what you want

Press **Ctrl+K** (**⌘K**) and type a request, such as "compress below 2 MB" or "extract pages 5-12". The steps are shown before anything runs.

**Check document** shows what is in a PDF or picture. Choose **Check every page** for scans, resolution, missing letters, hidden text and signatures. A hidden-text finding names the page and kind, including invisible, white, tiny, clipped, covered and transparent text; text-recognition layers are marked apart.

## Edit a PDF

Open the PDF and select a mode. For an application form, follow [Fill and sign a PDF](tools.md#fill-and-sign-a-pdf). To combine files, start with [Merge](tools.md#merge-pdfs).

| Mode | Use it to |
| --- | --- |
| Read | Search, select and copy. **Two pages** and **Full screen** are at the bottom right |
| Edit | **Edit text** changes what is already on the page, see below. **Add** places new text, shapes, pictures or a drawn signature |
| Comment | Highlight, underline or write notes |
| Fill & Sign | Fill in fields, add new ones, put your signature on the page or sign with a certificate |
| Redact | Mark what must disappear, then **Remove marked content** |
| Pages | Drag to reorder, rotate, delete or insert |

**Protect** and **More** beside the modes hold passwords, compression and the other tools for the open document. They work on the document as you see it, also before you save it.

Text that can't be changed safely says why.

Saving or printing adds what you have typed or drawn but not yet added. If areas are still marked for redaction, QuireHut asks first whether to remove their content. Version 0.4.0 did neither.

**Covering is not removing.** A black box or a highlight leaves the text in the file. Only Redact removes it. Redacted documents become pictures, so they can't be searched afterwards.

### Change what is already on the page

| Choose | To |
| --- | --- |
| **Type** | Click into text and change it where it stands. **Layout: Preserve** keeps every other line and object in place, **Flexible** lets the text wrap. When it doesn't fit, you choose how to continue. Select words to change font, size, colour or style. Drag the handle on the right to change the width |
| **Select** | Move, resize, turn, flip, copy, recolour, stack or delete text, pictures and shapes. Hold Shift or drag a box to choose several. Double-click text to rewrite it |
| **Lines** | Change one line exactly where it stands, for forms and labels |

- **Ctrl+Enter** (⌘ Return) applies a paragraph and **Escape** leaves it unchanged. Arrow keys move a chosen item by one point, or ten with Shift.
- When a letter is in neither the document nor your computer in the right font, you see a similar one and decide. You can also add the font from a file.
- Joined letters in Bengali, Hindi, Arabic and mixed direction stay together when a line is rewritten. Characters with no available glyph, including most emoji, are refused instead of being left out; form fields show a warning when they use `?` instead.
- Signing refuses a document with a broken signature or an existing certification that forbids changes already in the file.
- **Find and replace** shows every match. Untick those you want to keep.
- On a scan, choose **Turn into editable text…**, pick the paragraphs and check the words. The old letters are taken out of the picture.

## Bank statements to Excel

Choose **PDF to Excel**, open the statement and choose **Convert**. When the layout is recognised as a statement, look for a sheet called Transactions with one row per entry. Check wrapped descriptions and dates printed once for several transactions. For other tables, [select the rows and columns yourself](tools.md#convert-a-pdf-table-to-excel).

Where the statement prints a running balance, the balances are worked out again from the amounts. The sheet **To check** says whether all of them agree and names those that don’t. Nothing is corrected silently. For a scan, recognise the text first.

Striped (banded) tables with wrapped multi-line rows and multi-page tables stay together. In Word, dark header shading is kept. In Excel, header text, merged cells and printed column widths are kept without cell shading or font colours. When text inside a table or around it (such as headings, notes or footers) is left out, the result names it with its page number in the warnings and on the **To check** sheet so you can review it with **Choose tables in a PDF**.

If a row or column is divided in the wrong place, use **Choose tables in a PDF**. Switch between **Columns** and **Rows**, then drag a line, double-click it to remove it, or double-click a free place to add one. On the keyboard, the arrow keys move a line and Delete removes it. **Goes on with the table before it** joins or separates the parts on two pages.

## Markdown Studio

Under **Other formats**, choose **Markdown with its files** and check the ZIP entries before saving. Pictures, file links, bibliographies and supported chart and map data can be included. Naming a file in a paragraph or ordinary code block does not attach it.

Choose **Markdown Studio** on **Home** or under **All tools**, then a new document, a template or **Open…**. Four buttons switch between reading, the source, both side by side, and the printed pages. The place you were at stays.

- **Write:** colours, lists that go on with Enter, Tab to indent, and `/` in an empty line for tables, code, boxes and more. `Ctrl K` finds every command. Shortcuts can be changed in Settings.
- **Undo typing** one word at a time. In a very large document, Undo can take back several words together while the preview catches up. Use **Redo** to bring them back.
- **Tables:** with the cursor in a table, the table button sorts, adds, moves and aligns rows and columns, and copies them for a spreadsheet. Tab goes to the next cell. Cells copied from a spreadsheet are shown as a table before they are put in, and every value stays as it was. **Repair…** shows each mistake beside its repair and changes only what you confirm.
- **Pictures:** they are shown after you allow their folder. **Relink…** finds a missing one again. A screenshot you paste is saved in a folder `assets` beside the document, after a question.
- **Drawings:** `/drawing` offers [diagrams, charts and maps](diagrams.md) to start from. A mistake is named above the last good drawing, and a click on it goes to its line. Point at a drawing to copy its source or save it as SVG, PNG or PDF. A CSV or map file is read after you allow its folder. When a drawing still has a mistake, you are asked before the PDF is saved.
- **Move around:** a click in the preview goes to its place in the source. The outline goes to headings, and Alt with an arrow key moves a section with everything in it. **Checks** lists links and notes that lead nowhere and files that are missing.
- **Find and replace:** `.*` turns on regular expressions. **All…** shows each line before and after.
- **Changed by another program:** without changes of your own, the document is loaded again. Otherwise **Compare…** shows both, and you keep one, both, or save yours as a copy.
- **Only the text:** F11, and Escape to come back.

### Pages and other formats

The fourth button shows the finished PDF itself. **Save as PDF…** saves exactly these pages, and **Print…** sends them to the printer dialog that every PDF uses. If the text, a picture, a font or a setting changed in between, nothing is saved and the pages are made again.

- **Template** sets a look for a README, a report, technical documentation, an academic paper or a plain page. **Page settings** changes each part: margins, cover, contents, header and footer, font, code colours, and what happens to wide tables. **Save these settings…** keeps them under a name, also for Convert and Batch.
- What reaches over a margin is listed above the pages. Click its page to see it, or its line to change it in the source.
- Notes stand at the foot of the page that mentions them. **Page settings** can put them after the text instead.
- In header and footer, `|` divides left, middle and right. `{page}`, `{pages}`, `{title}`, `{author}`, `{date}` and `{section}` are filled in. Title, author and date come from the front matter.
- `<!-- pagebreak -->` starts a page. `{.landscape}` after a heading turns the pages of its section, and `<!-- landscape -->` and `<!-- portrait -->` turn them from that place on.
- **Other formats…** saves a Word document, a web page, the document with its files, pictures of the pages, or the drawings. What the format can't keep is listed before you save.
- **Selected text as a picture:** select it in the source, then choose **Save the selection as a picture…** beside **Save**. The PNG or JPEG is as large as its contents. Code, tables, formulas and drawings are taken whole, and several lines with their whole lines.

Saving to another folder asks whether addresses of pictures and links should be changed so that they still lead to the same files.

## Markdown to PDF

1. Search for “md” or “readme” and open **Markdown to PDF**. Add one or several files.
2. Under **Pictures and sources the files refer to**, choose the pictures, a .bib or .json file if the text cites sources, and the .csv, .json or .geojson files that charts and maps name. Nothing else on your computer is opened, and nothing is loaded from the internet. A picture that is missing is named in the result.
3. Choose the paper, and whether to start with a table of contents. **Save these settings…** keeps them under a name, and Batch and folder rules can use them too. Batch asks for these files as well, for all documents together. A recipe never names files, and a folder rule can't have any.

Diagrams, charts and maps in fences such as ```` ```mermaid ```` are drawn. [Diagrams, charts and maps](diagrams.md) shows an example of each kind and what isn’t supported.

**Make** offers the same other formats as Markdown Studio.

On the command line: `quirehut-cli markdown README.md --with picture.png --contents -o out`, or for a Word document `quirehut-cli markdown README.md --to docx --template report -o out`

## Scan from a device

While a scan or export starts, wait for the result before submitting again. After a partial export, check which pages were saved before closing.

Choose **Scan from a device** and what you scan. On Linux this needs the SANE scanner software. Scanners on a network aren’t searched. Use **Test connection** to ask the scanner for its options without feeding a sheet, and **Refresh** to look again without losing your choices.

- **Parts of the glass:** choose **Quick preview…**, draw around each part and choose **Scan**. **Photos on the glass** finds separate photos by itself.
- **ID card:** scan the front, turn the card over and scan the other side. Both go on one A4 or Letter page in their real size.
- **Receipts:** each becomes a PDF of its own. **Suggest names from the text** uses the date and the shop. Check the names before you save.
- **Book:** the next scan starts after the time you set. Two pages at a time are cut in the middle; drag the split line in the preview if needed.
- **Both sides with a one-sided feeder:** scan the fronts, turn the pile as described and choose **Scan the backs**. After a jam, clear it and choose **Scan more**; the pages stay in one pile.
- **Choose the output separately:** pick PDF, searchable PDF, PDF/A, JPG, PNG, WebP, OCR text/Word or tables, and save another format later from the same pages. Flag a page that needs another look and scan only that page again.
- **Clean up** turns pages upright, straightens them and removes dark edges and punch holes. The scans are kept: open a page to compare it or go back.

## Print

**Stop after this file** lets the current file finish and leaves the rest pending. Passing a document to the system dialog does not tell QuireHut whether you printed or cancelled it. Submission to a queue does not confirm paper output. Check the printer before trying again.

Choose a **Preset**, such as a draft, a booklet or a poster, or save your own settings as one. For a printer that prints one side, choose **Turn the pile by hand** under **Two-sided**, try two sheets with the calibration guide, and follow the reload steps. Page shortcuts include the current, selected, odd and even pages. Turn **Form values** off to hide filled answers from the printout. **Print several files** queues documents in order with a total, proof copy and explicit retry. The preview warns when pages would be cut off and the sheet count is the true physical count.

## Recognise text in scans

[Make a scanned PDF searchable](tools.md#make-a-scan-searchable) with optical character recognition (OCR). A typed cover page can hide the need for OCR later in a document. Search for **Recognise text** even if it is missing from the suggestions.

Recognition uses the scan’s recorded resolution when available. Large PDF pages may use a lower resolution. TSV and hOCR give word boxes in pixels. JSON uses points and aligns selection boxes with the line height.

60 languages are included. To add a rarer one, open **Settings**, **Text recognition**, choose **Add or remove a language**, then **Add files** or **Add a folder**. The application never downloads languages. On a computer with a connection, `node scripts/languages.mjs bundle fast <folder>` prepares a folder to copy.

To correct uncertain words, use **Check recognised text**. Enter confirms a word, and Shift+Enter goes back.

## Fill many forms from a spreadsheet

1. Open **Form data to a file** with your form to get a CSV with the right headings.
2. Add one row per copy and save it as **CSV UTF-8**.
3. Open **Fill many copies of a form**, choose the form and the CSV, and pick the column that names each file.

When filling a form in the document, the panel lists required fields, values that may not fit, script fields, signing restrictions and XFA limits before you apply or save. Password fields are masked and left out of copies and data exports. Applying keeps an editable copy by default; making entries permanent shows what will be lost and asks first.

## Passwords and signatures

- **Protect PDF** encrypts the file. A forgotten password cannot be recovered.
- Limits on printing, copying or editing depend on the reader respecting them. Files that open without a password (or once opened with their open password) can still be edited, merged or unlocked in QuireHut even when the author flagged changes as restricted; saving or unlocking writes a copy with those restrictions removed.
- A **visual mark** adds a picture of a signature or initials. **Sign with a certificate** allows others to check the signed document for changes. Their ability to verify who signed depends on the certificate and the trust information available. Sign last.
- **Check document** reports whether a file changed after signing. It reads revocation evidence already in the file and never looks online; missing evidence stays unknown.
- If another program changes the file while you edit it, a warning offers **Compare**, **Save a working copy** and **Open the file again**. The changed original is never overwritten silently.
- In **Read**, the reading tools offer read aloud with voices installed on this computer, focus mode, temporary page turns, auto-scroll, a magnifier, copy area, private reading places and search across open PDFs.

## Many files

On the command line, choose a new file for `--state`. After interruption, use `--retry-failed` with that file and the same inputs, settings and destination. Keep the progress file beside the state file until recovery finishes.

**Batch** runs the same steps on many files. One damaged file doesn't stop the rest. Save the steps as a recipe to reuse them, or attach them to a folder so new files are handled while the application is open.

## Data Studio

In **Transform**, choose **Apply preview** before comparing. **Save steps** keeps one side’s steps as JSON, including search and filter values. It leaves out table rows. A report or a column mapping does not save these steps. Use **Load steps**, check the columns and apply the preview again.

With **Keep unfinished work** on, Home can offer unsaved steps after an unexpected shutdown. Steps that were waiting still need **Apply preview**. Recovery copies can contain pasted rows, filters and replacements. For sensitive data, turn off **Keep local recovery copies for this tab** in Transform before adding steps. Detection of sensitive fields can miss private values. Save important steps separately.

Finds what differs between two tables, such as a bank export and your own list. A table can be CSV, TSV, Excel, JSON, XML, HTML, Markdown, or cells you paste.

1. **Open** a left and a right table. HTML and Markdown use the first table. For nested JSON or XML, set **Records are under** after the file opens.
2. **Match columns.** Mark at least one column as the key that says which rows belong together. Rows are compared exactly unless you open the rules for dates, amounts and phone numbers.
3. **Review** the rows that changed, are missing or can't be matched for sure. Nothing is decided for you.
4. Choose **Save results**. Use **Save CSV exceptions** for exceptions only or **Save Excel workbook** for the report. Choose **Save mapping profile** to reuse the column rules.

A table you checked under **Choose tables in a PDF** can be opened here with its cells. The other tabs join, filter and clean a table. Your files are never changed.

Dates follow the chosen date convention, so `01/02/2025` read as day/month or month/day is compared by calendar day, not by its letters. Amounts such as 1,234.50, 2,300.00, $250, USD 250 and (40.00) are read with a dot as the decimal mark. One that could mean two numbers, such as 13,734 or 12,50, is left out of the totals and transforms and listed rather than guessed as 13.734. Save an Excel or JSON report to keep your review decisions.

**Check currency totals manually.** Version 0.6.0 can group a sign such as `$` under the default currency. Verify each currency against the source files, especially when amounts have missing or mixed currency codes.

## Updates

Open **Settings → Updates** to check for a newer version by hand. QuireHut contacts GitHub Releases only when you ask, or once a day if **Check automatically** is on. Both network options are off by default. **Download in the background** downloads an offered update while you keep working; you still choose when to install it.

The section shows the new version and its release notes, download progress and **Cancel**. Before installing, QuireHut verifies the package signature and signed version, asks you to confirm, and stops if a running job, transfer or unsaved change would be lost. **Install and restart** keeps your settings and leaves your files as they are. If an install fails, the current copy stays in place and says what to do next. Use **Help → Update Settings…** (⌘⌥U on Mac, Ctrl+Alt+U elsewhere) or **Help → Check for Updates…** (⌘⇧U on Mac, Ctrl+Shift+U elsewhere). Development builds can check and download. Installation requires a packaged app.

A cancelled download stays cancelled until you press **Download update** or a newer version appears. QuireHut checks for free disk space before it downloads and before it installs.

GitHub sees your IP address when QuireHut checks for an update. No account is needed, your files, history and settings are never sent, and no check happens while you work offline.

## Files

Review the destination and the listed names before confirming a replacement. Review again after changing the folders, list or conflict policy. **Stop after this group** finishes the current group of up to 16 files. Reopen the same list and review again to continue.

Every change is shown first, and nothing happens until you agree.

- **Rename:** find and replace, numbers, dates or a pattern for many files. **Undo last rename** takes it back. If a rename is cut off, the old names are put back when QuireHut next starts, or before the next rename in that folder. A newer file with an old name is never written over; the other one is kept beside it with a number. At the next start, a message says what was put back.
- **Compare and sync:** see what differs between two folders, then update the second one or both. Files are only deleted when you ask for it and confirm it again. Changing a folder or a choice clears the preview, so press **Preview** again before **Sync**. A sync preview lists every deletion and conflict; other long lists show more when you ask.
- **Pack and open** ZIP, TAR and TAR.GZ. 7z can't be read or written. A password is used once and not kept.
- **Offline transfer:** make a list of files with their checksums, then copy the files to another folder, each checked against the list. **Open a saved list** to use it later or on another computer. Files in the destination that match the list count as verified. To check a folder you received, choose it as both source and destination and press **Review**. A file counted as verified is read again every time. If the copy was changed or deleted, or you choose another folder, it is copied or reported again. The window shows how many files were in conflict, skipped or could not be copied.

For a command-line manifest, choose a new output name. Choose a progress file separate from the list and the transferred files. Names differing only in letter case are reserved too.

To copy a card or a drive, use [Copy files safely](#copy-a-card-stick-or-folder-safely).

## Developer Tools

In **HAR Inspector**, move between pages to inspect requests. Revealing values affects the preview only. Copy and Save use the masked report across all pages, including webhook addresses, reset links and credentials under unexpected field names. From a terminal, `quirehut-cli har session.har` prints a masked JSON report. **Log Filter** and **.env** tools also mask recognised credentials and tokens by default in preview, copy and saved output. Check for private details in paths and custom fields before sharing.

These tools process text locally. Masking can miss sensitive information. Review the result before you copy or share it.

| Group | For example |
| --- | --- |
| Structured data and code | Format, minify and compare JSON as written; make TypeScript, Dart, PHP or SQL from records (try the result before you rely on it) |
| Text and encoding | Base64, URLs, HTML letters, sorting lines, code points |
| Utilities | Regular expressions, UUIDs, times, cron |
| Logs and .env | Filter a log, compare two .env files |
| HAR and JWT | Read a recording of web traffic or a token. A token is read, not verified |
| Design, QR and barcodes | Contrast of two colours, gradients, sizes, sanitized HTML previews with mobile, tablet and desktop widths, text, source, local checks and tech info (including email headers from pasted email source), QR codes for links, Wi-Fi and contacts, and EAN-13 or Code 128 barcodes, saved as SVG or PNG |
| Email Sandbox | Local SMTP capture for test apps, SQLite inbox, rendered/plain/header/raw inspection, attachments, validation, failure simulation, REST API and CLI examples |

### Email Sandbox

Follow the [local SMTP testing guide](tools.md#test-emails-locally). Keep QuireHut open while testing. In **Developer Tools → Email Sandbox**, choose **Start sandbox** to listen on `127.0.0.1:1025` for SMTP and `127.0.0.1:8025` for the local REST API by default. It captures every message for any recipient and never forwards mail to real recipients. Start and stop it independently of other tools; it keeps capturing while you work elsewhere in QuireHut.

The default project is ready with host `127.0.0.1` and port `1025`; generated username and password values are kept in the project and used in the setup examples. Create separate projects for separate applications. Each project has its own inbox, SMTP/API ports, optional authentication, identification colour, retention limits, routing tags, notifications and failure rules. Enable **Start automatically with QuireHut** when a project should start with the app. If a port is in use, the sandbox says so and suggests another port or stopping the other program.

Open **Connection setup** for copyable examples generated from the current settings: Laravel, PHP, Node.js, Python, Django, Ruby on Rails, .NET, WordPress, Docker and generic SMTP, plus REST API and `quirehut-cli mail` examples. **Test connection** checks the local SMTP listener. **Send sample email** sends a real message through the SMTP listener into the inbox.

The inbox shows unread and starred messages, tags, attachments, repeated-message markers, search, multiple selection, import/export, delete and clear with confirmation. Selecting a message opens Preview, Plain text, HTML source, Headers, Raw source, Attachments, Links, Checks and Developer tools. Verification codes, password-reset and activation links can be copied; EML and attachments can be saved locally. Links are never opened automatically.

**Failure simulation** can reject or delay messages by sender, recipient, subject or message count, including temporary failure, permanent rejection, recipient rejection, authentication failure, slow response, connection interruption, message size rejection, rate limiting, selected-message failure and failure followed by a successful retry. **Disable all simulations** returns the project to normal capture.

**Activity and storage** shows totals, today's count, active projects, accepted/rejected attempts, repeated messages, storage use and connection problems. Captured messages, attachments and settings stay in `email-sandbox.sqlite` under QuireHut's configuration folder and survive restarts.

Both the SMTP listener and local REST API bind to loopback addresses only (`127.0.0.1`, `::1` or `localhost`). From a terminal, `quirehut-cli mail --api http://127.0.0.1:8025 list` lists messages; `wait`, `show`, `raw`, `attachments`, `attachment`, `codes`, `clear --yes`, `attempts`, `stats`, `simulations` and `disable-simulations` are also available. Nothing is sent to the internet, blacklists are not queried, and remote images and scripts stay blocked in previews.

## Capture

Wait for the recording to finish saving before closing the tab. Cancelling discards that take. A new recording starts from the beginning.

- **Screen picture.** Press **Take a screen picture** and choose what to share when the system asks. **Save picture…** keeps it.
- **Recording.** Turn on **Record the microphone** for your voice, then **Start recording**. You can pause, stop or cancel. A recording is stored in segments and can use the free space on the disk, leaving a reserve. If the finished file cannot be saved, those segments stay so you can try again or discard that take. Save it before closing the application.
- **Picture.** **Open a picture…**, then **Annotate or redact** (use **Solid** to remove what is underneath), **Read the text**, pick a colour or measure. Choose **Area** to drag a rectangle, then save or annotate only that part.
- **On Mac**, if a request is refused, check **System Settings → Privacy & Security**. Look under **Microphone** or **Screen & System Audio Recording**. If you cancelled the request yourself, you can simply try again.
- **On Windows**, **Record only an area** lets you draw the area after choosing the screen or window, and **Record computer sound** adds what the computer plays. The page says whether that sound is really being recorded. These two are not available on macOS or Linux.
- **On Linux**, recording needs the GStreamer “bad” and “libav” plug-ins and the desktop's screen sharing. A recording can't play in the window, and needs **Repair** before trimming or converting.

## When something is missing

| Message | What to do |
| --- | --- |
| This older or rarer format can't be read | Files ending in .doc, .xls, .ppt or .odp. Save them as .docx, .xlsx or .pptx in the program they were made with |
| A language for text recognition is missing | Add its file in Settings, Text recognition |
| A video is stored as HEVC | Choose Original to copy it into another format. To convert it, record with the phone's setting for the most compatible format |
| HEIC can't be opened | The codec for HEIC is missing on this computer. Export the photo as JPG from your phone |

## Your data

Temporary results use a private folder. Recovery copies can outlive a session, depending on the tool and your settings. **Settings** can clear them now. If QuireHut closes unexpectedly, review decisions you had not saved in Data Studio are offered on Home; opening them compares the same data again and applies them. Saving an Excel or JSON report, closing the tab or turning off **Keep unfinished work** removes them. **History** lists the files you opened and saved. You can open them again, remove one, clear the list, or turn it off under **Settings**, **Privacy**. Clearing does not securely erase a disk or backups.


### Recovery and sync safety

When **Keep unfinished work** is on, Home offers individual scanned pages from an interrupted session. Open **Recent captures** for recordings. No scan or recording runs again automatically. A recording cut off before its container was finished may be unplayable. Turning recovery off clears edit and scan recovery copies.

A mirror checks that it can read the source and makes copies before deleting files. Review any skipped files or conflicts. If the folders changed, compare them again. For archives, clearing the selection means **Extract all**.

A source with only hidden files or system metadata cannot authorise deleting a mirror. Check the names and reasons in the sync preview. Deleting more than half of either folder needs separate confirmation. On the command line, review the preview before supplying `--max-deletes N` alongside both deletion confirmations.

For ambiguous reconciliation dates, choose the date order for each table. With `--date`, use `--left-dates` and `--right-dates` to specify `dmy`, `mdy` or `ymd`. Check unresolved dates before accepting the result.
