# Tool guides

On **Home**, search for a tool by the name in bold. With a document open, press **Ctrl+K** (**⌘K** on Mac). Check which file is selected before you start. [Find a saved result](help.md#save-and-find-a-copy) or [check a file format](formats.md).

[PDFs and forms](#pdfs-and-forms) · [Pictures and scans](#pictures-and-scans) · [Markdown](#markdown-studio) · [Spreadsheets](#data-studio) · [Video and audio](#capture-and-media) · [Email Sandbox](#test-emails-locally) · [Files and automation](#files-and-automation)

## PDFs and forms

To correct a sentence, [edit a paragraph in the PDF](help.md#change-what-is-already-on-the-page). Compare the saved copy with the original, especially line endings, page breaks and fonts.

### Compress a PDF to 500 KB

For a portal with an upload limit, start with the original PDF and the exact limit in the instructions.

1. Open **Compress PDF** and add the file. Set **Compression** to **Custom target size**.
2. Under **Size limit**, choose **500 KB**. Choose **At most** if 500 KB is allowed or **Under** for a strict limit.
3. Choose **Compress**. Check the measured size, then choose **Save as…** and reopen the copy to check the small print.

If no result fits, review **What you can do**. [Rebuilding pages as images](help.md#compress-a-pdf) can remove links, form fields and searchable text.

### Fill and sign a PDF

Use an unsigned PDF with fillable fields. Check whether the recipient accepts a visible signature.

1. Open the PDF and select **Fill & Sign → Fill in**. Type directly in the fields. Use **Tab** to move between them.
2. Review missing answers and choose **Apply** with the number of entries shown.
3. Choose **Add a visual signature or initials**, then **Draw or type visual mark**. Draw or type your signature and select **Use signature**.
4. Drag a box where the mark belongs. Choose **Add to page**, then **Save a copy**. Reopen it to check the answers and signature.

A visible mark cannot verify identity. If the recipient requires a digital signature, use [Sign with a certificate](help.md#passwords-and-signatures) on the final document. XFA forms cannot be filled here.

For repeated forms, [fill many copies from a spreadsheet](help.md#fill-many-forms-from-a-spreadsheet).

![The Name and Email columns mapped to fields for four copies of a PDF form](screenshots/forms.webp)

### Merge PDFs

Combine two or more PDFs into one file, for example a cover letter followed by supporting documents.

1. Open **Merge** and select **Choose files**.
2. Drag the files or use the up and down arrows to put them in order. Leave **Start each file on a front page** off to avoid extra blank pages.
3. Choose **Merge**, then **Save as…**. Open the combined PDF and check the page order.

Keep digitally signed originals. Their signatures do not authenticate the combined file. To reorder individual pages, use [Pages in the PDF editor](help.md#edit-a-pdf).

### Convert a PDF table to Excel

Start with a PDF containing selectable text. For a scanned statement, [recognise the text first](#make-a-scan-searchable).

1. Open **Choose tables in a PDF**, add the file and choose **Find tables**.
2. If the table is missing, choose **Mark a table**. Check **Columns** and **Rows** and drag misplaced lines to the cell boundaries.
3. Choose **Create Excel file** and save the workbook. Compare its rows and totals against the PDF.

Check warnings and the **To check** sheet for missing text or uncertain cells. For automatic extraction across pages, try [PDF to Excel for bank statements](help.md#bank-statements-to-excel).

## Pictures and scans

### Make a scan searchable

For a PDF of printed pages, try selecting text on each page. A file can contain both typed pages and scans.

1. Open **Recognise text** and add the PDF, even if the tool was not suggested.
2. Select **Languages in the document**. Leave **Redo earlier recognition** off to work on pages missing text.
3. Choose **Recognise text**, then **Save as…**. Open the new PDF and search for a word you can see on a scanned page.

Recognition can misread names and numbers. [Check recognised text](help.md#recognise-text-in-scans) before relying on it. For a phone photo, [straighten the page](help.md#turn-a-phone-photo-into-a-clean-page) first.

![Four corner handles around a photographed page before straightening](screenshots/scan.webp)

### Resize an image

For an exact pixel size, such as a 1200 × 630 banner, start with a photo large enough to crop.

1. Open **Resize image**, select the photo and choose **px**.
2. If the dimensions change together, select the link between **Width** and **Height** to unlock them. Enter both dimensions.
3. Choose **Fill and crop** to trim the edges or **Add borders** to keep the whole picture. Check the preview and choose **Save a copy**.

**Fit inside** can leave one side smaller. For offline image compression without changing dimensions, use [Compress image](help.md#compress-a-picture).

### Prepare an application photo

Check the form's rules for framing, dimensions, format and file size. For a square JPG under 200 KB, use a clear portrait.

1. Open the photo in **Resize image**. Under **Ready-made sizes**, choose **ID photo upload, 600 × 600 px JPG under 200 KB**.
2. Check the crop. Under **Export**, confirm the format and **Size limit**. Changing the format clears the limit.
3. Choose **Save a copy**. Check that the JPG is 600 × 600 pixels and below 200 KB before submitting it.

The website decides whether to accept the photo. For different rules or several files, try [Prepare for upload](help.md#meet-the-rules-of-an-upload-form).

## Markdown Studio

[Write and preview Markdown](help.md#markdown-studio) alongside a table or [diagram](diagrams.md).

![Garden plan in Markdown beside a preview of its table and flowchart](screenshots/markdown.webp)

### Convert Markdown to PDF

To share a report, gather the Markdown file and any pictures or data files it uses.

1. Open **Markdown to PDF**, add the source file and set **Make** to **PDF**.
2. Under **Pictures and sources the files refer to**, select the local files the report needs. Choose the **Paper size**.
3. Choose **Convert to PDF** and review any warnings. Choose **Save as…** and check the page breaks and pictures in the PDF.

Remote images are not fetched. If a drawing appears as source text, check [supported diagram syntax](diagrams.md) and [export settings](help.md#markdown-to-pdf).

## Data Studio

### Compare spreadsheets offline

To find changed or missing orders, use two Excel or CSV files with a shared order number column.

1. Open **Data Studio**. Use **Choose left file** for the earlier list and **Choose right file** for the newer one.
2. Choose **Match columns**. Pair the order number columns and tick **Key** for that row. Check the other column pairs.
3. Select **Compare tables**. Review changed rows and orders found on only one side. Resolve duplicate keys against the originals.
4. Choose **Save results → Save Excel workbook** to keep a report with your review decisions.

A repeated key can make a match uncertain. Check date order and currency units in both sources before relying on [the comparison](help.md#data-studio).

![Data Studio showing a changed payment and orders found on just one side](screenshots/data-studio.webp)

## Capture and media

[Capture a screenshot](help.md#capture-and-record) or record a short test before a walkthrough. Play it back to check framing and sound. [Recording support](help.md#capture) varies by system.

![Inspecting a screenshot with the colour picker in Capture and record](screenshots/capture.webp)

### Convert video or extract audio

Use a video with a sound track, such as an MP4 recording.

1. Open **Convert and compress video** for another video format or **Convert and extract audio** for sound alone. Add the recording.
2. Under **Save as**, choose a format such as WebM for video or MP3 for audio. Check which tracks will be included.
3. Select **Process video** or **Process audio**, then **Save as…**. Play the new file to check the result.

For HEVC input, you can extract audio or copy compatible tracks with **Original**. [Check the format limits](formats.md#video-and-sound) before trimming or converting.

## Developer Tools

### Test emails locally

Use a development app on the same computer to preview messages without delivery to real recipients.

1. Open **Developer Tools → Email Sandbox**. Select the project and choose **Start sandbox**. Leave QuireHut running.
2. Under **Connection setup**, use the SMTP settings shown for your test app. The default is `127.0.0.1` on port `1025`. Use plain SMTP without TLS or STARTTLS.
3. Trigger a message in your test app. Open **Inbox** and inspect the captured message. If it is missing, try **Send sample email** in **Connection setup** to check the sandbox.
4. Choose **Stop sandbox** when finished. Remove test messages you no longer need.

Use made-up data. Messages persist locally and other local programs can reach the API while it runs. [Explore Email Sandbox settings and failure simulations](help.md#email-sandbox).

[Format JSON or generate types](help.md#developer-tools) from sample data.

![A JSON object beside generated TypeScript in Developer Tools](screenshots/developer-tools.webp)

## Files and automation

[Preview changes to files](help.md#files) before renaming or copying. Try a [batch operation](help.md#many-files) on a small sample. Save a recipe for repeated work or run it from the [command line](cli.md).

![The original filenames and proposed names before a batch rename](screenshots/files.webp)
