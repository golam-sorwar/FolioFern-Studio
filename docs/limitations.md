# Limits

## Not built

| Requirement | Why | Next step |
| --- | --- | --- |
| Translation, written summaries, questions about a document (C03) | Needs a language model of several hundred megabytes. None could be downloaded or licence-checked where this was built | Choose a model and licence, then add it as an optional pack |
| Scanning on Windows, and photographing with a camera (C01) | Needs WIA, which exists only on Windows | Build and test there. Phone photos and scanner files work today |
| Upscaling and restoring with a model (I03) | No suitable model was available | Enlarging uses a high-quality filter and is described as softer |
| RAW and PSD files (I01) | Optional in the brief | Evaluate a decoder |
| Import from a web address (C02) | Left out on purpose: the application makes no connection of its own | Save the page in a browser, then open it here |
| Signing with a system keychain (S02) | macOS and Windows only | A .p12 or .pfx file works |

## Works with gaps

| Area | Gap |
| --- | --- |
| Editing original text | Columns can be edited as one text, but it does not continue onto the next page. A table is edited cell by cell. Split words keep a real hyphen after saving. Vertical writing can't be edited, and other unusual text says why |
| Text in scans | Rebuilt text uses the closest of three bundled font families, not the scan's own letters. Turned text and text over a photograph are refused. A scan stored as JPEG is saved once more, at high quality |
| Letters missing from a font | The same font is looked for in the document and then on this computer, if its licence allows embedding. Otherwise you see a similar one and decide. A PDF often holds only the letters it uses, so this can't be avoided without the original font |
| Arranging a page | PDF has no groups, locks or guides, so they last while the document is open. Opacity applies to pictures and shapes. Things inside a clipped area can't leave it |
| Forms | Text, multi-line, checkbox and dropdown fields can be created. Existing radio groups and lists can be filled. No calculations, dates, or XFA |
| Redaction | The result is pictures only, so text search is lost |
| Accessibility | A reading structure is made from the layout, so check it before relying on it |
| Printing | Letters stay letters on Linux and macOS. Windows, and the system dialog, print pages as pictures |
| PDF to Office | Spacing differs in the version for writing on. The version that looks the same keeps every line where it was, so its text doesn't reflow. Results were opened in LibreOffice, not in Microsoft Office |
| Tables from a PDF | Columns can be moved, rows can't. Doubtful cells and totals are named, never corrected |
| Scanners | Tried with a simulated scanner only. Scanners in the network are not searched for |
| Background | Replaced by a colour or transparency, not a picture. No brush to correct the edge |
| Light and colour | No curves |
| Signatures | Trust and revocation are reported as unknown, because checking needs the internet. No independent time stamp |
| Prepare for upload | Checks files on this computer only and can't promise acceptance. Page corners can't be corrected there. Recognised words need a person's check |
| Text recognition | English is included; other languages are added by hand. Results were measured on generated pages only. Shaded Arabic and Persian, small Korean and Thai lose text. No handwriting. A word the engine misses entirely can't be added while checking. See [recognition](recognition.md) |
| Folder rules | Run only while the application is open, and don't check requirements |
| Language | English only |

## Not verified

- **Network block on Windows:** Linux and macOS refuse connections to the process that opens documents. Windows has no such block yet; building one needs a Windows computer to test it. That process contains no code for networking, and every build checks this.
- **macOS and Windows:** every installer was installed, converted files and opened a PDF in an automatic check. Nobody has used the application there by hand.
- **Installers** are not signed or notarised, so both systems ask for confirmation at the first start.
- **Screen readers:** names, roles and keyboard order are tested automatically. VoiceOver and NVDA have not been used.
- **Printing** on a real printer.
- **Memory at rest** is 211 MiB on Linux, slightly above the 200 MiB target.
- **Performance** on the reference Mac and Windows laptop.
