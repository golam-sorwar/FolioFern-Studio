# QuireHut supported formats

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
| Word, Excel, PowerPoint, OpenDocument, RTF | PDF | LibreOffice |
| HTML | PDF | LibreOffice, after scripts and remote content are removed |
| Markdown, plain text | PDF | Built in |
| Pictures, including multi-page TIFF | PDF | Built in, with optional straightening, clean-up and text recognition |
| PDF | JPG, PNG, WebP, TIFF, AVIF, BMP | Pages at a chosen resolution, or the pictures inside |
| PDF | Word, PowerPoint | Editable text, tables and pictures. The layout is approximate |
| PDF | Excel, CSV | Tables that are found, and bank statements as one list of entries. Leading zeros and long numbers stay as written |
| PDF | Text, Markdown, HTML | In reading order |
| PDF | PDF/A-2b | Checked by veraPDF when installed |
| PDF forms | CSV, JSON, XFDF | And back, one finished form per row |

Text recognition works in every language Tesseract has files for. How well each one was read is in [recognition](recognition.md).

## Video and audio

The desktop interface offers these output choices with the [optional local media engine](media-pack.md). Check the installed encoders before choosing a codec. Container support alone does not guarantee that all tracks can be copied into it.

| Tool | Output formats | Uses |
| --- | --- | --- |
| Convert and compress video | MP4, MOV, MKV, AVI, WebM, M4V, MPEG, TS, FLV, GIF | Trim, change resolution, convert or target a file size |
| Convert and extract audio | MP3, WAV, FLAC, AAC, M4A, OGG, Opus | Convert an audio file or extract sound from a video |
