# Local engine checks

## Mixed order on macOS

On an Apple M3 Pro with 18 GiB, macOS 27.3 arm64, a debug CLI run compressed the synthetic `mixed-order.pdf` from 1,490,780 to 481,403 bytes with `compress --max 500000`. The 4.98 s run overlapped other tests. The original SHA-256 stayed unchanged. Generate the file with `python3 tests/fixtures/make.py <folder>`.

qpdf accepted both files. Poppler at 288 DPI showed no changed samples in the six-point text or receipt. The mean absolute RGB differences on a 0–255 scale were 0.893 for the large photograph and 0.255 for its thumbnail. Maximum channel differences were 38 and 8. Both placements still used the same image object. The link and extracted text matched. Tesseract read order 48213 and total 186.40 from the compressed scan.

A second run added a QR code from Developer Tools, the synthetic logo, an editable Reference field with value 0048213 and an Order details bookmark using PyMuPDF. The 1,506,061-byte input became 490,529 bytes under the same cap in 1.21 s. The maximum process RSS was 365,330,432 bytes. The field value, link, bookmark, original hash and extracted text matched. qpdf accepted both copies. At 288 DPI the QR, logo, field, tiny text and receipt regions matched pixel for pixel. The photo and thumbnail mean absolute differences were 0.8931 and 0.2552. macOS Vision decoded `order-48213` from both QR crops. These separately timed runs used different inputs under different loads.

## JSON Studio formatting on macOS

Node 24.24.0 on macOS ran the default formatter on compact arrays of generated records with an integer id, a name consisting of Sample, a space and the id, and an enabled flag alternating from true. IDs began at zero. After one warm-up, five runs gave a median of 0.42 ms for 100 records (4,431 bytes) and 28.58 ms for 10,000 records (482,781 bytes). The timed function parsed, indexed and formatted the source. Parsing each result independently and compacting it returned the input. These figures exclude file access, worker startup, transfer, debounce and rendering.

## Earlier Linux run

These measurements come from a single Linux development run. They cover individual engines. They do not measure packaged application performance.

## PDF compression

The test generated one 894,762-byte PDF with a 1600 × 1200 textured JPEG and searchable text. PDFium reopened every output, extracted matching text and rendered the page at 144 DPI. PSNR covers only the picture region. Higher RGB PSNR indicates pixels closer to the original rendering.

| Method | Output bytes | Reduction | RGB PSNR | Elapsed |
| --- | ---: | ---: | ---: | ---: |
| Ghostscript 10.05.1 ebook | 71,987 | 91.95% | 29.82 dB | 337 ms |
| QuireHut Screen | 66,400 | 92.58% | 32.11 dB | 79 ms |
| QuireHut with a 100,000-byte target | 93,054 | 89.60% | 38.48 dB | 1,412 ms |

The target search kept more detail on this page and finished 6,946 bytes under budget. Ghostscript timing includes launching the process and reading the output. QuireHut ran in memory. The presets have different quality settings, so the timings cannot establish a general speed advantage. This fixture does not establish how small a particular customer PDF can get.

With the project PDFium engine and Ghostscript installed, run the following command.

```sh
cargo test -p ff-pdf --test compression_benchmark -- --ignored --nocapture
```

## Image and media checks

An isolated build with HEIF enabled passed eight selected image regressions in 30.75 seconds. They covered HEIC input, JPEG density and progressive encoding, exact WebP graphics, animation timing and transparency, long GIF inspection and rejection of lossy changes in lossless mode. Four selected image tests also passed in the workspace.

An isolated FFmpeg 7.1.5 test used one second of synthetic 160 × 96 video at 24 fps with a sine tone. All 23 outputs reopened with FFprobe in a 53.07-second run. The cases covered 17 formats, three codec selections, a hardware request, a trim with resizing and frame-rate adjustment, and audio filtering. A hardware request can fall back to software.

Video work was measured on 23 December 2026 on a shared Linux machine with 4 cores and a debug build of the application. The footage is made up: a moving pattern with a white frame and a tone at every full second. Times include the check that plays the result from start to end. The last column is how far the sound was from its picture at the beginning, in the middle and at the end, read with another FFmpeg.

| Work | Seconds | Result | Sound against picture, ms |
| --- | --- | --- | --- |
| 60 s of 1080p30, two parts removed, MP4 | 27.6 | 64.5 MB | 0.1, 0.0, 0.0 |
| The same clip, at most 20 MB | 29.1 | 18.5 MB | 0.1, 0.0, 0.0 |
| The same clip as a small WebM | 121.9 | 6.7 MB | 7.1, 7.0, 7.0 |
| The same clip copied to MKV | 3.1 | 133 MB | 0.4, 0.4, 0.4 |
| Two such clips joined, picture copied | 13.7 | 266 MB | 0.1, 0.1, 0.0 |
| 20 s of 2160p30, MP4 | 39.9 | 112 MB | 0.1, 0.0, 0.0 |
| The same with a part removed, at most 8 MB | 15.6 | 7.5 MB, 1080p | 0.1, 0.0, 0.0 |
| Half to triple speed, 60 s | 9–15 | – | within 25 |

In a file of 4.8 GB and 36 minutes, the list of tracks took 0.1 s, twelve pictures along the file 1.3 to 2.2 s, the loudness curve 4 to 11 s, and a sample of five seconds from minute 33 took 2.2 to 3.5 s, over two runs. The largest process used 274 MiB with 2160p, 191 MiB with 1080p and 95 MiB with the 4.8 GB file.

The checks leave encoding by graphics cards, real HDR footage, battery impact, high-volume recovery and desktop responsiveness unmeasured. Successful probing alone cannot establish audiovisual quality.

## Mac startup and viewer lifetime

A locally staged 301 MiB app used optimized arm64 binaries, embedded desktop assets, bundled engines and a separate application identifier and home. On the M3 Pro above, the first visible main window appeared 2.019 s after spawning the executable. Three subsequent launches took 0.601 s, 0.618 s and 0.665 s. The probe polled for a normal window belonging to that process. This excludes installer checks and opening a document.

After 12 s to settle, the main process used 0.033% of one core over 120.11 s. Samples every five seconds showed RSS falling from 80,928 to 21,248 KiB. WebKit services were excluded and other builds ran during sampling. The Mac installer trial now records CPU time and RSS for one minute after opening a test document.

On the same machine the debug harness and direct workers used 165 MiB at baseline and 194 MiB after 120 open, render and close cycles. The viewer was still running after 20 seconds without a document. With the shorter idle period for an empty viewer, the repeated test started at 171 MiB, held at 181 MiB from cycle 70 through 120 and fell to 9 MiB after viewer shutdown. Reopening rendered the first tile again. These measurements include concurrent builds. They cover one generated 100-page scan and exclude the web view.

## Continuous integration

On Apple silicon with four build jobs and four test threads, 1,502 Rust tests took 269.6 seconds with Cargo. Two runs against the same programs with nextest took 160.1 and 153.3 seconds. With external libraries retained, the workspace compile samples were 128.3, 115.7 and 113.8 seconds before setting the CI development profile for the imaging and resize packages to level 1, and 92.4 and 84.0 seconds afterwards. These samples exclude hosted queues, setup, browser tests and packaging.

The two-package experiment missed the restoration test’s 60-second deadline on Linux with the optional models installed. CI now keeps imaging at level 2, runs that test on its own and uses level 1 only for resizing. The two-package compile times above do not measure this configuration.

With the revised settings on Apple silicon, four nextest threads ran all 1,502 enabled tests in 157.7 seconds. This run used the local translation and restoration models and the media engine. The model installation and use test took 7.1 seconds. These times exclude compilation.
