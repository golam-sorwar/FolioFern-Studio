# Performance

The [mixed order benchmark](benchmarks.md#mixed-order-on-macos) took 4.98 s on macOS arm64. The maximum resident set reported by `/usr/bin/time -l` was 327,254,016 bytes. This is a debug process measurement and does not establish a combined peak for all processes.

## JSON Studio

[Formatting 10,000 generated records](benchmarks.md#json-studio-formatting-on-macos) took a median of 28.58 ms in the local processing function. The page schedules larger previews after a pause in typing and discards superseded results. This measurement excludes the interface.

## macOS engine sample

Run `FF_PROFILE=debug node scripts/measure.mjs` after `cargo all`. On the same Mac, resizing a 12 MP JPEG to 1920 pixels took 0.34 s. Encoding to at most 200 KB took 2.85 s. The highest sampled combined resident memory of the harness and direct workers was 276 MiB. The first tile of a 100-page scan took 0.03 s. Cancelling AVIF took 0.01 s. Resident memory rose from 165 to 175 MiB over 30 further openings and closes. Two endpoints cannot establish whether growth continues. Repeat on release builds and measure native startup and idle CPU separately.

A local development launch on the same host reached a visible 1254 × 784 window in 4.468 s including the build and development server. The window appeared 1.309 s after first observing the native process. A single sample 12 s later showed 0.0% CPU and 134,240 KiB RSS for that process. This sample excludes WebKit helpers. See the [isolated app sample](benchmarks.md#mac-startup-and-viewer-lifetime) for warm launch and two minutes of main process CPU measurements.

## Earlier Linux measurements

Measured on 22 December 2026. These are results from a virtual Linux machine without a graphics card. **Release results on the reference Mac and Windows laptop are pending**, so the brief's targets are not confirmed there.

## Engine

Measured on 4 × Intel(R) Xeon(R) Processor @ 2.10GHz, 16 GiB, linux x64.

| Measurement | Result | Target |
| --- | --- | --- |
| 12 MP JPEG to 1920 px JPEG | 0.48 s | within 3 s |
| 12 MP JPEG to at most 200 KB | 1.93 s | no target |
| Highest memory during these jobs | 165 MiB | below 512 MiB |
| First page of a 100-page scan | 0.07 s | within 1.5 s |
| Memory after 30 more openings | 422 MiB, then 428 MiB | no steady growth |
| Cancelling a running AVIF export | 0.02 s | within 2 s |

Repeat with `node scripts/measure.mjs`.

## Queue, copies and starts

Measured on 23 December 2026 on the same kind of machine, a virtual one with 4 cores that other builds used at the same time. Load is the average of one minute. These are development builds, whose own code is not optimised.

| Measurement | Result | Load | Target |
| --- | --- | --- | --- |
| 5,000 small pictures resized and saved | None lost; 4,718 of them in 76 s | 3.4 to 8.7 | no target |
| Pausing, reordering and cancelling that queue | 6 ms, 0.2 ms and 25 ms; 22, 7 and 58 ms at load 12.8 | 3.4 | 150 ms for cancelling |
| 50 heavy AVIF exports of 1.4 MP with Balanced | 482 s, never more than 2 at once | 9.8 | bounded |
| Cancelling an AVIF export, 10 times | Heard after 0.07 ms, 1.2 ms at most | 7.7 | 150 ms |
| 30 openings and closings of the engine | 28 ms in the middle, no open files or folders left | 7.7 | no growth |
| Window drawn, 30 starts after the first | 0.62 to 1.24 s, 0.97 s in the middle | 4 | within 2 s |
| Idle processor use over 30 s, Home screen | below 0.1% of one core | 4 | below 1% |

The first five are printed by `FF_FULL=1 cargo test -p ff-broker --test queue -- --test-threads=1 --nocapture`. The window was drawn on a virtual screen without a graphics card, and each start ended by a signal.

## Packaged application, Home screen

| Measurement | Result | Target |
| --- | --- | --- |
| Window drawn, five starts after the first | 0.48 to 0.53 s | within 2 s |
| Window drawn, first ever start (earlier build) | 2.7 s | no target |
| Memory, all processes | 211 MiB | **200 MiB, missed by 11 MiB** |
| Idle processor use over 30 s | 0.1% of one core | below 1% |

Memory is proportional set size: 101 MiB web view page, 78 MiB application, 21 MiB web view network process, 9 MiB worker. Without a graphics device the web view emulated one, which took 382 MiB in total. The application now turns that off in this case only. Figures with a real graphics card will differ.

The background shapes move only when **Movement** is set to **More**. Moving all the time, they kept a processor core busy where there is no graphics card.

## Writing Markdown

Measured on 23 December 2026 with `FF_PROFILE=release node tests/ui/writing-speed.mjs` on 4 × Intel(R) Xeon(R) Processor @ 2.10GHz, 16 GiB, linux x64, in Chromium with source and preview side by side. Other programs were running on this machine. “Key” is the time from pressing a key to the end of the next drawn frame, over 120 keys (60 for 10 MB).

| Document | First view | Key, median | Key, p95 | Preview behind the key, p95 |
| --- | --- | --- | --- | --- |
| 100 KB | 0.29 s | 17 ms | 31 ms (target: below 100 ms) | 61 ms |
| 1 MB | 0.69 s | 27 ms | 62 ms | 134 ms |
| 10 MB | 2.2 s | 24 ms | 43 ms | 396 ms |
| Table, 200 rows of 12 columns | 0.30 s | 18 ms | 35 ms | 1.7 s: it waits for a pause in writing |
| Table, 5,000 rows of 6 columns | 0.33 s | 16 ms | 88 ms | 1.0 s |

Opening 10 MB took 119 MiB more in the page and 364 MiB more in the worker and the application core together. After opening and closing a 1 MB document 30 times, the page held 10.8 MiB of live data, after 10 times 10.4 MiB; the worker and the core stayed at 85 MiB.

A change to a document with more than a thousand messages, such as broken links, makes the engine read all of it again. At 10 MB that takes about 1.2 s, during which writing goes on and the preview waits.

## Batch

500 photos of 1600 × 1200 pixels, resized to 800 × 600 with the balanced setting: 17.6 s. One extra damaged file was reported by name and did not stop the others. All originals were byte-identical afterwards.

## Text recognition

Error rates on synthetic pages of four lines. The degraded copy has half the resolution, a slight turn, blur, noise and low contrast. Real scans will be harder.

| Language | Clean: characters | Clean: words | Degraded: characters | Degraded: words |
| --- | --- | --- | --- | --- |
| English | 0.0% | 0.0% | 0.0% | 0.0% |
| Portuguese | 0.0% | 0.0% | 0.0% | 0.0% |
| Spanish | 0.0% | 0.0% | 0.9% | 5.0% |
| Bengali | 0.7% | 4.5% | 0.7% | 4.5% |

Use `FF_PROFILE=debug node scripts/measure.mjs --long` to sample memory after each ten openings, check that the viewer stops once no document remains and render a tile again. When all document sessions are closed the viewer now becomes eligible for shutdown after ten seconds of inactivity. The broker checks every five seconds. Open sessions keep the selected resource profile.

## Continuous integration

The [local build and test measurements](benchmarks.md#continuous-integration) cover Rust checks on Apple silicon. Hosted runners vary in speed and availability. The job summary separates waiting for a runner from time spent on the job. The compiler report records which libraries needed work even on a cache hit.
