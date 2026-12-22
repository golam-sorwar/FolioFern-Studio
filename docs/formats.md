# Supported formats

## Pictures

| Format | Read | Write | Notes |
| --- | --- | --- | --- |
| JPG | Yes | Yes | CMYK is converted and reported. Rotation is applied once |
| PNG | Yes | Yes | 16-bit and animated PNG are kept |
| WebP | Yes | Yes | True lossless, and animation |
| AVIF | Yes | Yes | Still pictures |
| HEIC | On Linux; on macOS and Windows with the codec of the system | No | Main picture only. Not tried yet in the macOS and Windows packages |
| TIFF | Yes | Yes | Every page goes into a PDF. Picture tools use the first page and say so |
| GIF | Yes | Yes | Animation is kept |
| BMP, ICO | Yes | Yes | ICO is written in several sizes |
| SVG | Yes | No | Drawn at the size you need. Scripts and linked files are ignored |
| RAW, PSD | No | No | |

## Documents

| From | To | How |
| --- | --- | --- |
| Word (.docx), Excel (.xlsx), PowerPoint (.pptx), CSV, RTF, OpenDocument text and spreadsheets | PDF | Built in. If LibreOffice is on the computer, it is used instead because it keeps more of the layout |
| Older .doc, .xls, .ppt, and OpenDocument presentations | PDF | Only where LibreOffice is on the computer |
| HTML | PDF | Built in, or LibreOffice if present, after scripts and remote content are removed |
| Markdown, plain text | PDF | Built in |
| Pictures, including multi-page TIFF | PDF | Built in, with optional straightening, clean-up and text recognition |
| PDF | JPG, PNG, WebP, TIFF, AVIF, BMP | Pages at a chosen resolution, or the pictures inside |
| PDF | Word, PowerPoint | Editable text, tables and pictures. The layout is approximate |
| PDF | Excel, CSV | Tables that are found. Leading zeros and long numbers stay as written |
| PDF | Text, Markdown, HTML | In reading order |
| PDF | PDF/A-2b | Checked by veraPDF when installed |
| PDF forms | CSV, JSON, XFDF | And back, one finished form per row |

Text recognition works in every language Tesseract has files for. How well each one was read is in [recognition](recognition.md).
