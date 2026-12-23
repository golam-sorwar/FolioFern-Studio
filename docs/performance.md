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

## Packaged application, Home screen

| Measurement | Result | Target |
| --- | --- | --- |
| Window drawn, five starts after the first | 0.48 to 0.53 s | within 2 s |
| Window drawn, first ever start (earlier build) | 2.7 s | no target |
| Memory, all processes | 211 MiB | **200 MiB, missed by 11 MiB** |
| Idle processor use over 30 s | 0.1% of one core | below 1% |

Memory is proportional set size: 101 MiB web view page, 78 MiB application, 21 MiB web view network process, 9 MiB worker. Without a graphics device the web view emulated one, which took 382 MiB in total. The application now turns that off in this case only. Figures with a real graphics card will differ.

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
