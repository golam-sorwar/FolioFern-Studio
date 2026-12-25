# Local models for translation and pictures

Three things need trained models: translating, enlarging or cleaning pictures, and removing backgrounds. The model for backgrounds comes with the application. The others are optional and added by you. QuireHut does not download these models for you.

## Getting them

On a computer with a connection and Node.js 22 or later:

```sh
node scripts/models.mjs bundle my-models en-de de-en restore
```

This fetches the chosen models, compares each file with the digest in `crates/core/assets/components.tsv`, and writes the licences beside them. Copy the folder to the other computer and choose **Settings › Extras › Add a folder…**, or run `quirehut-cli components add my-models`.

Every file is recognised by its content, not by its name. It is compared with its published SHA-256 digest and tried once before it is kept. Only models in the catalogue can be added, because a model decides what a result says. `quirehut-cli components` lists them all with their size, licence and state.

| Kind | Models | Licence | On disk |
| --- | --- | --- | --- |
| Translation | 111 directions of Firefox Translations, nearly all from or to English | MPL-2.0 | 19 to 62 MB each |
| Enlarging | Real-ESRGAN general, x4v3, normal and gentle | BSD-3-Clause | 5 MB each |
| Backgrounds | U-2-Net, portable variant | Apache-2.0 | 5 MB |

Where there is no direct model, two are used by way of English, and the result says so. `node scripts/models.mjs list` builds the catalogue again from the published list; it leaves out models that their authors have not released.

## Translating

`crates/translate` reads the published model files and does the arithmetic itself, on the processor, without another program. PDF, text and Markdown files can be translated to text, Markdown, or both languages side by side as a web page or Word document. Convert other documents to PDF first, and recognise scans first. The layout of the original page is not rebuilt.

Each sentence is translated alone. A sentence that is too long is cut at a pause. The result names the pages of sentences where

- the numbers differ, or an amount has marks that make no sense;
- a reference, web or e-mail address differs;
- the translation is much shorter than usual, or was not finished. In that case the original stays in the text;
- the model hesitated between words.

Text that is not in the chosen language stays as it was. These checks find some mistakes, not all: a wrong word, a lost "not" or a wrong name looks fine to them.

### What was measured

The table compares this engine with the reference engine of the same models on 32 made-up sentences (6 for Japanese, Hindi and Ukrainian). "Letters" is the share of letters that differ. The rest comes from rounding in the last step; neither side is better.

| Direction | Same sentence | Letters |
| --- | --- | --- |
| English to German | 26 of 32 | 1.7% |
| German to English | 26 of 32 | 2.8% |
| English to French | 24 of 32 | 3.0% |
| French to English | 27 of 32 | 0.9% |
| English to Spanish | 23 of 32 | 1.7% |
| Spanish to English | 30 of 32 | 1.1% |
| English to Portuguese | 26 of 32 | 1.3% |
| English to Bengali | 26 of 32 | 1.9% |
| Bengali to English | 27 of 32 | 0.9% |
| English to Arabic | 23 of 32 | 4.0% |
| Arabic to English | 30 of 32 | 0.3% |
| English to Chinese | 20 of 32 | 7.0% |
| Chinese to English | 27 of 32 | 1.2% |
| Japanese to English | 3 of 6 | 4.8% |
| Hindi to English | 4 of 6 | 2.9% |
| Ukrainian to English | 5 of 6 | 1.6% |

A document of 15,700 words took 48 seconds of processor time from English to German and 23 seconds to Bengali, with about 210 MB of memory. Shared between cores, that is a few seconds for ten pages.

Expect useful everyday sentences between large European languages. Bengali and Hindi use the smallest models: short factual sentences come out well, but idioms are translated word by word and addresses or units may be respelled. No direction is fit for contracts, medicine or forms without a person who reads both languages.

## Enlarging and cleaning pictures

A picture is worked on in squares of 192 pixels that overlap, so memory does not grow with the work. Results are 1, 2 or 4 times the size. **Fine detail is made up.** Letters that cannot be read before may come out as other letters, and faces may change. Every result carries that note, and the tool is not offered for identity photos. Animations are refused.

It is slow without a graphics card: about 2 minutes of processor time for each million pixels of the original, spread over up to four cores, with about 150 MB of memory for the work itself.

## Questions and overviews

There is no language model that writes answers or summaries in its own words. Ones small enough for an ordinary computer invent facts, and none was tried here. **Ask a document** ranks passages by the words they share with the question and quotes them exactly with their pages. It names words of the question that the document never uses. **Key sentences** chooses sentences of the document, on request for every part. Both work without any model.
