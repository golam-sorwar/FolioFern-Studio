---
outline: 2
---

# Developer Tools {#developer-tools-and-email-sandbox}

Open **All tools → Developer Tools**. Choose a tool from the list or type a task such as **Base64** or **cron** in **Search tools**. The guides below follow the order in the app.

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

Choose **Transform**, paste into **Input text** and check the output. For example, **URL encode** turns `tea & cake` into `tea%20%26%20cake`. Use it for one value in a URL. Encoding a whole address also escapes its separators.

- **Base64 encode** and **Base64 decode** work with UTF-8 text. Base64 is reversible, so keep private values out of shared examples.
- **URL decode** reverses percent escapes. **HTML entities escape** turns characters such as `<` into `&lt;` for display as text.
- **Unicode code points** shows the start of the input, up to 256 UTF-16 code units. Use it to spot an unexpected space or symbol.
- **Sort & deduplicate lines** sorts the list and keeps one copy of each distinct line. Case and spaces matter.

## Dev Utilities {#dev-utilities}

Choose a tab above the input. Each utility previews a result locally.

- **Regex** — Enter `order-(\d+)` in **Pattern (bounded)**, `g` in **Flags** and `order-42 order-73` in **Test text**. Look for both matches, their positions and captured groups. A notice tells you if the search or results were cut short.
- **UUID v4** — Choose **Generate 5 UUIDs** and copy the identifiers before generating a new set.
- **Unix Time** — Enter `1735689600` and select **Seconds**. Compare UTC with local time. If the date looks wrong, check whether you meant milliseconds.
- **Cron** — Enter `0 9 * * 1-5`. Check the minute, hour, day of month, month and weekday. This checks the expression without scheduling a job.

## Logs & .env Compare {#logs-env-compare}

**.env Compare** takes the old settings on the left and new settings on the right. Try `PORT=3000` on the left and `PORT=4000` on the right. A `~` marks a change. The other markers are `+` for added, `-` for removed and `=` for unchanged.

**Log Filter** takes pasted log lines. Choose **All lines**, **ERROR**, **WARN** or **INFO**. The filter looks for the selected word anywhere in each line, ignoring case. Return to **All lines** if a stack trace has lost its surrounding lines.

**Before sharing**, turn off **Reveal secret values**. Both tools mask recognised secrets by default. When you reveal values, **Copy** and **Save…** can include them. Review paths, custom fields and identifiers even with masking on.

## HAR & JWT Inspector {#har-jwt-inspector}

**HAR Inspector** reads a browser traffic recording. Paste the exported JSON into **Local HAR JSON**. Check the entry and header counts, then use **Previous** and **Next** to page through requests. You can reveal credentials or bodies for local inspection.

Unlike the log tools, HAR **Copy** and **Save…** always use the masked report across **all pages**. Check it for private paths or unusual fields before sharing. The [command line](cli.md#compare-and-inspect-files) can also produce a masked report.

**JWT Decoder** displays the header, payload and stated algorithm. It does not check the signature. Treat the claims as untrusted and keep the token and its contents private. **Load example** provides sample data for both tabs.

## Design & Web Helpers {#design-web-helpers}

For a quick layout check, choose **HTML Preview** and paste a snippet or an email source. **Load example** provides a sample. Choose **Mobile**, **Tablet**, **Desktop** or a custom width. Turn on **Compare widths** to see two sizes side by side. Adjust zoom, **Dark** and **Images** as needed.

**Text**, **HTML Source**, **HTML Check** and **Tech Info** help you inspect the content, warnings and any recognised email headers. The preview removes active content and blocks remote resources. Copy and save use the sanitised HTML. For a message captured from an app, use [Email Sandbox](#email-sandbox).

- **WCAG Contrast** compares foreground and background hex colours. Check the ratio and the AA and AAA results for normal text.
- **Gradient** previews linear, radial or conic gradients. Pick two colours and copy the CSS background declaration.
- **CSS Units** converts between px, rem, em, pt, vw and vh. With **Root px** set to 16, 24 px gives 1.5 rem. The em and viewport values assume a 16 px parent and a 1440 × 900 viewport.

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

Choose what the code should contain. The preview shows the image and its contents. QuireHut never visits a link or joins a network when creating a code.

- **Link or text** creates a QR code. Try `https://example.test/order/42` and check the full address.
- **Wi-Fi** takes the network name, security type, password and hidden-network setting. Anyone who can scan the code may learn the password. Keep the image and copied text private.
- **vCard** needs a full name. Add an organisation, email or phone number as needed.
- **EAN-13** checks all 13 digits, including the check digit. Try `4006381333931`. **Code 128** takes barcode text, such as an inventory ID.

Choose **Save SVG…** for a scalable image or **Save PNG…** for a bitmap. The bottom **Copy** and **Save…** buttons take the text shown in the preview. Test the final image at the size you plan to use.

[All Developer Tools](#other-tools) · [Command line](cli.md) · [Technical limitations](limitations-reference.md)
