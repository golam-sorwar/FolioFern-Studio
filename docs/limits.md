# File limits

QuireHut has no quotas. Nothing is counted, sold or unlocked. The limits below protect your computer from very large or damaged files, or come from the file format itself. When you reach one, a message says what happened and what to do.

## Files and folders

| What | Limit | If you need more |
| --- | --- | --- |
| One file | 2 GB | Split the file first |
| Files in a batch | No limit | – |
| Files in one safe copy | 1 million | Copy part of the folder, then the rest |
| Folders inside folders in a safe copy | 100 levels | Copy the inner folder on its own |
| Files kept in History | The last 200 | Your saved files stay where they are |

Large batches wait their turn. **Settings → General → Speed** decides how many files are worked on at once.

## JSON Studio

Use a text file up to 2,097,152 bytes with at most 100,000 values. For a larger file, work on a smaller part. The table and a CSV file fit up to 250,000 cells. A saved result can be up to 8,388,608 bytes.

[Open the JSON Studio guide](developer-tools.md#json-studio)

## Developer Tools

- [Text & Encoding](developer-tools.md#text-encoding) opens up to 2,097,152 bytes, both before and after the text is read as UTF-8. Text saves and filtered reports are limited to 8,388,608 bytes.
- [Log Filter](developer-tools.md#logs-env-compare) opens larger files in sections. An event with its stack must fit in 1,048,576 bytes. The event list shows 200 results at a time.
- [Regex](developer-tools.md#dev-utilities) accepts a pattern up to 512 characters and searches the first million characters. It lists up to 200 matches. If it stops after two seconds, shorten the search.
- [Check image](developer-tools.md#check-a-picture) accepts a PNG or JPEG up to 8,388,608 bytes and 4 million pixels. Each side must be between 8 and 8,192 pixels. Up to 32 results are shown. Crop around a code if the picture is too large.
- [Batch](developer-tools.md#plan-a-batch) checks up to 500 records in at most 2 million characters. Split larger lists before export. A PDF holds up to 5,000 labels on up to 250 pages. Each record allows 1 to 100 copies and a single line of up to 128 characters for its caption. Each side of the paper can be 50 to 500 mm. Use up to 50 rows and 50 columns, with at least 10 mm on each side of a cell.

## Email Sandbox

One test message can be up to 52,428,800 bytes, including the message text and encoded attachments. The saved files can be smaller than the message that carried them. A message with a single line longer than 2,097,152 bytes is refused with an error your app can read.

Picture previews accept up to 8,388,608 bytes and PDF previews up to 20,971,520 bytes. Long text previews show the first 524,288 bytes. If a preview is unavailable, you can still save the attachment. [Inspect a message](developer-tools.md#inspect-a-message)

## PDFs

| What | Limit | If you need more |
| --- | --- | --- |
| Blank pages added in one step | 1 million | Repeat the step |
| Page width or height | About 5 metres | PDF readers refuse larger pages |
| Password length | 127 characters, fewer with accents or symbols | Choose a shorter password |
| Sharpness of redacted pages | 72 to 600 DPI | 300 DPI is enough for most printing |
| Search results shown | 100,000 | Search for a longer word or phrase |
| Letters in a form field | Set by whoever made the form | Ask them for a larger field |

## Pictures

| What | Limit | If you need more |
| --- | --- | --- |
| Picture size | About 400 megapixels | Make the picture smaller first |
| Longest side of a WebP | 16,383 pixels | Save as PNG or JPG |
| Longest side of a JPG | 65,500 pixels | Save as PNG or TIFF |
| Enlarging by percentage | 20 times the size | Enter the size in pixels |

A **Largest file allowed** that you set is never exceeded. If a picture can't be made that small, QuireHut tells you the smallest size it reached.

## Office files, spreadsheets and Markdown

| What | Limit | If you need more |
| --- | --- | --- |
| Spreadsheet used to fill forms | 64 MB, about a million rows | Split the file |
| Long numbers in Excel | 15 digits | Longer ones are kept as text, so no digit is lost |
| Name of an Excel sheet | 31 letters | The name is shortened |
| Markdown document | 32 MB | Divide it into chapters |

If a file still doesn't open, see [troubleshooting](troubleshooting.md) or [what QuireHut can't do yet](limitations.md).
