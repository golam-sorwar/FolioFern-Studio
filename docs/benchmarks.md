# Local engine checks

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
