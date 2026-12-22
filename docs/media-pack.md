# Optional offline FFmpeg pack

FolioFern runs FFmpeg and FFprobe as separate local processes. Default builds ship neither executable. No download runs when a user opens a media file. The worker looks for a pair in the packaged `engines/ffmpeg` directory, then in fixed system directories. On Unix these are `/usr/bin`, `/opt/homebrew/bin` and `/usr/local/bin`. On Windows the directory is `C:\Program Files\FFmpeg\bin`. PDF and picture tools work independently.

## Packaging a reviewed build

1. Obtain or compile a maintained, self-contained pair for the exact Rust host triple. Use `--disable-network`, omit `--enable-nonfree` and shared FFmpeg libraries, and use only redistributable dependencies. Make both programs executable on Unix. On macOS sign the nested programs with the distribution identity and hardened runtime before hashing. Verify OS and architecture compatibility on a clean machine.
2. Review [FFmpeg's licensing guidance](https://ffmpeg.org/legal.html), the actual build configuration, source and all enabled libraries. Check codec patents and distribution rights for the intended markets. Enabling libx264 or libx265 normally requires a GPL build. Keep the programs independent of the Apache-licensed app. The automated checks cannot establish licence compliance.
3. Put the files below in `vendor/ffmpeg/<host-triple>/`. Include all corresponding source, local modifications, build scripts and any required relinking materials in `SOURCE.tar.gz`. Include complete licences, attribution and build details in `LICENSES.txt`, and list every included component in the separate CycloneDX `sbom.cdx.json`. These files ship with the tools.
4. Create `manifest.json` using the structure below. Use the exact version token printed by both programs with `-version` and the SPDX identifier matching the reviewed distribution. For Windows include the `.exe` suffix in both filenames and digest keys. Only set the review flag after completing the review.

```json
{
  "target": "x86_64-unknown-linux-gnu",
  "version": "REPLACE",
  "license": "LGPL-2.1-or-later",
  "redistributionReviewed": true,
  "sha256": {
    "ffmpeg": "REPLACE",
    "ffprobe": "REPLACE",
    "LICENSES.txt": "REPLACE",
    "SOURCE.tar.gz": "REPLACE",
    "sbom.cdx.json": "REPLACE"
  }
}
```

5. Pin the reviewed manifest's lowercase SHA-256 digest independently in the build environment as `FF_MEDIA_PACK_SHA256`. Keep the staging directory immutable throughout packaging. Run `node scripts/package.mjs` as usual. The packaging script verifies the manifest and files before executing the two version checks. It only includes the six named files. Unset the variable to restore standard builds.
6. Install the package on a clean offline target with no system FFmpeg. Test probing, encoding and reopening representative clips and verify executable permissions, signing, source and notices. Confirm that a software encoder is available for each advertised format. The presence of an encoder in `ffmpeg -encoders` cannot guarantee a working GPU driver. Test VideoToolbox, NVENC, Quick Sync, AMF and VAAPI on the corresponding devices and exercise CPU fallback separately. Linux VAAPI currently targets `/dev/dri/renderD128`.
