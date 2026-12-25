---
outline: 2
---

# Developer Tools {#developer-tools-and-email-sandbox}

Open **All tools → Developer Tools**. Choose a tool from the list or type a task such as **Base64** or **cron** in **Search tools**. The eight shortcuts below follow the app’s order. The two text shortcuts share one set of tabs. Logs, settings, browser recordings and tokens share another. Switch tabs to return to a draft.

This guide follows the development build. If your copy has **Structured Data** and **Code from JSON** as separate tools, those tasks now share [JSON Studio](#json-studio). Check the [release notes](https://github.com/golam-sorwar/QuireHut/releases) for your version.

**Expand workspace** in the top right gives the current tool the whole window. **Restore workspace** or Escape brings back the list without losing your input or the open email. If a dialog or search box is open, close it first. Hover over a compact toolbar button to see its name.

Try **Load example** before pasting your own data. It replaces the example fields. In Email Sandbox, use [Send sample email](#test-emails-locally) instead. Copy and save are manual. Check the output for private information before sharing it.

## JSON Studio {#json-studio}

JSON Studio combines **Structured Data** and **Code from JSON**. Choose **Load example** to explore two orders. For your own data, paste into **Input**, drop one UTF-8 file or choose **Open**. Switch views to work on the same data. The original stays on the left until you edit it or choose **Use as input**.

![JSON Studio with the eight tools in the sidebar and an order formatted beside its source](screenshots/json-studio.png)

### Format and check JSON

1. Choose **Format → Beautify** and set the indentation. Try **Compact** for fewer lines or **Minify** to remove spacing. Key order, repeated names and number spellings such as `1.00` are preserved by default.
2. Open **Options** to sort keys, keep short arrays on one line, change Unicode escaping or choose line endings. Turn off **Live** and choose **Process** to run on demand.
3. For a syntax error, inspect the first reported line and column. If **Review fixes** appears, compare the proposal with your input before choosing **Apply fixes**. **Undo** restores the previous input after an applied change.
4. Choose **Copy** or **Save…** on the result. **Copy input** takes the source instead. Save work you need before closing the tab. Only appearance preferences are remembered.

To check the shape of the data, paste a local JSON Schema under **Format → Options**. The supported draft 2020-12 rules are `type`, `properties`, `required`, `items` and boolean `additionalProperties`. Unsupported rules and references stop the check.

### Explore, edit or export a selection

- **Tree** and **Graph** share a selection. Search for a key or value, then select it to find the source. Copy its value, JSON Pointer or path. Repeated names can share the same path. Choose **Edit**, enter a JSON value and review the result of **Apply edit**.
- **Table** works on records. With the example loaded, filter for `Luna`. Click a heading to sort, then hide any columns you want to leave out. **Copy** and **Save…** export the visible columns of matching rows as CSV. Filtering searches hidden columns too.
- **Generate Code** uses the whole input, or choose **Generate from selection** on a record or array. Use the × beside the path to return to the full input.

### Compare two versions

In **Compare**, put the second document in **Compare against JSON**. Try `{"qty":1}` and `{"qty":1.0}`. **Semantic** treats the numbers as equal and ignores object key order. **As written** shows the spelling change. Its whitespace option ignores spacing outside strings.

Arrays normally compare in order. If records move, set **Match arrays by** to a unique field such as `id`. With no matching field, semantic comparison can export a JSON Patch that replaces the entire root. Review the scope before using it.

### Convert formats or generate code

**Convert** supports YAML, TOML, simple XML, CSV and JSON Lines. Choose the format and check the direction arrow. **Use as input** moves the result to the editor and reverses the direction. CSV options include the delimiter, header, flattened objects and text for null values. Imported CSV fields are strings. Spreadsheet formulas get a protective apostrophe on export.

Check numbers, dates and key order after YAML or TOML conversion. XML import drops the root name and comments and groups repeated tags into arrays. Namespaces, mixed content and attributes other than `type` are unsupported.

**Generate Code** offers TypeScript, Dart, PHP, SQL, JSON Schema, Python, Go, Rust, C#, Java, Kotlin and Swift. **Options** changes with the target. For example, choose nested models for TypeScript or Dart, a PHP namespace, or a SQL dialect and statement type. Swift accepts flat records of scalar values. Check optional fields, large numbers and database constraints. QuireHut infers from your sample and never runs the generated code.

Use the [JSON Studio shortcuts](shortcuts.md#developer-tools) to find and replace, jump to a line, beautify, process or save. Drag the divider or focus it and use the arrow keys to resize the panes.

[JSON Studio file limits](limits.md#json-studio) · [All Developer Tools](#other-tools)

## Text & Encoding {#text-encoding}

Choose **Transform → Base64**. Paste `Hello`, choose **Encode** and check for `SGVsbG8=`. Choose **Use as input** to decode the result, or **Undo** to return to the original. Base64 is reversible. Keep private details out of shared examples.

- **Open** reads a [text file](limits.md#developer-tools). Under **Options → Open as**, choose **Auto · Unicode** for UTF-8 or a file with a UTF-16 byte order mark. For unmarked UTF-16, choose LE or BE. For older files, try Windows-1252 or ISO-8859-1. Reopen after changing the setting. Turn off **Live** to edit without refreshing the result. Choose **Process** before copying or saving. **Options** includes padding, line wrapping and strict error handling for Base64. Choose the standard or URL-safe alphabet beside the direction.
- **Convert a file’s encoding** — Open a file and check accented letters and punctuation. Under **Options → Save as**, choose the destination encoding. **Save input as…** saves the source text without applying the transformation. **Save…** on the output saves the processed result. For Unicode you can choose a byte order mark. It starts on for UTF-16. If a character cannot be represented, the save stops. Choose UTF-8 to keep it.
- **URL** encodes a single value. Try `tea & cake` to get `tea%20%26%20cake`. Use **Form +** for form fields or **Query round-trip** for repeated keys, blank values and fragments.
- **HTML entities** handles escaped characters as plain text. **Unicode** shows code points and hidden characters. Review changes before applying a different normalization form. **Case**, **Escape** and **Statistics** help with naming, string literals and counts.
- **Lines** can trim spaces, remove empty lines, sort and remove duplicates. Paste `pear`, `apple` and `pear` on separate lines. Choose **Sort A→Z** and **Keep first** for two distinct lines.
- **Add step** collects transformations. Choose **Pipeline** to review and reorder the steps. If one fails, correct it before continuing. **Save preset…** saves the settings separately from the input. Use **Load preset…** to repeat the process on another list.

![The Lines tab sorts seven lines and removes two duplicates while keeping the input visible](screenshots/developer-lines.png)

[All Developer Tools](#other-tools)

## Dev Utilities {#dev-utilities}

Use the tabs above the input to move between these utilities and [Text & Encoding](#text-encoding). **Clear** affects the active utility. Selecting another tab keeps its draft.

- **Regex** — Try `order-(\d+)` with `order-42 order-73`. Select the second match to inspect `73`. Enter `id:$1` to preview a replacement before **Apply**. Read any [search limit](limits.md#developer-tools) notice before relying on the result.
- **UUID** — Choose random **v4** or time-ordered **v7**, set a count from 1 to 500 and choose **Generate**. Changing uppercase, hyphens or the output format keeps the same IDs. Copy one or save the list as text, CSV or JSON.
- **Unix Time** — Try `1735689600` in seconds or `1735689600000` in milliseconds. Both give midnight UTC on 1 January 2025. Choose a time zone to check the local date. **Batch** takes one value per line. Check warnings for skipped or repeated local times when the clocks change.
- **Cron** — Enter `0 9 * * 1-5` for weekday mornings at nine. Check the next runs in your chosen time zone. If you restrict both the day of the month and the weekday, either can match. The preview never schedules a job.

[All Developer Tools](#other-tools)

## Logs & .env Compare {#logs-env-compare}

Choose **Log Filter** or **.env Compare**. The same row also opens [HAR Inspector and JWT Decoder](#har-jwt-inspector).

- **Log Filter** — Paste a short excerpt or open large logs directly. Choose the file encoding beside **Open**. Auto reads UTF-8 and recognises UTF-16 with a byte order mark. Pick a level and enter a search term. **Options** lets you narrow the time range and include entries without a time. Browse matching events in groups of 200. **Fold repeats** groups similar messages. Use **Raw lines** for context or **Copy masked JSON** for the selected event. For pasted text, **Copy** and **Save…** use the filtered report.
- **Read a large file** — The read-only input shows one section at a time. The position bar shows the first line and how far you have read. Use **Next section**, **Previous section** or **First**. **Find next match** searches later sections using the current filters. **Stop** keeps the displayed section. Reopen a file if it changes on disk. Use **Clear** to return to pasting.
- **Choose the report scope** — **Copy section** and **Save section…** cover all matches in the current section, including other event pages. **Save all matches…** scans the whole file from the beginning and saves a masked UTF-8 report. If the [report limit](limits.md#developer-tools) is reached, narrow the filter or save sections separately.
- **.env Compare** — Enter `PORT=3000` under **Baseline** and `PORT=4000` under **Compare with**. Choose **Changed** to see the difference. **Swap** reverses the comparison. Review duplicate keys and parsing warnings. The status filter changes the table. The masked report includes all compared keys. Use **Keys template** for names without values.

![A UTF-16 log filtered to show an error and its stack frame near the end of the file](screenshots/developer-log-file.png)

![The settings comparison shows changed, added, removed and unchanged keys for two example environments](screenshots/developer-settings.png)

**Before sharing** — Source text can contain private details. In the development build, **Reveal locally** affects the result on screen. Copy and Save still mask recognised secrets. Add custom sensitive names under **Options**. Older builds can include revealed values in the output. Turn reveal off and check the actual report for private paths, identifiers and unusual fields.

[All Developer Tools](#other-tools)

## HAR & JWT Inspector {#har-jwt-inspector}

**HAR Inspector** reads a local browser recording without repeating its requests. Choose **Load example**, then filter for failed requests. Select a row to inspect the address, headers, query, request, response or recorded timing. **Options** changes the sort order. **Compare** accepts a second recording. A missing duration is unknown. A hidden or omitted body may leave little to inspect.

**Copy** and **Save…** always produce the masked report for **all requests**, including other pages and filtered-out entries. Review it before sharing. The [command line](cli.md#compare-and-inspect-files) also creates masked reports.

**JWT Decoder** displays the stated algorithm, issuer, subject, audience and times. **Show token** temporarily exposes the original text. Leave it off when sharing your screen. **Open timestamp** takes the stated expiry to **Unix Time** in seconds. Use **Restore previous input** to return to the earlier time and unit.

Decoding does **not** check the signature. Dates do not prove a claim is genuine. Copied and saved claims may identify people. Use the sample when testing.

[All Developer Tools](#other-tools)

## Design & Web Helpers {#design-web-helpers}

- **Color** accepts HEX, RGB and HSL. Inspect the converted values, including OKLCH, and send a shade to **WCAG Contrast**. Pick a backdrop for transparent colors. Review the ratio and suggested foreground before choosing **Apply**.
- **Gradient** previews linear, radial or conic backgrounds. Add a stop, change its position or opacity and copy the CSS.
- **CSS Units** uses your root, parent and viewport sizes. With a 16 px root and a 20 px parent, 24 px gives 1.5 rem and 1.2 em.
- **HTML Preview** — Choose **Load example** or paste a snippet. Try **Mobile**, **Tablet**, **Desktop** or a custom width. Turn on **Compare** for a second width. Adjust the zoom and try **Dark** or **Images**. Remote resources stay blocked.
- Use **Text**, **HTML Source**, **HTML Check** and **Tech Info** to inspect content and warnings. Separate CSS affects the preview only. **Copy** and **Save…** use the sanitized HTML. Open [Email Sandbox](#email-sandbox) to inspect a captured message. Email apps can display the same content differently.

![Gradient controls beside a preview and the generated CSS for three color stops](screenshots/developer-gradient.png)

[All Developer Tools](#other-tools)

## Email Sandbox {#email-sandbox}

Capture messages from a development app on this computer. The sandbox accepts mail for any recipient and never forwards it. Use made-up addresses and content. Messages and attachments stay on disk after you stop capture.

The four buttons at the top open **Inbox**, **Connection setup**, **Failure simulation** and **Activity and storage**. Hover over each icon to see its name.

[Start a test](#test-emails-locally) · [Inspect a message](#inspect-a-message) · [Test retries](#test-retries) · [Projects and storage](#mail-projects) · [Troubleshooting](#mail-troubleshooting)

### Test emails locally {#test-emails-locally}

1. Open **All tools → Developer Tools → Email Sandbox**. Use the default project or select an existing one. Choose **Start** and check that **SMTP** shows **Running**.
2. Open **Connection setup**. Under **Verify with a synthetic sample**, choose **Send sample email**. Open **Inbox** and look for **QuireHut sample email**. This confirms that the sandbox can capture mail before you change your app.
3. Return to **Connection setup → Copy configuration**. Choose your framework under **Setup for** and select **Copy configuration**. Apply it only to your local test app. If you enabled SMTP authentication, use **Copy with credentials** and keep the result private.
4. Trigger a different message in your app, such as a password reset for `you@example.test`. Find it in **Inbox** and [inspect the message](#inspect-a-message). The built-in sample alone cannot confirm your app's settings.
5. Keep QuireHut running while you test. Choose **Stop** when finished. You can also start or stop SMTP and the API separately in **Connection setup**.

| Default setting | Value |
| --- | --- |
| SMTP host and port | `127.0.0.1` on `1025` |
| Encryption | Plain SMTP. Turn off TLS and STARTTLS for this local connection. |
| SMTP authentication | Off unless enabled in **Project settings** |
| Local REST API | `http://127.0.0.1:8025` when enabled and running |

Use the addresses shown for your project if they differ. Examples use saved settings. Choose **Save and apply** after edits. Setup includes Laravel, PHP, Node.js, Python, Django, Ruby on Rails, .NET, WordPress, Docker and generic SMTP.

**Local access matters.** Both services listen only on loopback. The REST API has no separate token. Other local programs can read or change mail while it runs, even with SMTP authentication enabled. Turn off **Enable local REST API** if you only need SMTP.

[All Developer Tools](#other-tools) · [Run a sandbox from the command line](cli.md#inspect-local-test-email)

### Inspect a message {#inspect-a-message}

Search the inbox or filter by **Unread** or **Starred**. A **Repeated** marker helps identify duplicate sends. To compare two deliveries, choose **Select emails**, tick two messages and choose **Compare two messages**. On a narrow window, **Back to inbox** returns to the list.

Open a message and choose **Expand workspace** to compare widths without losing the selection. Comparing two widths shows the **same email** at two sizes. Comparing two messages checks **different deliveries**.

![An expanded Email Sandbox showing the same sample email at 1024 and 375 pixels](screenshots/email-sandbox.png)

| Reader tab | What to look for |
| --- | --- |
| HTML | Check the layout at desktop and mobile widths. Compare widths, change zoom or try the dark preview. Remote images and scripts stay blocked. Embedded images are optional. |
| Text | Check the plain-text alternative and whether the instructions make sense without pictures. |
| Source | Inspect the HTML markup behind the preview. |
| Headers | Compare the SMTP transaction with the message headers. A Bcc marker identifies a recipient found only in the transaction. |
| Raw | Check the original message when a part or attachment looks wrong. |
| HTML checks | Find unsupported or partially supported features and their source lines. The local [Can I email](https://www.caniemail.com/) data covers Apple Mail, Gmail, Outlook and Yahoo Mail. The preview approximates the layout. |
| Spam analysis | Review the local [SpamAssassin](https://spamassassin.apache.org/) rules that matched and their points. This estimate cannot predict delivery or verify sender authentication. |
| Dev tools | Copy a verification code with its leading zeros, inspect uncertain matches, find reset or activation links, or download the message as EML. |

Attachments appear below **HTML** and **Text**. Preview supported pictures, text, JSON, CSV and PDF pages. Use **Full width** or zoom to inspect details. HTML, SVG and archives are save-only. [Check size and preview limits](limits.md#email-sandbox).

**Links and network access.** Selecting an external link copies its destination. If the displayed address differs, check the warning before choosing **Copy target**. QuireHut never opens the destination or queries online blacklists. [Network and storage details](privacy.md#network-access)

### Test retries {#test-retries}

1. Open **Failure simulation**, choose **Preset: 451 retry once** and select **Save rules**. The warning banner shows when simulations are active.
2. Send a test message from your app. Check **Activity and storage** for the rejected attempt. Have your app retry and check **Inbox** for the accepted message. The sending app controls retries.
3. Choose **Disable all** in the banner to return to normal capture.

Rules run in order. Narrow a test by sender, recipient, subject or count where the SMTP stage allows it. Empty filters can affect every message in the project. Other tests include permanent rejection, rejected recipients or authentication, slow replies, dropped connections, size limits and rate limits.

### Projects and storage {#mail-projects}

In **Connection setup → Project settings**, open **Advanced settings, retention and projects**. Choose **Add project** for a separate inbox. Give simultaneously running projects different ports. You can set routing tags, change notifications and enable **Start automatically with QuireHut**. Notifications hide message details by default.

Use **Import EML files** to inspect saved messages without sending them. **Export MBOX snapshot** makes a mailbox copy. Treat both formats as private.

Review retention for age, message count, total bytes and attempt history. Check how many items will be removed and whether stars protect messages. In **Activity and storage**, **Clear messages** keeps attempt history and checkpoints. **Clear attempts** resets simulation counters. **Delete project** removes the project and its mail.

### If mail is missing {#mail-troubleshooting}

- **No sample arrives.** Check the selected project, clear inbox filters and choose **Test SMTP**. Check for an active simulation. If another program owns the port, choose a free port, save and copy the updated configuration.
- **The sample arrives but your app's mail does not.** Compare your app's host, port, authentication and encryption with the saved settings. Reload the test app's configuration. In Docker, `localhost` usually points to the container. See the Docker example for ways to reach host loopback.
- **Mail arrives but automation times out.** Check **Test API** and use the project's actual API address. Take a checkpoint before triggering the message, then wait for a newer message with the expected recipient or test header.
- **The mailbox is already in use.** Connect to the running API or start an isolated test with `quirehut-cli mail serve --temp`. The desktop app and terminal cannot own the same persistent mailbox at once. [See the command-line examples](cli.md#inspect-local-test-email).

[All Developer Tools](#other-tools)

## QR & Barcodes {#qr-barcodes}

Use **Create** for a QR code, an EAN-13 barcode or a Code 128 barcode. Choose **Check image** to read a saved picture, or **Batch** to check a list and export printable PDF labels.

### Create and save a code

1. Choose **Create → Link or text**. Enter `https://example.test/order/42`. You can also prepare a Wi-Fi connection, contact, email, phone number, text message or calendar event. QuireHut never opens a link, joins a network, calls or sends a message.
2. For a barcode, choose **EAN-13** and try `4006381333931`. Enter 12 digits to calculate the last digit. **Code 128** accepts up to 80 printable ASCII characters.
3. Choose **Save SVG…** for a scalable picture or **Save PNG…** for a bitmap. The print sizing guide estimates physical size. Changing the guide does not resize the saved picture. The separate text controls copy or save the code content or validation message.

**Keep Wi-Fi codes private.** The text preview hides the password, but the code and copied or saved payload can contain it. **Clear** in Create removes the fields for every code type.

![An EAN-13 example with a valid check digit, its barcode preview and separate picture and text actions](screenshots/developer-codes.png)

### Check a picture

Choose **Check image → Open image** and select the PNG you saved or another supported [PNG or JPEG](limits.md#developer-tools). QuireHut compares the decoded type and text with the current Create form when possible. Choose **Show decoded text** only when it is safe to display. Check the printed code at the intended size too.

### Print a batch of labels {#plan-a-batch}

Choose **Batch**, pick a code type and choose **Open CSV or JSON…** or paste a list. Select the encoding beside Open for older files. Use one CSV line per record or a JSON array of records. For EAN-13, try the sample below.

```csv
payload,label,copies
4006381333931,Order A,2
5901234123457,Order B,1
```

1. Use strings for codes that start with zero. Each row needs a payload. A label prints below the code. Copies default to one. The example makes three labels.
2. Choose **A4**, **US Letter** or **Custom**. Set columns, rows, margin and gap in millimetres. To reuse a partly filled sheet, set **First slot**. With two columns and **Across first**, slot 3 starts the second row. **Down first** fills each column before moving right.
3. Review the numbered layout. Numbers refer to the source rows and do not print. Fix invalid entries or check **Export valid rows only** to accept the exclusion count. Split lists over 500 records first.
4. Choose **Export PDF…**. **Cancel export** stops work before the new PDF is put in place. If a code or caption will not fit, try fewer columns or a shorter label. The whole export stops if a row cannot be printed safely.
5. Print one page at actual size. Check the spacing on your paper and scan a sample. Codes and captions can contain private information.

![Eight valid labels on two sheets with two exclusions confirmed and a numbered layout of the first page](screenshots/developer-labels.png)

[All Developer Tools](#other-tools) · [Command line](cli.md) · [Technical limitations](limitations-reference.md)
