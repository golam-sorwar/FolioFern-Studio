# What QuireHut can't do yet

Check this page before an important task. Keep your original and look over the saved copy. These notes can be ahead of your version, so compare them with the [release notes](https://github.com/golam-sorwar/QuireHut/releases).

## Not available

| You may be looking for | What you can do today |
| --- | --- |
| Written answers or summaries of a document | **Ask a document** and **Key sentences** quote the document itself, with page numbers |
| Scanning directly on Windows | Scan with your scanner's own program, or take a photo, then open the file |
| Camera RAW photos | Save the photo as JPG or TIFF in another program first |
| Opening a web address | Save the page in your browser, then open the file |
| 7z archives | Unpack them with another program. ZIP and TAR work |
| Sending files between a phone and this computer | Use a cable, a memory stick or your usual service |
| Languages other than English in the menus | None yet. Your documents can be in other languages |

## PDFs

- **Editing text.** Tables are edited one cell at a time. Text that runs from top to bottom can't be edited. If a font is missing, QuireHut suggests a similar one and lets you decide.
- **Target file size.** QuireHut shrinks PDFs and pictures toward the size you enter, not as a guarantee for every file. If a PDF can't reach a tiny limit while keeping selectable text, it shows the smallest tested result and optional page-image rebuild.
- **Scanned text.** Rebuilt text uses a similar font, not the exact letters of the scan. Text over a photograph can't be rebuilt.
- **Redaction.** Redacted pages become pictures, so nothing stays hidden underneath. You can make the words searchable again.
- **Forms.** Some older forms made with special software (XFA forms) can't be filled.
- **PDF to Word, Excel or PowerPoint.** The layout is close, not identical. Check totals and doubtful cells, which are listed for you.
- **Signatures.** QuireHut checks a signature without going online. It may answer “unknown” if it needs information from the internet.
- **Copying and printing rules.** Not every PDF program respects a rule against editing or printing. Use an opening password for private files.

## Pictures and scans

- **iPhone photos (HEIC)** can be opened but not saved in that format. On Windows and Mac this depends on your system.
- **Removing a background** is a guess around hair, glass and smoke. Use the brush to correct it.
- **Enlarging** invents fine detail. Don't rely on it for faces, small print or evidence.
- **Reading text in pictures** works for printed text, not handwriting. Small, blurred or shaded text loses letters.
- **Photoshop files** open as one finished picture, without layers.
- **Icons** open at one size. Version 1.0.1 may refuse icons containing a PNG without transparency. The next release can open these when only one picture matches the selected size.

## Office files and Markdown

- **Office to PDF.** Lines and pages can break in other places. Shadows, some drawings and the newest chart types may be missing. The result names what it lost.
- **Web pages to PDF.** Background pictures and unusual layouts are left out.
- **Opening Markdown.** In 1.0.1, use **Open files…**. The next release adds **Open with** for notes in your file manager. On Linux, the portable AppImage alone may not appear in the menu. Use the setup wizard or the Debian package to add it.
- **Markdown.** Some kinds of diagrams aren't supported and appear as text. [See which ones work](diagrams.md).
- **Translation** is for understanding a text. Don't use it for contracts or medical advice without someone who reads both languages.

## Spreadsheets

- Check the date order before comparing, so 01/02 means the same in both files.
- An unclear amount such as 13,734 is listed for you to decide. It is not guessed or added to totals.
- Check currency totals yourself when amounts use several currencies.

## Video, sound and recording

- **Videos from newer phones** may use a format called HEVC. You can take out the sound or copy the video, but not convert or trim it. To avoid this, choose the most compatible format in your phone's camera settings.
- **Editing.** You can cut, join and add sound. There is no timeline with several layers.
- **Removing the background of a video** needs an evenly lit green or blue wall.
- **Recording computer sound**, or only part of the screen, is not available on Mac or Linux. It hasn't been tested on a real Windows computer.
- **On Linux**, a recording must be repaired in QuireHut before you play or edit it.

Make a short test recording before an important one.

## Copying files and running many jobs

- **Copy files safely** copies your files and their dates. Mac tags, empty folders and shortcuts are not copied.
- After a restart, an unfinished file starts again from its beginning.
- Folder rules only run while QuireHut is open.

## JSON Studio

Check suggested repairs before applying them. Changing formats can change the order of fields, number precision and how dates or empty cells are read. Only simple XML is supported. A sample cannot tell you every field a record might have. Check the result before using it.

## Developer Tools

[Code checking](developer-tools.md#check-a-picture) reads clear PNG or JPEG pictures. It can miss rotated, blurred or crowded codes. Try the printed result before using it. [Batch](developer-tools.md#plan-a-batch) saves a printable PDF. The layout shows positions. Check a printed page at actual size before using label stock.

[Log Filter](developer-tools.md#logs-env-compare) reads large files in sections. Reopen the log if it changes. Narrow your filter if the saved report would exceed the [size limit](limits.md#developer-tools). Choose the file encoding yourself for older text without a marker. Hidden values can still appear in unusual fields. [Review the result before sharing](privacy.md#what-can-remain-on-disk). An email preview can differ from a real inbox. [Email Sandbox](developer-tools.md#inspect-a-message) never delivers test messages, opens outside links or predicts which messages will reach a recipient.

## Not fully tested

- The installers for Windows and Mac passed automatic checks, but nobody has used the application there by hand yet.
- Your computer may warn about an unknown publisher at the first start. See [what to check](troubleshooting.md#the-installer-shows-a-warning).
- Real printers, scanners and screen readers still need testing.

Developers and IT can read the [technical details of these gaps](limitations-reference.md).
