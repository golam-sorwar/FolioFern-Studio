# Text recognition: what was tried and measured

Recognition uses the Tesseract engine and its published models. The application knows 128 languages, 37 writing systems and two helpers for page direction, in up to three kinds of file: Fast, Accurate and Standard. The list, with sizes and SHA-256 digests, is `crates/core/assets/languages.tsv`; the revisions of the collections are in `crates/core/src/languages.rs`.

Three words are kept apart here:

- **Loads**: the application added the file, compared it with its published digest and the engine started with it.
- **Recognition tested**: a short generated paragraph was read and the letters that differ were counted.
- **Accuracy reviewed**: somebody who reads the language judged results on real scans. This was done for **no** language.

## How it was measured

`node scripts/languages.mjs try <folder> <table.md>` adds a folder of models to an empty profile through the command line, draws one paragraph for each model with the fonts of the computer, reads it as a picture and counts wrong letters (edit distance divided by length, spaces ignored for writing without spaces between words). The paragraph is the sentence of `tests/fixtures/languages.tsv`, three times. The sentences were typed for this test and not reviewed by speakers.

Measured on 22 December 2026 on Linux, four cores shared with other work, Tesseract 5.3.4, with the Fast collection at the revision named in `languages.rs`. One font and one paragraph say little about real documents. Expect more mistakes with worn paper, unusual fonts, tables and handwriting. Handwriting is not supported by these models. On 23 December 2026 the languages of the table except the vertical ones were read again, after shaded and turned print was improved. Arabic and Persian got better, faint Korean has one more wrong letter, and the times are those of the first run.

What the damage in the columns means: *small* is the same page at 55% of its size, *faint* is grey print, *skewed* is turned by 1.6 degrees, and *shadow* is a shade across the page with slight blur.

## Languages of the acceptance plan

| Languages | clean | small | faint | skewed | shadow | Words wrong, clean | Time, clean |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| eng | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.8 s |
| gle | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 1.0 s |
| por | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.7 s |
| spa | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.8 s |
| fra | 0.0% | 3.7% | 0.0% | 0.0% | 0.0% | 0.0% | 0.7 s |
| deu | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.6 s |
| pol | 0.0% | 18.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.8 s |
| ukr | 0.0% | 0.0% | 0.5% | 1.0% | 0.0% | 0.0% | 0.6 s |
| ell | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.5 s |
| ben | 1.9% | 2.9% | 1.9% | 4.4% | 2.9% | 6.7% | 0.4 s |
| hin | 1.3% | 1.3% | 1.3% | 0.9% | 1.3% | 15.4% | 0.6 s |
| tam | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.7 s |
| ara | 0.0% | 0.0% | 0.0% | 0.0% | 35.5% | 0.0% | 0.8 s |
| urd | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.9 s |
| heb | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.6 s |
| fas | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.6 s |
| tha | 18.4% | 33.9% | 19.5% | 1.1% | 9.2% | – | 0.9 s |
| vie | 1.3% | 0.4% | 1.3% | 0.4% | 0.9% | 5.6% | 0.6 s |
| jpn | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | – | 0.9 s |
| kor | 0.8% | 43.7% | 1.7% | 0.8% | 17.6% | 6.7% | 1.1 s |
| chi_sim | 1.8% | 1.8% | 0.0% | 1.8% | 0.0% | – | 0.9 s |
| chi_tra | 5.3% | 7.0% | 5.3% | 7.0% | 5.3% | – | 1.0 s |
| jpn_vert | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | – | 1.0 s |
| chi_tra_vert | 0.0% | 3.9% | 0.0% | 0.0% | 0.0% | – | 0.6 s |
| eng,ben | 3.5% | 1.8% | 4.5% | 1.5% | 3.3% | 9.1% | 1.0 s |
| spa,eng | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 1.0 s |
| ara,eng | 0.0% | 0.0% | 0.0% | 0.0% | 78.0% | 0.0% | 0.7 s |

What stands out:

- Blurred Arabic under a shadow loses much of the text, and so does small Korean.
- Thai loses the first letters of a paragraph on some pages.
- Simplified and traditional Chinese, Bengali and Hindi have a few wrong letters even on a clean page.

Two generated English pages at 300 dots per inch, checked word by word in the saved PDF with PDFium, the first also with pdftotext:

| Page | Result |
| --- | --- |
| 528 scanned words with names, amounts and order numbers, and a typed footer of two words | All 528 right, and the footer once |
| Marked lines on grey, white print on black, 4.5 point print, and notes that run up and down the edges | All words looked for were found once |

## All Fast models

| Language | Identifier | Loads | Letters wrong in a clean paragraph |
| --- | --- | --- | ---: |
| Afrikaans | `afr` | yes | 0.0% |
| Amharic | `amh` | yes | 4.5% |
| Arabic | `ara` | yes | 0.0% |
| Assamese | `asm` | yes | 0.5% |
| Azerbaijani | `aze` | yes | 0.0% |
| Azerbaijani (Cyrillic) | `aze_cyrl` | yes | 8.5% |
| Belarusian | `bel` | yes | 0.0% |
| Bengali | `ben` | yes | 1.9% |
| Tibetan | `bod` | yes | 25.4% |
| Bosnian | `bos` | yes | 0.0% |
| Breton | `bre` | yes | 3.0% |
| Bulgarian | `bul` | yes | 0.0% |
| Catalan | `cat` | yes | 0.0% |
| Cebuano | `ceb` | yes | 0.0% |
| Czech | `ces` | yes | 0.0% |
| Chinese, Simplified | `chi_sim` | yes | 1.8% |
| Chinese, Simplified (vertical) | `chi_sim_vert` | yes | 5.9% |
| Chinese, Traditional | `chi_tra` | yes | 5.3% |
| Chinese, Traditional (vertical) | `chi_tra_vert` | yes | 0.0% |
| Cherokee | `chr` | yes | 0.0% |
| Corsican | `cos` | yes | 0.0% |
| Welsh | `cym` | yes | 0.0% |
| Danish | `dan` | yes | 0.0% |
| German | `deu` | yes | 0.0% |
| German (Fraktur) | `deu_latf` | yes | 1.5% |
| Dhivehi | `div` | yes | 78.5% |
| Dzongkha | `dzo` | yes | 31.5% |
| Greek | `ell` | yes | 0.0% |
| English | `eng` | yes | 0.0% |
| English, Middle (1100–1500) | `enm` | yes | 0.0% |
| Esperanto | `epo` | yes | 0.0% |
| Estonian | `est` | yes | 0.0% |
| Basque | `eus` | yes | 15.0% |
| Faroese | `fao` | yes | 0.0% |
| Persian | `fas` | yes | 0.0% |
| Filipino | `fil` | yes | 0.0% |
| Finnish | `fin` | yes | 0.0% |
| French | `fra` | yes | 0.0% |
| French, Middle (1400–1600) | `frm` | yes | 2.0% |
| Frisian, Western | `fry` | yes | 0.0% |
| Scottish Gaelic | `gla` | yes | 0.0% |
| Irish | `gle` | yes | 0.0% |
| Galician | `glg` | yes | 0.0% |
| Greek, Ancient | `grc` | yes | 0.0% |
| Gujarati | `guj` | yes | 0.0% |
| Haitian Creole | `hat` | yes | 0.0% |
| Hebrew | `heb` | yes | 0.0% |
| Hindi | `hin` | yes | 1.3% |
| Croatian | `hrv` | yes | 0.0% |
| Hungarian | `hun` | yes | 0.0% |
| Armenian | `hye` | yes | 0.5% |
| Inuktitut | `iku` | yes | 0.0% |
| Indonesian | `ind` | yes | 0.0% |
| Icelandic | `isl` | yes | 0.0% |
| Italian | `ita` | yes | 0.0% |
| Italian (old print) | `ita_old` | yes | 0.0% |
| Javanese | `jav` | yes | 0.0% |
| Japanese | `jpn` | yes | 0.0% |
| Japanese (vertical) | `jpn_vert` | yes | 0.0% |
| Kannada | `kan` | yes | 0.0% |
| Georgian | `kat` | yes | 0.0% |
| Georgian (old print) | `kat_old` | yes | 89.5% |
| Kazakh | `kaz` | yes | 0.5% |
| Khmer | `khm` | yes | 5.3% |
| Kyrgyz | `kir` | yes | 0.0% |
| Kurdish, Northern | `kmr` | yes | 0.0% |
| Korean | `kor` | yes | 0.8% |
| Korean (vertical) | `kor_vert` | yes | 0.0% |
| Lao | `lao` | yes | 0.0% |
| Latin | `lat` | yes | 0.0% |
| Latvian | `lav` | yes | 0.0% |
| Lithuanian | `lit` | yes | 0.0% |
| Luxembourgish | `ltz` | yes | 7.2% |
| Malayalam | `mal` | yes | 1.9% |
| Marathi | `mar` | yes | 0.0% |
| Macedonian | `mkd` | yes | 0.0% |
| Maltese | `mlt` | yes | 0.9% |
| Mongolian | `mon` | yes | 0.0% |
| Maori | `mri` | yes | 0.0% |
| Malay | `msa` | yes | 0.0% |
| Burmese | `mya` | yes | 1.6% |
| Nepali | `nep` | yes | 2.9% |
| Dutch | `nld` | yes | 0.0% |
| Norwegian | `nor` | yes | 0.0% |
| Occitan | `oci` | yes | 0.0% |
| Odia | `ori` | yes | 4.9% |
| Punjabi | `pan` | yes | 5.3% |
| Polish | `pol` | yes | 0.0% |
| Portuguese | `por` | yes | 0.0% |
| Pashto | `pus` | yes | 1.9% |
| Quechua | `que` | yes | 0.0% |
| Romanian | `ron` | yes | 1.4% |
| Russian | `rus` | yes | 0.0% |
| Sanskrit | `san` | yes | 2.9% |
| Sinhala | `sin` | yes | 5.2% |
| Slovak | `slk` | yes | 0.0% |
| Slovenian | `slv` | yes | 0.0% |
| Sindhi | `snd` | yes | 0.5% |
| Spanish | `spa` | yes | 0.0% |
| Spanish (old print) | `spa_old` | yes | 0.0% |
| Albanian | `sqi` | yes | 0.0% |
| Serbian (Cyrillic) | `srp` | yes | 0.0% |
| Serbian (Latin) | `srp_latn` | yes | 0.0% |
| Sundanese | `sun` | yes | 0.0% |
| Swahili | `swa` | yes | 0.0% |
| Swedish | `swe` | yes | 0.0% |
| Syriac | `syr` | yes | 3.3% |
| Tamil | `tam` | yes | 0.0% |
| Tatar | `tat` | yes | 96.7% |
| Telugu | `tel` | yes | 0.0% |
| Tajik | `tgk` | yes | 0.0% |
| Thai | `tha` | yes | 18.4% |
| Tigrinya | `tir` | yes | 4.5% |
| Tongan | `ton` | yes | 0.0% |
| Turkish | `tur` | yes | 0.0% |
| Uyghur | `uig` | yes | 1.3% |
| Ukrainian | `ukr` | yes | 0.0% |
| Urdu | `urd` | yes | 0.0% |
| Uzbek | `uzb` | yes | 0.5% |
| Uzbek (Cyrillic) | `uzb_cyrl` | yes | 0.0% |
| Vietnamese | `vie` | yes | 1.3% |
| Yiddish | `yid` | yes | 6.0% |
| Yoruba | `yor` | yes | 10.3% |
| Arabic script | `script/Arabic` | yes | 0.0% |
| Armenian script | `script/Armenian` | yes | 0.0% |
| Bengali script | `script/Bengali` | yes | 0.0% |
| Canadian Aboriginal syllabics | `script/Canadian_Aboriginal` | yes | 0.0% |
| Cherokee script | `script/Cherokee` | yes | 0.0% |
| Cyrillic script | `script/Cyrillic` | yes | 0.0% |
| Devanagari script | `script/Devanagari` | yes | 1.3% |
| Ethiopic script | `script/Ethiopic` | yes | 0.0% |
| Fraktur print | `script/Fraktur` | yes | 0.0% |
| Georgian script | `script/Georgian` | yes | 0.0% |
| Greek script | `script/Greek` | yes | 1.5% |
| Gujarati script | `script/Gujarati` | yes | 0.0% |
| Gurmukhi script | `script/Gurmukhi` | yes | 4.4% |
| Han, simplified | `script/HanS` | yes | 1.8% |
| Han, simplified (vertical) | `script/HanS_vert` | yes | 0.0% |
| Han, traditional | `script/HanT` | yes | 5.3% |
| Han, traditional (vertical) | `script/HanT_vert` | yes | 0.0% |
| Hangul | `script/Hangul` | yes | 31.1% |
| Hangul (vertical) | `script/Hangul_vert` | yes | 0.0% |
| Hebrew script | `script/Hebrew` | yes | 1.3% |
| Japanese script | `script/Japanese` | yes | 0.0% |
| Japanese script (vertical) | `script/Japanese_vert` | yes | 0.0% |
| Kannada script | `script/Kannada` | yes | 0.0% |
| Khmer script | `script/Khmer` | yes | 6.4% |
| Lao script | `script/Lao` | yes | 0.0% |
| Latin script | `script/Latin` | yes | 0.0% |
| Malayalam script | `script/Malayalam` | yes | 2.4% |
| Myanmar script | `script/Myanmar` | yes | 17.2% |
| Odia script | `script/Oriya` | yes | 1.6% |
| Sinhala script | `script/Sinhala` | yes | 3.5% |
| Syriac script | `script/Syriac` | yes | 4.1% |
| Tamil script | `script/Tamil` | yes | 0.0% |
| Telugu script | `script/Telugu` | yes | 0.0% |
| Thaana script | `script/Thaana` | yes | 103.2% |
| Thai script | `script/Thai` | yes | 1.7% |
| Tibetan script | `script/Tibetan` | yes | 20.3% |
| Vietnamese script | `script/Vietnamese` | yes | 1.3% |
| Mathematics layout (older engine) | `equ` | yes | finds direction, not text |
| Page direction and script | `osd` | yes | finds direction, not text |
Notes on high numbers in the last column:

- The published Tatar model writes Latin letters, while the sample is Cyrillic.
- The old Georgian model expects old print, while the sample is modern.
- The Dhivehi and Thaana models did not read the sample. The cause was not found.
- `frk` is the former name of `deu_latf` and the same file, so it is not listed twice. It loads under both names.

## Other kinds of file

The older models `dan_frak`, `deu_frak`, `slk_frak` and `tgl` exist only in the Standard collection. All four load; clean paragraphs gave 0.0%, 0.0%, 76.1% and 0.0% wrong letters. The Accurate files of English and Bengali load and were read with. The other Accurate and Standard files were not loaded; their digests were recorded from the published files.

One A4 page with 48 lines at 300 dots per inch, one engine thread, on the same busy computer:

| Model | Time | Peak memory |
| --- | ---: | ---: |
| English, Fast | 4.1 s | 73 MiB |
| English, Accurate | 9.7 s | 89 MiB |
| Bengali, Fast | 2.9 s | 63 MiB |
| Bengali, Accurate | 8.0 s | 119 MiB |
| Japanese, Fast | 2.6 s | 94 MiB |
| Arabic, Fast | 3.3 s | 66 MiB |

macOS and Windows were not measured.

## Positions in exported text

Recognition uses the scan’s recorded resolution when available. Large PDF pages may use a lower resolution. TSV and hOCR give word boxes in pixels. JSON uses points and aligns selection boxes with the line height.

## Making an offline bundle

The application never downloads models. On a computer with a connection, `node scripts/languages.mjs bundle fast <folder>` (or `best`, `standard`, with identifiers to choose a few) fetches the files, compares each with its digest and adds the licence. Copy the folder, then use Settings, Text recognition, Add or remove a language, then Add a folder.
