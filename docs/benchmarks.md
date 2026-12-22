# Local engine checks

These measurements come from a single Linux development run. They cover individual engines. They do not measure packaged application performance.

## PDF compression

The test generated one 894,762-byte PDF with a 1600 × 1200 textured JPEG and searchable text. PDFium reopened every output, extracted matching text and rendered the page at 144 DPI. PSNR covers only the picture region. Higher RGB PSNR indicates pixels closer to the original rendering.

| Method | Output bytes | Reduction | RGB PSNR | Elapsed |
| --- | ---: | ---: | ---: | ---: |
| Ghostscript 10.05.1 ebook | 71,987 | 91.95% | 29.82 dB | 337 ms |
| FolioFern Screen | 66,400 | 92.58% | 32.11 dB | 79 ms |
| FolioFern with a 100,000-byte target | 93,054 | 89.60% | 38.48 dB | 1,412 ms |

The target search kept more detail on this page and finished 6,946 bytes under budget. Ghostscript timing includes launching the process and reading the output. FolioFern ran in memory. The presets have different quality settings, so the timings cannot establish a general speed advantage. This fixture does not establish how small a particular customer PDF can get.

With the project PDFium engine and Ghostscript installed, run the following command.

```sh
cargo test -p ff-pdf --test compression_benchmark -- --ignored --nocapture
```

## Image and media checks

An isolated build with HEIF enabled passed eight selected image regressions in 30.75 seconds. They covered HEIC input, JPEG density and progressive encoding, exact WebP graphics, animation timing and transparency, long GIF inspection and rejection of lossy changes in lossless mode. Four selected image tests also passed in the workspace.

An isolated FFmpeg 7.1.5 test used one second of synthetic 160 × 96 video at 24 fps with a sine tone. All 23 outputs reopened with FFprobe in a 53.07-second run. The cases covered 17 formats, three codec selections, a hardware request, a trim with resizing and frame-rate adjustment, and audio filtering. A hardware request can fall back to software.

The checks leave sustained 4K throughput, VFR synchronisation, GPU usage, peak memory, battery impact, high-volume recovery and desktop responsiveness unmeasured. Successful probing alone cannot establish audiovisual quality.
