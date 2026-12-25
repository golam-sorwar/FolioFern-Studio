# QuireHut supported formats

[Pictures](#pictures) · [Documents](#documents) · [Markdown](#what-markdown-keeps) · [Video and sound](#video-and-sound) · [File size limits](limits.md)

Check the input and output columns before choosing a [tool](tools.md). For a file that will not open, see [troubleshooting](troubleshooting.md#a-file-or-language-is-unavailable).

## Pictures

| Format | Read | Write | Notes |
| --- | --- | --- | --- |
| JPG | Yes | Yes | CMYK is converted and reported. Rotation is applied once |
| PNG | Yes | Yes | 16-bit and animated PNG are kept |
| WebP | Yes | Yes | True lossless, and animation |
| AVIF | Yes | Yes | Animations are read with their times; stills are written, with up to 10 bits, HDR, Display P3 and BT.2020 colours |
| HEIC | On Linux; on macOS and Windows with the codec of the system | No | Main picture only, without a Live Photo's movement or the extra brightness for HDR screens, which is said. Not tried yet in the macOS and Windows packages |
| TIFF | Yes | Yes | Every page goes into a PDF. Picture tools use the first page and say so |
| GIF | Yes | Yes | Animation is kept. Fewer colours, hard edges and rounded frame times are named before saving |
| BMP, ICO | Yes | Yes | ICO is written in several sizes |
| SVG | Yes | No | Drawn at the size you need. Scripts and linked files are ignored |
| PSD | Composite image only | No | Requires a saved, flattened preview. Individual layers cannot be edited |
| Camera RAW | No | No | Develop the photo in another program first |

**What a picture keeps.** Review the warnings before saving. For upload forms, check [image dimensions](tools.md#resize-an-image) as well as [file size](help.md#compress-a-picture).

| | JPG | PNG | WebP | AVIF | TIFF | GIF, BMP, ICO |
| --- | --- | --- | --- | --- | --- | --- |
| More than 8 bits | No | 16 | No | 10 | 16 | No |
| Colour profile | Yes | Yes | Yes | Display P3 and BT.2020, others become sRGB | Yes | Becomes sRGB |
| HDR | Becomes ordinary | Stills | Becomes ordinary | Yes | Becomes ordinary | Becomes ordinary |
| Transparency | Filled | Yes | Yes | Yes | Yes | GIF: on or off. BMP: filled. ICO: yes |
| Animation | First frame | Yes | Yes | First frame | First frame | GIF only |

## Documents

| From | To | How |
| --- | --- | --- |
| Word (.docx), Excel (.xlsx), PowerPoint (.pptx), CSV, RTF, OpenDocument text and spreadsheets | PDF | Built in. If LibreOffice is on the computer, it is used instead because it keeps more of the layout |
| Older .doc, .xls, .ppt, and OpenDocument presentations | PDF | Only where LibreOffice is on the computer |
| HTML | PDF | Built in, or LibreOffice if present, after scripts and remote content are removed |
| Markdown (.md, .markdown, .mdown) | PDF | Built in, with a tool of its own. Pictures, and sources in .bib or .json files, are used when you choose them |
| Markdown | Word (.docx), web page, web page with its files, Markdown with its files, PNG or JPG pages, drawings as SVG | Built in. [What each one keeps](#what-markdown-keeps) is said before anything is saved |
| Markdown | Markdown | Read and written in Markdown Studio. What isn't changed stays the same to the byte: encoding (UTF-8, UTF-16), line ends and all |
| Plain text | PDF | Built in |
| Pictures, including multi-page TIFF | PDF | Built in, with optional straightening, clean-up and text recognition |
| PDF | JPG, PNG, WebP, TIFF, AVIF, BMP | Pages at a chosen resolution, or the pictures inside |
| PDF | Word, PowerPoint | Editable text, tables and pictures. The layout is approximate |
| PDF | Excel, CSV | Tables that are found, and bank statements as one list of entries. Leading zeros and long numbers stay as written |
| PDF | Text, Markdown, HTML | In reading order |
| PDF | PDF/A-2b | The main rules are checked built in, and all of them by veraPDF when installed |
| PDF forms | CSV, JSON, XFDF | And back, one finished form per row |

To [make a scanned PDF searchable](tools.md#make-a-scan-searchable), select the languages in the document. See [recognition results by language](recognition.md).

### What Markdown keeps

| | Editing the source | Preview | PDF, PNG and JPG pages | Word | Web page |
| --- | --- | --- | --- | --- | --- |
| Headings, lists, tasks, quotes, boxes | Yes | Yes | Yes | Editable | Yes |
| Links in the document and to web addresses | Yes | Yes | PDF only, with bookmarks for headings | Yes | Yes |
| Tables | Yes, with commands | Yes | Fitted, turned or divided, headings repeated | Editable, headings repeated. Many columns are named | Yes |
| Code | Colours | Colours | Colours, line numbers, signs where a line or block goes on | Colours, without those signs | Colours |
| Notes | Yes | Yes | At the foot of their page, or after the text when chosen | Real footnotes, or endnotes when chosen | At the end |
| Formulas | Source | Yes | Lines and letters | Picture | Vector picture |
| Drawings | Source | Yes | Vectors | Vectors, with a picture for older programs | Vectors |
| Pictures with title | Yes | Yes | Yes | Yes | Yes, inside the page or beside it |
| Cover, contents | – | – | Yes, with page numbers | Yes. Numbers are filled in when the word processor renews the fields | Yes, without page numbers |
| Header, footer, margins, turned pages | – | – | Yes | Yes | No |
| Template, font, size, code colours | – | – | Yes | Yes | Yes |
| Your style file (.css) | – | – | A safe part; the rest is named | No | A safe part; the rest is named |

A web page holds no scripts and loads nothing. A PDF says what each part is, for screen readers: headings, lists, tables with their headings, code, links, notes, and pictures with their descriptions, in the order of the document. A drawing brings a description of its own, and a formula its source.

## Video and sound

For split positions, use spaces or semicolons between times. A comma between digits marks a decimal fraction. For example, `1,5 1:15,5` means 1.5 and 75.5 seconds. Seconds in a clock time and the middle minutes in an hour time must be below 60.

The built-in [video and audio tools](tools.md#convert-video-or-extract-audio) offer the following outputs. Which files can be converted depends on the tracks inside them and the encoders available on your computer.

| Format | Picture | Sound |
| --- | --- | --- |
| MP4, M4V | H.264, or AV1, VP9 and HEVC when chosen | AAC |
| MOV, TS, FLV | H.264, or others the format can hold | AAC |
| MKV | H.264, or any other when chosen | AAC |
| WebM | VP9, or VP8 and AV1 when chosen | Opus |
| AVI | MPEG-4 | MP3 |
| MPEG | MPEG-2 | MP2 |
| GIF | GIF | – |
| MP3, AAC, M4A, OGG, Opus, FLAC, WAV, AIFF | – | The one the format is named after; AAC in M4A, Vorbis in OGG |

- **H.264** is written by the encoder of the system on macOS and Windows. Linux has no such encoder, so OpenH264 is included there. On Windows it also steps in when the system has none.
- **HEVC** is written only by macOS, or on Windows by a graphics card that can. Linux does not offer it.
- **HEVC videos, such as those of recent phones, can be copied into another format with Original, and their sound can be taken out. They cannot be converted or trimmed yet**, because the patents on HEVC need a decision first.
- A codec you choose is never replaced by another. When the choice is left open and H.264 cannot be written, an MP4, M4V or MKV is saved as AV1 and the result says so.
- The encoders of Windows, and of Intel Macs, know only bitrates, so a chosen quality is turned into a bitrate for them.
- A size limit is met by measuring the finished file. VP8 and VP9 look at the video twice, the others once.
- **HDR** is kept as 10-bit AV1 in MP4, MKV and WebM, or converted to ordinary colours when you choose that.
- **Uneven frame times** stay as they are unless you set a frame rate.
- WAV, AIFF and FLAC keep 24 bits when the original has them.
- Transparent video is written as VP9 in WebM or ProRes 4444 in MOV.
- Subtitles are read from SRT, WebVTT, ASS and SSA files and saved as SRT or WebVTT. Drawn ones use the fonts of the application, not the styles of the file.

## Video and audio

The desktop interface offers these output choices with the engine that is included. Not every codec can be copied into every kind of file; the application says so when it can't.

| Tool | Output formats | Uses |
| --- | --- | --- |
| Convert and compress video | MP4, MOV, MKV, AVI, WebM, M4V, MPEG, TS, FLV, GIF | Trim, change resolution, convert or target a file size |
| Convert and extract audio | MP3, WAV, FLAC, AIFF, AAC, M4A, OGG, Opus | Convert an audio file or extract sound from a video |
