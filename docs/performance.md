# Performance

Measured on 22 December 2026. These are results from a virtual Linux machine without a graphics card. **The reference Mac and Windows laptop have not been measured**, so the brief's targets are not confirmed there.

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
