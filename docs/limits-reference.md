# Limits in the code

The [everyday page](limits.md) lists the limits people meet. This one names every limit with the file and the text that sets it.

`cargo test -p ff-broker --test limits` checks that this table matches the code.

## Kinds

- **User setting:** a value somebody chose. It is never exceeded, and never applied without being shown.
- **Format limit:** the file format or its readers can't store more.
- **Safety measure:** keeps one file from using up the memory or the disk of the computer. The message says how much is needed and what to do instead.
- **Concurrency:** how much happens at the same time. All of the work is still done.
- **Display:** how much is shown at once. The rest is counted and can be reached.

## Removed

| Was | Now |
| --- | --- |
| At most 20,000 files from a folder, and the rest left out without a message | Every file |
| At most 2,000 empty pages in a new document, and 1,000 inserted | A million in one step, because of memory |
| At most 5,000 forms filled from a data file | Any number |
| 10 × 10 pages on a sheet or contact sheet | As many as leave 2 mm for each |
| Posters of at most 20 × 20 sheets | Any number |
| Search stopped at 5,000 matches without a message | 100,000, and a message beyond that |
| Pages to pictures at 1,200 DPI at most, and 16,384 pixels on a side | As much as fits in memory |
| 50 key sentences | Any number |
| Six favourites | Any number |
| 1,000% in a batch | 2,000%, as elsewhere |

## Email Sandbox

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| SMTP message up to 50 MiB | safety measure | `crates/mail/src/smtp.rs` `MAX_MESSAGE_BYTES: usize = 50 << 20` | Allow for encoded attachments and headers |
| One line of an SMTP message up to 2 MiB | safety measure | `crates/mail/src/smtp.rs` `MAX_DATA_LINE_BYTES: usize = 2 << 20` | The sender gets error 500 and the attempt is listed. Wrap long lines, as mail libraries do |
| Embedded image up to 2 MiB | safety measure | `crates/mail/src/store.rs` `MAX_INLINE_IMAGE_BYTES: usize = 2 << 20` | Use a smaller image |
| Embedded images up to 10 MiB combined | safety measure | `crates/mail/src/store.rs` `MAX_TOTAL_INLINE_BYTES: usize = 10 << 20` | Reduce image sizes |
| Up to 50 embedded images | safety measure | `crates/mail/src/store.rs` `MAX_INLINE_IMAGES: usize = 50` | Use fewer images |
| Image attachment preview up to 8 MiB | display | `crates/mail/src/store.rs` `MAX_IMAGE_PREVIEW_BYTES: usize = 8 << 20` | Save larger files separately |
| Image preview up to 10,000 pixels per side | display | `crates/mail/src/store.rs` `MAX_IMAGE_DIM: u32 = 10_000` | Reduce the dimensions |
| Image preview up to 40 megapixels | display | `crates/mail/src/store.rs` `MAX_IMAGE_PIXELS: u64 = 40_000_000` | Reduce the pixel count |
| PDF attachment preview up to 20 MiB | display | `crates/mail/src/store.rs` `MAX_PDF_PREVIEW_BYTES: usize = 20 << 20` | Save larger files separately |
| Text attachment preview up to 512 KiB | display | `crates/mail/src/store.rs` `MAX_TEXT_PREVIEW_BYTES: usize = 512 << 10` | Save to read the rest |

## Files and jobs

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| Code image input up to 8 MiB and 4 million pixels, each side 8 to 8,192 pixels | safety measure | `crates/worker/src/codes.rs` `const MAX_BYTES: u64 = 8 << 20` | Use a smaller PNG or JPEG |
| Code image inspection lists up to 32 results | display | `crates/worker/src/codes.rs` `.take(32)` | Check a smaller region |
| Log sections target 256 KiB or 2,000 lines. A complete event must fit in 1 MiB | safety measure | `crates/worker/src/text_files.rs` `const MAX_RECORD: usize = 1 << 20` | Split oversized events. Section boundaries keep recognised stack frames together |
| Text input and decoded UTF-8 up to 2 MiB. Encoded output up to 8 MiB including the mark | safety measure | `crates/worker/src/text_files.rs` `data.len() > 8 << 20` | Use smaller source files or filter logs before export |
| Printable batches up to 500 records, 1–100 copies each, 5,000 labels and 250 pages | safety measure | `crates/convert/src/devtools/labels.rs` `const MAX_LABELS: usize = 5000` | Split large batches. A single-line caption must fit at 6 pt or larger and contain at most 128 characters |
| Sheet sides 50–500 mm, 1–50 rows or columns, margins and gaps 0–250 mm, cells at least 10 mm per side | safety measure | `crates/convert/src/devtools/labels.rs` `module < 0.2` | Enlarge cells to keep each module at least 0.2 mm. The payload must fit its code type and 4,096 bytes |
| Code batch preview checks 500 records and accepts up to 2 million characters | safety measure | `apps/desktop/src/lib/devtools/codes.ts` `parseBatchInput` | Split the list and check the row count |
| Regex pattern up to 512 characters, input up to 1 million characters, 200 matches, 2 seconds | safety measure | `apps/desktop/src/lib/regex.ts` `testRegexBounded` and `lookRegex` | Simplify the pattern or use a shorter excerpt |
| JSON Studio reads 2 MiB of UTF-8 text per input and saves up to 8 MiB | safety measure | `crates/worker/src/tools.rs` `text.len() > 2 << 20` | Choose a smaller source or selection |
| JSON Studio indexes 100,000 values, with at most 256 container levels | safety measure | `apps/desktop/src/lib/studio/document.ts` and `apps/desktop/src/lib/exact_json.ts` | Select a smaller document. XML is limited to 128 levels |
| Table and CSV accept 250,000 cells. Table shows up to 1,024 columns | safety measure | `apps/desktop/src/lib/studio/transform.ts` | Choose fewer columns or records |
| Repair reviews 131,072 text units. Schema input accepts 65,536 text units and 64 nested levels | safety measure | `apps/desktop/src/lib/studio/document.ts` and `schema.ts` | Use a smaller selection. Units are UTF-16 code units |
| Tree pages contain 180 nodes. Graph pages contain 60 plus ancestors, up to 320 in total | display | `apps/desktop/src/components/studio/Explorer.vue` | Narrow the search or open another page |
| One input file: 2 GB | safety measure | `crates/worker/src/pipeline.rs` `const FILE_LIMIT: u64 = 2 << 30` | A PDF or picture is held in memory while it changes. Split the file first |
| Memory of one task on Linux: 6 GB of addresses | safety measure | `crates/worker/src/sandbox.rs` `const ADDRESS_SPACE: u64 = 6 << 30` | A damaged file ends its own task, not the application |
| Memory of one task on Windows: 4 GB | safety measure | `crates/jobs/src/process.rs` `const MEMORY: usize = 4 << 30` | The same |
| Tasks at the same time: 1, 2 or up to 6 | concurrency | `crates/jobs/src/profile.rs` `(c.cores / 2).clamp(2, 6)` | Settings, then Speed. Any number of files can wait |
| A request of an open document: 30 minutes | safety measure | `crates/jobs/src/viewer.rs` `const LONG: u64 = 30 * 60_000` | Ends a stuck reader. Tasks in the queue have no time limit |
| Drawing a page: 2 minutes | safety measure | `crates/jobs/src/viewer.rs` `const HANG: u64 = 120_000` | The same |
| Structured comparison reports fit the same 64 MiB message budget | safety measure | `crates/core/src/protocol.rs` `pub const JSON_LIMIT: u32 = 64 << 20;` | Report an oversized reply before sending it |
| A message between processes: 64 MiB of text, 1 GiB of pixels | safety measure | `crates/core/src/protocol.rs` `j > JSON_LIMIT \|\| d > LIMIT` | A broken worker can't fill the memory |
| Files in one safe copy: 1,000,000 | safety measure | `crates/export/src/transfer.rs` `const MOST: usize = 1_000_000` | The list is held in memory. Copy part of the folder |
| Folders inside each other in a safe copy: 100 | safety measure | `crates/export/src/transfer.rs` `const DEPTH: usize = 100` | Deeper ones are named and left out. Copy the inner folder on its own |
| Entries named as left out: 1,000 | safety measure | `crates/export/src/transfer.rs` `const NAMED: usize = 1000` | The others are counted |
| Space that stays free for temporary files: 32 MB | safety measure | `crates/jobs/src/queue.rs` `const SPARE: u64 = 32 << 20` | A full system disk troubles every program |
| Numbered copies of one name: 100,000 | safety measure | `crates/export/src/publish.rs` `for k in 1..100_000` | Ends a search for a free name. Choose another folder |
| Length of a file name: 200 bytes and the ending | format limit | `crates/export/src/names.rs` `while s.len() > 200` | File systems allow 255 bytes |
| A recipe file: 1 MB | safety measure | `crates/core/src/recipe.rs` `json.len() > 1 << 20` | Recipes come from other people. A normal one has about 1 KB |
| Settings and folder rules: 4 MB | safety measure | `crates/broker/src/settings.rs` `read_up_to(path, 4 << 20)` | A damaged file can't stop the start |
| Recipe name: 80 bytes | format limit | `crates/broker/src/settings.rs` `n.len() > 80` | It becomes a file name |
| Rows of a list drawn at first: 150 | display | `apps/desktop/src/lib/some.ts` `const PORTION = 150` | More are drawn while scrolling, and every file is worked on |
| History: 200 files | display | `crates/broker/src/history.rs` `MOST` | A private list that can be cleared or turned off |

## PDF

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| New pages in one step: 1,000,000 | safety measure | `crates/pdf/src/pages.rs` `const NEW_PAGES: usize = 1_000_000` | About 1 GB of memory. Repeat the step for more |
| Page width and height: 3 to 14,400 points | format limit | `crates/pdf/src/pages.rs` `(3.0..=14_400.0).contains(&w)` | Readers refuse larger pages |
| Pages of a document: 2,000,000 | safety measure | `crates/pdf/src/doc.rs` `seen.len() > 2_000_000` | A page tree that refers to itself never ends |
| One stream after unpacking: 512 MB | safety measure | `crates/pdf/src/doc.rs` `STREAM_LIMIT: usize = 512 << 20` | A small file can unpack to a huge one |
| Steps to read one page: 5,000,000 | safety measure | `crates/pdf/src/walk.rs` `budget: 5_000_000` | Forms can contain each other |
| Shapes looked at for tables: 1,500 | safety measure | `crates/pdf/src/block.rs` `const MOST_SHAPES: usize = 1500` | Maps have more, and no tables. Their text stays editable |
| Letters in one paragraph: 100,000 | safety measure | `crates/pdf/src/reflow.rs` `text.chars().count() > 100_000` | Setting a paragraph takes longer than it is long |
| One drawn page: 1,536 MB | safety measure | `crates/pdf/src/render.rs` `const PIXELS_MIB: u64 = 1536` | A4 at more than 2,000 DPI. Choose a lower resolution |
| Redaction: 72 to 600 DPI | safety measure | `crates/pdf/src/redact.rs` `(72.0..=600.0).contains(&dpi)` | Every page becomes a picture and is read again |
| Password: 127 bytes | format limit | `crates/pdf/src/protect.rs` `user.len() > 127` | AES-256 in PDF 2.0 |
| Letters in a form field | format limit | `crates/pdf/src/forms.rs` `holds at most {n} characters` | Set by the author of the form |
| Text size: 1 to 1,000 points | safety measure | `crates/pdf/src/draw.rs` `(1.0..=1000.0).contains(&size)` | Larger letters leave the page |
| Matches of a search: 100,000 | safety measure | `crates/worker/src/view.rs` `const MOST_HITS: usize = 100_000` | They travel in one message. Search for a longer text |
| A drawn part of a page: 4,096 pixels | display | `crates/worker/src/view.rs` `w > 4096 \|\| h > 4096` | The page is put together from parts, at any zoom |
| Steps kept ready for undo: 6 | display | `crates/worker/src/view.rs` `const SNAPSHOTS: usize = 6` | Earlier steps take longer. None is lost |

## Pictures

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| Pixels in memory: 1,536 MB | safety measure | `crates/imaging/src/lib.rs` `DEFAULT_BUDGET_MIB: u64 = 1536` | About 400 megapixels. Small files can claim to be huge |
| WebP: 16,383 pixels on a side | format limit | `crates/imaging/src/codec.rs` `at most 16383 pixels` | Choose another format |
| JPG: 65,500 pixels on a side | format limit | `crates/imaging/src/codec.rs` `at most 65500 pixels` | Choose PNG or TIFF |
| Enlarging: 2,000% | safety measure | `crates/imaging/src/geometry.rs` `above 0 and at most 2000` | Give the size in pixels instead |
| Print density: 1 to 10,000 PPI | format limit | `crates/imaging/src/lib.rs` `(1.0..=10_000.0).contains(ppi)` | Stored as a small whole number |
| Quality: 1 to 100 | format limit | `crates/imaging/src/solve.rs` `quality must be 1 to 100` | The scale of the formats |
| Largest file, lowest quality | user setting | `crates/imaging/src/solve.rs` `b.len() as u64 <= max` | Never exceeded. The result fails instead, with the smallest size reached |

## Conversion

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| An Office file after unpacking: 2 GB | safety measure | `crates/convert/src/office.rs` `total > 2 << 30` | A small archive can unpack to a huge one |
| A data file for forms: 64 MB | safety measure | `crates/convert/src/formdata.rs` `const LIMIT: usize = 64 << 20` | About a million rows. Split the file |
| Digits of a number in Excel: 15 | format limit | `crates/convert/src/values.rs` `whole.len() + part.len() > 15` | Longer ones stay text, so none is rounded |
| Name of a sheet in Excel: 31 letters | format limit | `crates/convert/src/ooxml.rs` `.take(31)` | Excel refuses more |
| Sentences compared with each other: 3,000 | safety measure | `crates/convert/src/digest.rs` `const COMPARED: usize = 3000` | Longer documents are compared by an even spread, and the result says so |
