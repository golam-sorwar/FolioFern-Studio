# Developer Tools and Email Sandbox

Open **All tools → Developer Tools**. Everything runs on this computer.

[Test emails locally](#test-emails-locally) · [Email Sandbox](#email-sandbox) · [Other tools](#other-tools) · [Command line](cli.md)

## Test emails locally

Use a development app on the same computer to preview messages without delivery to real recipients.

1. Open **Developer Tools → Email Sandbox**. Select the project and choose **Start sandbox**. Leave QuireHut running.
2. Under **Connection setup**, use the SMTP settings shown for your test app. The default is `127.0.0.1` on port `1025`. Use plain SMTP without TLS or STARTTLS.
3. Trigger a message in your test app. Open **Inbox** and inspect the captured message. If it is missing, try **Send sample email** in **Connection setup** to check the sandbox.
4. Choose **Stop sandbox** when finished. Remove test messages you no longer need.

Use made-up data. Messages persist locally and other local programs can reach the API while it runs. [Explore Email Sandbox settings and failure simulations](#email-sandbox).

## Email Sandbox

Follow the [local SMTP testing guide](#test-emails-locally). Keep QuireHut open while testing. In **Developer Tools → Email Sandbox**, choose **Start sandbox** to listen on `127.0.0.1:1025` for SMTP and `127.0.0.1:8025` for the local REST API by default. It captures every message for any recipient and never forwards mail to real recipients. Start and stop it independently of other tools; it keeps capturing while you work elsewhere in QuireHut.

The default project is ready with host `127.0.0.1` and port `1025`; generated username and password values are kept in the project and used in the setup examples. Create separate projects for separate applications. Each project has its own inbox, SMTP/API ports, optional authentication, identification colour, retention limits, routing tags, notifications and failure rules. Enable **Start automatically with QuireHut** when a project should start with the app. If a port is in use, the sandbox says so and suggests another port or stopping the other program.

Open **Connection setup** for copyable examples generated from the current settings: Laravel, PHP, Node.js, Python, Django, Ruby on Rails, .NET, WordPress, Docker and generic SMTP, plus REST API and `quirehut-cli mail` examples. **Test connection** checks the local SMTP listener. **Send sample email** sends a real message through the SMTP listener into the inbox.

The inbox shows unread and starred messages, tags, attachments, repeated-message markers, search, multiple selection, import/export, delete and clear with confirmation. Selecting a message opens Preview, Plain text, HTML source, Headers, Raw source, Attachments, Links, Checks and Developer tools. Verification codes, password-reset and activation links can be copied; EML and attachments can be saved locally. Links are never opened automatically.

**Failure simulation** can reject or delay messages by sender, recipient, subject or message count, including temporary failure, permanent rejection, recipient rejection, authentication failure, slow response, connection interruption, message size rejection, rate limiting, selected-message failure and failure followed by a successful retry. **Disable all simulations** returns the project to normal capture.

**Activity and storage** shows totals, today's count, active projects, accepted/rejected attempts, repeated messages, storage use and connection problems. Captured messages, attachments and settings stay in `email-sandbox.sqlite` under QuireHut's configuration folder and survive restarts.

Both the SMTP listener and local REST API bind to loopback addresses only (`127.0.0.1`, `::1` or `localhost`). From a terminal, `quirehut-cli mail --api http://127.0.0.1:8025 list` lists messages; `wait`, `show`, `raw`, `attachments`, `attachment`, `codes`, `clear --yes`, `attempts`, `stats`, `simulations` and `disable-simulations` are also available. Nothing is sent to the internet, blacklists are not queried, and remote images and scripts stay blocked in previews.

## Other tools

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

![A JSON object beside generated TypeScript in Developer Tools](screenshots/developer-tools.webp)
