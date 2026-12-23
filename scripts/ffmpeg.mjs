#!/usr/bin/env node
// Builds the media engine for the installers from its pinned sources: `node scripts/ffmpeg.mjs [windows-x64]`.
// The result is vendor/ffmpeg with two programs of their own, their licences and how they were built.
// Only free licences without the GPL, no network code, and only the formats the application offers or reads.
// Needs a C and C++ compiler, make, CMake, Meson, NASM and pkg-config. The Windows programs are built on Linux with MinGW-w64.
// `node scripts/ffmpeg.mjs --sources <folder>` collects the exact sources, which are published beside the installers.
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { availableParallelism, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const engines = JSON.parse(readFileSync(join(root, 'packaging/engines.json'), 'utf8'));
const pins = engines.media;
const args = process.argv.slice(2);
const windows = args.includes('windows-x64') || process.platform === 'win32';
const mac = !windows && process.platform === 'darwin';
const linux = !windows && !mac;
const arm = !windows && process.arch === 'arm64';
const system = `${windows ? 'windows' : mac ? 'macos' : 'linux'}-${arm ? 'arm64' : 'x64'}`;
const exe = windows ? '.exe' : '';
const out = join(root, 'vendor/ffmpeg');
const jobs = process.env.FF_JOBS ?? String(availableParallelism());
const run = (f, a, o = {}) => execFileSync(f, a, { stdio: 'inherit', ...o });

/** Fetches a source archive and keeps it only when it is exactly the recorded one. */
function download(name, to) {
  const { url, sha256 } = pins[name];
  run('curl', ['-fsSL', '--retry', '3', '-o', to, url]);
  const got = createHash('sha256').update(readFileSync(to)).digest('hex');
  if (got === sha256) return;
  rmSync(to);
  throw new Error(`${name} does not match its recorded digest (got ${got}).`);
}

// Every Mac has Apple's own encoder, so only the other systems carry one for H.264.
const used = Object.keys(pins).filter((n) => !(mac && n === 'openh264'));

const list = (kind, names) => `--enable-${kind}=${names.trim().split(/\s+/).join(',')}`;
/** What the interface offers to make. */
const makes = [
  list('muxer', 'mp4 mov ipod matroska webm avi mpeg1system mpegts flv gif mp3 wav aiff flac adts ogg opus null'),
  list(
    'encoder',
    `libvpx_vp8 libvpx_vp9 libsvtav1 mpeg4 mpeg2video gif aac libmp3lame mp2 libopus libvorbis flac pcm_s16le
     pcm_s16be pcm_s24le pcm_s24be prores_ks png mjpeg movtext webvtt ass subrip wrapped_avframe rawvideo`,
  ),
  // Subtitles and pictures of their own, and the plain samples a waveform is drawn from.
  '--enable-muxer=srt,webvtt,ass,image2,pcm_s16le,rawvideo',
  list(
    'filter',
    `acrossfade adelay afade afftdn aformat alimiter alphaextract alphamerge amix anull anullsrc apad aresample aselect asetpts
     asplit atempo atrim chromakey color colorkey concat crop despill format fps gblur hflip loudnorm null overlay pad
     palettegen paletteuse pan scale select setparams setpts setsar settb silencedetect split transpose trim vflip volume`,
  ),
];
/**
 * What people have: phones, cameras, old computers and the web. Raw pictures and samples only serve the tests. The
 * second list is read only when the application made or checked the file itself.
 */
const containers = [
  list('demuxer', 'mov matroska avi mpegps mpegts mpegvideo m4v flv gif mp3 wav flac aac ogg aiff asf ac3 rawvideo pcm_s16le'),
  list('demuxer', 'concat ffmetadata srt webvtt ass image_png_pipe image_jpeg_pipe'),
  list(
    'parser',
    `aac aac_latm ac3 amr av1 dca dnxhd dvbsub dvdsub flac gif gsm h263 h264 hevc mjpeg mlp mpeg4video mpegaudio mpegvideo
     opus png vc1 vorbis vp3 vp8 vp9`,
  ),
];
/** Enough to tell the size, the colours and the length of files whose container does not say. */
const glance = list('decoder', 'h264 libdav1d vp8 vp9 mpeg1video mpeg2video mpeg4 aac ac3 eac3 dca mp2 mp3 vorbis flac');
const reads = [
  list(
    'decoder',
    `h264 libdav1d vp8 vp9 libvpx_vp9 vp6 vp6a vp6f vp3 theora mpeg4 msmpeg4v1 msmpeg4v2 msmpeg4v3 mpeg1video mpeg2video mpegvideo
     h263 h263i h263p flv wmv1 wmv2 wmv3 vc1 mjpeg mjpegb prores dnxhd dvvideo cinepak svq1 svq3 indeo3 indeo4 indeo5 rpza
     qtrle msrle msvideo1 huffyuv ffvhuff ffv1 utvideo rawvideo v210 gif png
     aac aac_latm ac3 eac3 dca truehd mlp mp1 mp2 mp3 opus vorbis flac alac amrnb amrwb wmav1 wmav2 wmapro wmalossless
     wmavoice qdm2 gsm_ms speex pcm_alaw pcm_mulaw pcm_u8 pcm_s8 pcm_s16le pcm_s16be pcm_s24le pcm_s24be pcm_s32le pcm_s32be
     pcm_f32le pcm_f32be pcm_f64le pcm_f64be pcm_bluray pcm_dvd adpcm_ms adpcm_ima_wav adpcm_ima_qt adpcm_swf adpcm_yamaha
     ass ssa subrip srt webvtt movtext text dvbsub dvdsub pgssub`,
  ),
  list(
    'bsf',
    `aac_adtstoasc av1_frame_merge av1_frame_split dump_extradata eac3_core extract_extradata h264_mp4toannexb
     hevc_mp4toannexb mov2textsub mpeg4_unpack_bframes null pcm_rechunk pgs_frame_merge remove_extradata text2movsub vp9_raw_reorder
     vp9_superframe vp9_superframe_split`,
  ),
];

function build(at) {
  const host = 'x86_64-w64-mingw32';
  const tool = (n) => (windows ? `${host}-${n}` : n);
  // The variant with POSIX threads, which the C++ library needs. Everything is linked into the programs.
  const [cc, cxx] = windows ? [`${host}-gcc-posix`, `${host}-g++-posix`] : mac ? ['clang', 'clang++'] : ['gcc', 'g++'];
  const made = join(at, 'made');
  const env = { ...process.env, PKG_CONFIG_LIBDIR: join(made, 'lib/pkgconfig'), PKG_CONFIG_PATH: '', LC_ALL: 'C' };
  if (mac) env.MACOSX_DEPLOYMENT_TARGET = '12.0';
  for (const n of ['CFLAGS', 'CXXFLAGS', 'CPPFLAGS', 'LDFLAGS']) delete env[n];
  const src = (n) => join(at, n);
  const go = (n, f, a, more = {}) => run(f, a, { cwd: src(n), env: { ...env, ...more } });
  const make = (n, ...a) => go(n, 'make', ['-j', jobs, ...a]);

  mkdirSync(join(made, 'lib/pkgconfig'), { recursive: true });
  for (const n of used) {
    const archive = join(at, `${n}.tgz`);
    download(n, archive);
    mkdirSync(src(n));
    // Test pictures and videos of the libraries are not needed.
    run('tar', ['-xzf', archive, '-C', src(n), '--strip-components=1', ...(n === 'openh264' ? ['--exclude=*/res/*'] : [])]);
    rmSync(archive);
  }

  const cmake = (n, ...a) => {
    const cross = windows
      ? ['-DCMAKE_SYSTEM_NAME=Windows', '-DCMAKE_SYSTEM_PROCESSOR=x86_64', `-DCMAKE_RC_COMPILER=${tool('windres')}`]
      : [];
    const common = [
      '-DCMAKE_BUILD_TYPE=Release',
      `-DCMAKE_C_COMPILER=${cc}`,
      `-DCMAKE_CXX_COMPILER=${cxx}`,
      `-DCMAKE_INSTALL_PREFIX=${made}`,
      `-DCMAKE_PREFIX_PATH=${made}`,
      '-DCMAKE_INSTALL_LIBDIR=lib',
      '-DCMAKE_POSITION_INDEPENDENT_CODE=ON',
      '-DCMAKE_POLICY_VERSION_MINIMUM=3.5',
      '-DBUILD_SHARED_LIBS=OFF',
      '-DBUILD_TESTING=OFF',
      ...cross,
    ];
    go(n, 'cmake', ['-S', '.', '-B', 'out', ...common, ...a]);
    go(n, 'cmake', ['--build', 'out', '--target', 'install', '-j', jobs]);
  };

  if (windows) make('zlib', '-f', 'win32/Makefile.gcc', `PREFIX=${host}-`, 'libz.a');
  else {
    go('zlib', './configure', ['--static'], { CC: cc, CFLAGS: '-O2 -fPIC' });
    make('zlib', 'libz.a');
  }
  mkdirSync(join(made, 'include'), { recursive: true });
  copyFileSync(join(src('zlib'), 'libz.a'), join(made, 'lib/libz.a'));
  for (const h of ['zlib.h', 'zconf.h']) copyFileSync(join(src('zlib'), h), join(made, 'include', h));

  cmake('ogg', '-DINSTALL_DOCS=OFF');
  cmake('vorbis');
  cmake('opus');
  cmake('svtav1', '-DBUILD_APPS=OFF', '-DEXCLUDE_HASH=ON', '-DSVT_AV1_LTO=OFF', '-DENABLE_AVX512=OFF');

  const machine = windows ? [`--host=${host}`] : mac && arm ? ['--build=aarch64-apple-darwin'] : [];
  const quiet = ['--disable-shared', '--enable-static', '--disable-frontend', '--disable-decoder', '--disable-gtktest', '--with-pic'];
  go('lame', './configure', [...machine, ...quiet, `--prefix=${made}`], { CC: cc, CFLAGS: '-O2' });
  make('lame', 'install');

  const kind = windows ? 'x86_64-win64-gcc' : mac ? `${arm ? 'arm64' : 'x86_64'}-darwin23-gcc` : `${arm ? 'arm64' : 'x86_64'}-linux-gcc`;
  // Its decoder for VP9 is the one that reads transparency.
  const without = ['examples', 'tools', 'docs', 'unit-tests', 'vp8-decoder'].map((n) => `--disable-${n}`);
  go('libvpx', './configure', [`--target=${kind}`, `--prefix=${made}`, '--enable-pic', ...without], {
    CC: cc,
    CXX: cxx,
    ...(windows ? { CROSS: `${host}-` } : {}),
  });
  make('libvpx', 'install');

  const meson = ['setup', 'out', '--buildtype=release', '--default-library=static', `--prefix=${made}`, '--libdir=lib'];
  if (windows) {
    const programs = Object.entries({ c: cc, cpp: cxx, ar: tool('ar'), strip: tool('strip'), windres: tool('windres') });
    writeFileSync(
      join(src('dav1d'), 'cross.txt'),
      `[binaries]\n${programs.map(([k, v]) => `${k} = '${v}'`).join('\n')}\n[host_machine]\nsystem = 'windows'\ncpu_family = 'x86_64'\ncpu = 'x86_64'\nendian = 'little'\n`,
    );
    meson.push('--cross-file', 'cross.txt');
  }
  go('dav1d', 'meson', [...meson, '-Denable_tools=false', '-Denable_tests=false'], windows ? {} : { CC: cc });
  go('dav1d', 'meson', ['compile', '-C', 'out', '-j', jobs]);
  go('dav1d', 'meson', ['install', '-C', 'out']);

  if (used.includes('openh264')) {
    const goal = windows ? ['OS=mingw_nt', 'ARCH=x86_64'] : [];
    make('openh264', 'install-static', ...goal, `CC=${cc}`, `CXX=${cxx}`, `AR=${tool('ar')}`, `PREFIX=${made}`);
    // The C++ library goes into the program, so no particular version has to be on the computer.
    const pc = join(made, 'lib/pkgconfig/openh264.pc');
    writeFileSync(pc, readFileSync(pc, 'utf8').replaceAll('-lstdc++', '-l:libstdc++.a'));
  }

  // Relative folders, so the recorded line says nothing about the computer that built it.
  const common = [
    '--prefix=/ffmpeg',
    '--disable-everything',
    '--disable-autodetect',
    '--disable-network',
    '--disable-doc',
    '--disable-debug',
    '--disable-avdevice',
    '--disable-shared',
    '--enable-static',
    '--enable-pic',
    '--enable-zlib',
    '--enable-libdav1d',
    '--enable-protocol=file,pipe',
    '--pkg-config=pkg-config',
    '--pkg-config-flags=--static',
    '--extra-cflags=-I../made/include',
    `--extra-ldflags=${windows ? '-static ' : ''}-L../made/lib`,
    `--cc=${cc}`,
    `--cxx=${cxx}`,
    ...containers,
  ];
  if (!windows) common.push('--extra-libs=-lm');
  if (linux) common.push('--extra-ldexeflags=-pie -static-libgcc');
  if (windows) common.push('--enable-cross-compile', '--target-os=mingw32', '--arch=x86_64', `--cross-prefix=${host}-`, '--enable-w32threads');
  // Patents on HEVC need a decision by the owner, as for HEIC pictures. Without it such videos can only be copied.
  if (engines.mediaOptions.readHevc) common.push('--enable-decoder=hevc');

  const libraries = ['libmp3lame', 'libopus', 'libsvtav1', 'libvorbis', 'libvpx'].map((n) => `--enable-${n}`);
  const convert = [...common, '--disable-ffplay', '--disable-ffprobe', ...libraries, ...makes, ...reads];
  if (used.includes('openh264')) convert.push('--enable-libopenh264', '--enable-encoder=libopenh264');
  if (mac) convert.push('--enable-videotoolbox', '--enable-encoder=h264_videotoolbox,hevc_videotoolbox');
  if (windows) convert.push('--enable-mediafoundation', '--enable-d3d11va', '--enable-encoder=h264_mf,hevc_mf');
  // Looking at a file takes a fraction of the parts, so that program is built apart and stays small.
  const look = [...common, '--disable-programs', '--enable-ffprobe', ...['avfilter', 'swscale', 'swresample'].map((n) => `--disable-${n}`), glance];
  const lines = { ffmpeg: convert, ffprobe: look };
  for (const [program, flags] of Object.entries(lines)) {
    const dir = `${program}-out`;
    mkdirSync(src(dir), { recursive: true });
    go(dir, '../ffmpeg/configure', flags);
    const config = readFileSync(join(src(dir), 'config.h'), 'utf8');
    if (!config.includes('#define FFMPEG_LICENSE "LGPL version 2.1 or later"')) throw new Error('The media engine must stay under the LGPL.');
    // A name that does not exist only gives a warning and would leave a format out.
    const parts = readFileSync(join(src(dir), 'config_components.h'), 'utf8');
    for (const [, kind, names] of flags.join(' ').matchAll(/--enable-(encoder|decoder|muxer|demuxer|parser|filter|bsf)=(\S+)/g))
      for (const n of names.split(','))
        if (!parts.includes(`#define CONFIG_${n.toUpperCase()}_${kind.toUpperCase()} 1`)) throw new Error(`FFmpeg has no ${kind} ${n}.`);
    make(dir, `${program}${exe}`);
  }

  const fresh = `${out}.new`;
  rmSync(fresh, { recursive: true, force: true });
  mkdirSync(fresh, { recursive: true });
  for (const n of ['ffmpeg', 'ffprobe']) {
    copyFileSync(join(src(`${n}-out`), n + exe), join(fresh, `quirehut-${n}${exe}`));
    chmodSync(join(fresh, `quirehut-${n}${exe}`), 0o755);
  }
  const line = '='.repeat(78);
  const texts = used.flatMap((n) =>
    pins[n].licenseFiles.map((f) => `${line}\n${n} ${pins[n].version}: ${f}\n${line}\n\n${readFileSync(join(src(n), f), 'utf8').trim()}\n`),
  );
  writeFileSync(join(fresh, 'LICENSES.txt'), texts.join('\n'));
  writeFileSync(join(fresh, 'BUILD.txt'), about(lines));
  rmSync(out, { recursive: true, force: true });
  renameSync(fresh, out);
}

/** What the LGPL asks us to say: what it is, where its source is, how it was built, and that it can be replaced. */
function about(lines) {
  const quoted = Object.entries(lines).map(
    ([program, flags]) => `${program}:\n../ffmpeg/configure ${flags.map((f) => (/\s/.test(f) ? `'${f}'` : f)).join(' \\\n  ')}\n`,
  );
  return `The video and sound engine of this application (${system})

quirehut-ffmpeg and quirehut-ffprobe are the programs ffmpeg and ffprobe of the FFmpeg project, under
the GNU Lesser General Public License, version 2.1 or later. The application starts them as
separate programs. They are built without changes to the source, and contain no part that is
under the GPL and none that can use a network. All licences are in LICENSES.txt.

You may replace both programs with your own build of FFmpeg. Keep their names.

Sources, with the SHA-256 digest of each archive. The same archives are published as
QuireHut-media-source.tar beside the installers of each version.

${used.map((n) => `${n} ${pins[n].version} (${pins[n].license})\n  ${pins[n].url}\n  ${pins[n].sha256}`).join('\n')}

Everything is done by scripts/ffmpeg.mjs in the source of the application. FFmpeg is configured with:

${quoted.join('\n')}
Patents: the licences above cover the copyright. H.264, HEVC and AAC may be covered by patents in some
countries. ${
    used.includes('openh264')
      ? "OpenH264 is compiled from Cisco's source here. Cisco pays the patent fees only for the\nprograms it hands out itself, so that does not extend to this build."
      : 'H.264 and HEVC are written by the encoders of macOS.'
  }
`;
}

if (args[0] === '--sources') {
  const to = resolve(args[1]);
  mkdirSync(to, { recursive: true });
  for (const n of Object.keys(pins)) download(n, join(to, `${n}-${pins[n].version}.tar.gz`));
  copyFileSync(fileURLToPath(import.meta.url), join(to, 'ffmpeg.mjs'));
  copyFileSync(join(root, 'packaging/engines.json'), join(to, 'engines.json'));
} else {
  const digest = createHash('sha256').update(readFileSync(fileURLToPath(import.meta.url))).update(JSON.stringify([pins, engines.mediaOptions])).digest('hex');
  const mark = `${system} ${digest}`;
  const built = join(out, '.built');
  if (!existsSync(built) || readFileSync(built, 'utf8') !== mark) {
    if (process.platform === 'win32')
      throw new Error('The media engine for Windows is built on Linux: node scripts/ffmpeg.mjs windows-x64. Copy vendor/ffmpeg from there.');
    // A short neutral folder, since parts of its name end up in messages of the engine.
    const at = process.env.FF_MEDIA_WORK ?? join(process.platform === 'linux' ? '/tmp' : tmpdir(), 'ff-media');
    if (existsSync(at)) throw new Error(`${at} exists already. Another build may be running; remove it if not.`);
    mkdirSync(at, { recursive: true });
    try {
      build(at);
      writeFileSync(built, mark);
    } finally {
      if (!process.env.FF_MEDIA_KEEP) rmSync(at, { recursive: true, force: true });
    }
  }
  console.log(`The media engine for ${system} is ready.`);
}
