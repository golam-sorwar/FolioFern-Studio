# Limits

## Not built

| Requirement | Why | Next step |
| --- | --- | --- |
| Translation, written summaries, questions about a document (C03) | Needs a language model of several hundred megabytes. None could be downloaded or licence-checked where this was built | Choose a model and licence, then add it as an optional pack |
| Scanner and camera capture (C01) | Needs Image Capture and WIA, which exist only on macOS and Windows | Build and test on those systems. Phone photos and scanner files work today |
| Upscaling and restoring with a model (I03) | No suitable model was available | Enlarging uses a high-quality filter and is described as softer |
| RAW and PSD files (I01) | Optional in the brief | Evaluate a decoder |
| Import from a web address (C02) | Workers are not cut off from the network on every system yet | Finish Windows isolation first. Saved pages work |
| Signing with a system keychain (S02) | macOS and Windows only | A .p12 or .pfx file works |

## Works with gaps

| Area | Gap |
| --- | --- |
| Editing original text | Paragraphs are rewritten, wrapped again and restyled. Text does not continue onto the next page or column. A table is edited cell by cell. No automatic hyphenation. Vertical and right-to-left writing, text drawn as outlines and unusual encodings are marked as not editable |
| Letters missing from a font | The same font is looked for in the document and then on this computer, if its licence allows embedding. Otherwise a similar one is used and named, unless you turn that off. English, Portuguese, Spanish and Bengali are covered |
| Arranging a page | Text, pictures and shapes can be moved, resized, turned, flipped, stacked, copied and deleted, together too. No snapping, and shading that fills an area can't be selected. Opacity applies to pictures and shapes. Things inside a group can't leave its area |
| New content in a PDF | Placed one at a time. No snapping or layers. Once placed, it can be arranged like everything else |
| Comments | No replies, status or XFDF exchange |
| Forms | Text, multi-line, checkbox and dropdown fields can be created. Existing radio groups and lists can be filled. No calculations, dates, or XFA |
| Redaction | The result is pictures only, so text search is lost |
| Watermarks | Text only |
| Compare | Words and areas that differ, page by page. No overlay view or report file |
| Accessibility | Checks and reports. It cannot add tags |
| Printing | Pages are sent as pictures through the system dialog |
| Office files to PDF | No choice of sheets, notes or hidden slides |
| PDF to Office | Fonts, columns and spacing differ. Complex tables may need work |
| Background | Replaced by a colour or transparency, not a picture. No brush to correct the edge |
| Light and colour | No curves |
| Signatures | Trust and revocation are reported as unknown, because checking needs the internet. No independent time stamp |
| Folder rules | Run only while the application is open |
| Language | English only |

## Not verified

- **macOS and Windows:** every installer was installed, converted files and opened a PDF in an automatic check. Nobody has used the application there by hand.
- **Installers** are not signed or notarised, so both systems ask for confirmation at the first start.
- **Screen readers:** names, roles and keyboard order are tested automatically. VoiceOver and NVDA have not been used.
- **Printing** on a real printer.
- **Memory at rest** is 211 MiB on Linux, slightly above the 200 MiB target.
- **Performance** on the reference Mac and Windows laptop.
