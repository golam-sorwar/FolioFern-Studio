# Privacy and local storage

QuireHut processes documents on your device. It requires no account and includes no advertising or usage analytics. You decide which files to open, where to save results and whether to check for updates.

File tools work offline after installation. QuireHut is free to use under the [Apache 2.0 licence](https://github.com/golam-sorwar/QuireHut/blob/main/LICENSE). You can [inspect the source](https://github.com/golam-sorwar/QuireHut) and read the [security policy](https://github.com/golam-sorwar/QuireHut/blob/main/SECURITY.md).

## Before opening sensitive material

- Review **Settings → Privacy**. Turn off history if you do not want recently used files listed. Clear earlier entries separately.
- Review **Keep unfinished work**. Turning it off trades crash recovery for less retained data. Review existing recordings in **Recent captures** and discard unwanted local copies. Changing the setting does not remove previously retained captures.
- Choose a destination you control. A folder synchronised by your operating system or another program may upload the files you save there.

## What can remain on disk

| Feature | What to check |
| --- | --- |
| History | Recent file entries can reveal names and locations. Removing an entry leaves the saved file in place. |
| Recovery | Draft text, pasted table rows, edits, scans and recordings may remain locally. Sensitive-data detection is imperfect. Review [recovery settings](help.md#your-data). |
| Email Sandbox | Messages, attachments and settings persist locally between sessions. Other local software can reach the loopback API while it runs. Use made-up credentials and messages. |
| Clipboard and exports | Copies can remain in clipboard history, backups, shared folders or other applications after you close QuireHut. |

Clearing history or deleting a file does not securely erase a disk or its backups.

## Network access

- Checking for updates or downloading a release contacts GitHub. GitHub receives normal request information such as your IP address. Both **Check automatically** and **Download in the background** start off. Review them under **Settings → Updates**. Your documents are not sent with these requests. [How updates work](help.md#updates).
- The [Email Sandbox](help.md#email-sandbox) listens only on this computer when you start it or enable automatic startup. It captures test messages without delivering them. Treat other programs on the same machine as trusted when using it.
- This documentation site uses GitHub Pages. Search runs in your browser. The [download page](start.md) uses local browser information to highlight a likely operating system. You choose the installer. The site includes no third-party analytics. GitHub serves the pages and receives normal web requests. [GitHub privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

## Share a file safely

Use solid redaction to remove sensitive content, save a new copy and reopen the saved file to verify it. Review metadata, embedded attachments and hidden text. For support, use a synthetic example instead of sharing the original.

[Technical safeguards and limits](security.md) · [Report a security issue privately](https://github.com/golam-sorwar/QuireHut/security/advisories/new)
