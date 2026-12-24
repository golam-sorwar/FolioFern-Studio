import type { Kind } from '@/bindings/Kind';
import type { Field, Tool, Values } from './tools';

const choices = (values: string[]): [string, string][] => values.map((v) => [v, v.toUpperCase()]);
const knob = (key: string, label: string, unit: string, min: number, max?: number, decimal = false): Field => ({
  key,
  label,
  type: 'number',
  value: null,
  optional: true,
  advanced: true,
  min,
  max,
  unit,
  decimal,
});
const flag = (key: string, label: string): Field => ({ key, label, type: 'toggle', value: false, advanced: true });
const pick = (key: string, label: string, options: [string, string][], more: Partial<Field> = {}): Field =>
  ({ key, label, type: 'select', value: options[0]![0], options, ...more }) as Field;

/** A time as people write it: seconds, or minutes and hours with colons. */
export function readTime(text: string): number | null {
  const t = text.trim();
  if (!/^\d+(?::[0-5]?\d){0,2}(?:[.,]\d+)?$/.test(t)) return null;
  const seconds = t
    .replace(',', '.')
    .split(':')
    .reduce((sum, part) => sum * 60 + Number(part), 0);
  return seconds <= Number.MAX_SAFE_INTEGER ? seconds : null;
}
export function writeTime(time: number): string {
  const cents = Math.max(0, Math.round(time * 100));
  const [h, m, sec] = [Math.floor(cents / 360000), Math.floor(cents / 6000) % 60, Math.floor(cents / 100) % 60];
  const two = (n: number) => String(n).padStart(2, '0');
  return `${h ? `${h}:${two(m)}` : m}:${two(sec)}.${two(cents % 100)}`;
}
/** Parts written as `0:05-0:09, 1:20-1:31`, or nothing when one of them makes no sense. */
export function readParts(text: string): [number, number][] | null {
  const out: [number, number][] = [];
  if (!text.trim()) return out;
  for (const group of text.trim().split(/(?:;|,\s|\n)\s*/)) {
    const parts = group.split(/[-–]/);
    let start = readTime(parts[0]!);
    if (start === null || parts.length < 2) return null;
    for (let i = 1; i < parts.length; i++) {
      const part = parts[i]!;
      if (i === parts.length - 1) {
        const end = readTime(part);
        if (end === null || end <= start) return null;
        out.push([start, end]);
        break;
      }
      // Between two dashes a comma may separate ranges or mark decimals.
      // Refuse ambiguous boundaries such as 1-2,3,5-6.
      const fields = part.split(',');
      if (fields.length < 2 || fields.length > 4) return null;
      let boundary: [number, number] | null = null;
      for (let j = 1; j < fields.length; j++) {
        const end = readTime(fields.slice(0, j).join(','));
        const next = readTime(fields.slice(j).join(','));
        if (end === null || next === null) continue;
        if (boundary) return null;
        boundary = [end, next];
      }
      if (!boundary || boundary[0] <= start) return null;
      out.push([start, boundary[0]]);
      start = boundary[1];
    }
  }
  return out;
}
export const writeParts = (parts: [number, number][]): string =>
  parts.map(([a, b]) => `${writeTime(a)}-${writeTime(b)}`).join(', ');
export function readTimes(text: string): number[] | null {
  // A comma between digits is decimal. Separate positions with spaces or semicolons.
  const all = text
    .trim()
    .split(/(?:,\s+|[\s;]+)/)
    .map(readTime);
  return all.every((t) => t !== null) ? all : null;
}
const mac = /Mac/.test(navigator.platform);
const windows = /Win/.test(navigator.platform);
/** The codecs this system can write. HEVC comes from macOS, or from the graphics card on Windows. */
const codecs: [string, string][] = [
  ['auto', 'Automatic'],
  ['h264', 'H.264'],
  ...(mac || windows ? [['hevc', windows ? 'HEVC · needs a graphics card that writes it' : 'HEVC'] as [string, string]] : []),
  ['av1', 'AV1'],
  ['vp8', 'VP8'],
  ['vp9', 'VP9'],
];
const encoding = (v: Values) => v.preset !== 'original';
const videoEdits: Field[] = [
  {
    key: 'rotation',
    label: 'Rotate',
    type: 'select',
    value: 'none',
    advanced: true,
    when: encoding,
    options: [
      ['none', 'Keep orientation'],
      ['right', '90° clockwise'],
      ['half', '180°'],
      ['left', '90° counterclockwise'],
    ],
  },
  { ...flag('flipHorizontal', 'Flip horizontally'), when: encoding },
  { ...flag('flipVertical', 'Flip vertically'), when: encoding },
  {
    key: 'crop',
    label: 'Shape',
    type: 'select',
    value: 'none',
    advanced: true,
    when: encoding,
    options: [
      ['none', 'Keep the shape'],
      ['portrait', 'Portrait · 9∶16'],
      ['square', 'Square · 1∶1'],
      ['landscape', 'Landscape · 16∶9'],
    ],
    hint: 'Applied after rotation and before resizing.',
  },
  pick(
    'fit',
    'To reach that shape',
    [
      ['crop', 'Cut off the sides'],
      ['blur', 'Whole picture on a blurred background'],
      ['bars', 'Whole picture with black bars'],
    ],
    { advanced: true, when: (v) => encoding(v) && v.crop !== 'none' },
  ),
  pick(
    'hdr',
    'HDR video',
    [
      ['keep', 'Keep HDR · saved as AV1'],
      ['standard', 'Convert to standard colours'],
    ],
    { advanced: true, when: encoding, hint: 'Only matters for videos recorded in HDR.' },
  ),
];
const tags: Field[] = ['Title', 'Artist', 'Album'].map((label) => ({
  key: label.toLowerCase(),
  label,
  type: 'text',
  value: '',
  optional: true,
  advanced: true,
  placeholder: 'Leave unchanged',
  when: (v: Values) => v.format !== 'aac',
}));
const audio: Field[] = [
  knob('audioKbps', 'Audio bitrate', 'kb/s', 1),
  knob('sampleRate', 'Sample rate', 'Hz', 1),
  knob('channels', 'Channels', '', 1, 8),
  pick(
    'channelMode',
    'Left and right',
    [
      ['keep', 'Keep as they are'],
      ['mono', 'Mix to mono'],
      ['left', 'Only the left side'],
      ['right', 'Only the right side'],
      ['swap', 'Swap the sides'],
    ],
    { advanced: true },
  ),
  knob('fadeIn', 'Fade in', 's', 0, 600, true),
  knob('fadeOut', 'Fade out', 's', 0, 600, true),
  { ...flag('normalize', 'Even out the loudness'), hint: 'Listens to the whole file first, then changes it as one.' },
  {
    ...knob('loudness', 'Loudness', 'LUFS', -40, -5, true),
    value: -16,
    when: (v: Values) => v.normalize === true,
    hint: '-14 for streaming, -16 for podcasts, -23 for broadcasting',
  } as Field,
  flag('denoise', 'Reduce noise'),
];
const parts: Field = {
  key: 'cuts',
  label: 'Parts to remove',
  type: 'text',
  value: '',
  optional: true,
  advanced: true,
  placeholder: '0:05-0:09, 1:20-1:31',
  when: encoding,
};
const lossless = ['wav', 'aiff', 'flac'];
const songs: Field[] = [
  pick(
    'rateMode',
    'Bitrate',
    [
      ['', 'Automatic'],
      ['constant', 'Constant'],
      ['variable', 'Variable'],
    ],
    { advanced: true, when: (v) => ['mp3', 'opus'].includes(String(v.format)) && !v.limit },
  ),
  pick(
    'bits',
    'Bit depth',
    [
      ['', 'As in the original'],
      ['16', '16-bit'],
      ['24', '24-bit'],
    ],
    { advanced: true, when: (v) => lossless.includes(String(v.format)) },
  ),
];
/** Limits for one purpose. The last ones used come back, see `firstValues`. */
const purpose = (preset: string, key: string, bytes: number, height: number): Field[] => {
  const when = (v: Values) => v.preset === preset && v.format !== 'gif';
  return [
    {
      key: `${key}Limit`,
      label: 'Target size',
      type: 'limit',
      value: bytes,
      when,
      hint: 'Change it to what your service allows.',
    },
    { key: `${key}Height`, label: 'Maximum height', type: 'number', value: height, min: 2, max: 16384, unit: 'px', when },
  ];
};
const small = ['email', 'messaging'];
const video: Field[] = [
  {
    key: 'preset',
    label: 'Quality',
    type: 'select',
    value: 'balanced',
    options: [
      ['original', 'Original · copy streams'],
      ['high', 'High quality'],
      ['balanced', 'Balanced'],
      ['small', 'Small file'],
      ['maximum', 'Maximum compression'],
      ['email', 'Email attachments'],
      ['messaging', 'Messaging'],
      ['web', 'Web publishing'],
      ['custom', 'Custom'],
    ],
  },
  {
    key: 'limit',
    label: 'Target size',
    type: 'limit',
    value: null,
    when: (v) => !['original', ...small].includes(String(v.preset)) && v.format !== 'gif',
    hint: 'Optional. Counts the length of the clip, every sound track and what the format adds.',
  },
  ...purpose('email', 'mail', 20_000_000, 480),
  ...purpose('messaging', 'chat', 16_000_000, 720),
  {
    key: 'codec',
    label: 'Video codec',
    type: 'select',
    value: 'auto',
    advanced: true,
    options: codecs,
    hint: 'H.264 plays almost everywhere. AV1 makes the smallest files but takes longer and needs newer players.',
  },
  { ...knob('height', 'Maximum height', 'px', 2), when: (v: Values) => !small.includes(String(v.preset)) || v.format === 'gif' },
  knob('fps', 'Frame rate', 'fps', 1, undefined, true),
  {
    ...knob('quality', 'Constant quality', '', 0, 51),
    hint: '0 looks best and 51 is smallest. The steps mean about the same for every codec.',
  },
  knob('bitrateKbps', 'Video bitrate', 'kb/s', 1),
  // macOS chooses its video chip by itself, and Linux has no encoder of this kind here.
  ...(windows
    ? [
        {
          ...flag('hardware', 'Use the graphics card'),
          hint: 'Faster for H.264. If the card can’t do it, the processor does.',
        },
      ]
    : []),
  flag('mute', 'Remove audio'),
];
export function mediaTool(isVideo: boolean): Tool {
  const noun = isVideo ? 'video' : 'audio';
  const formats = isVideo
    ? ['mp4', 'mov', 'mkv', 'avi', 'webm', 'm4v', 'mpeg', 'ts', 'flv', 'gif']
    : ['mp3', 'wav', 'flac', 'aiff', 'aac', 'm4a', 'ogg', 'opus'];
  const fields: Field[] = [
    { key: 'format', label: 'Save as', type: 'select', value: formats[0]!, options: choices(formats) },
    ...(isVideo
      ? [...video, ...videoEdits]
      : [
          {
            key: 'limit',
            label: 'Target size',
            type: 'limit' as const,
            value: null,
            when: (v: Values) => !lossless.includes(String(v.format)),
          },
          ...songs,
        ]),
    knob('start', 'Start at', 's', 0, undefined, true),
    knob('duration', 'Clip duration', 's', 0.001, undefined, true),
    parts,
    {
      ...knob('speed', 'Playback speed', '×', 0.25, 4, true),
      when: encoding,
      hint: '0.25× to 4×. Trim times refer to the original clip.',
    },
    ...audio,
    flag('stripMetadata', 'Remove original metadata'),
    ...(isVideo ? [] : tags),
    ...(isVideo
      ? []
      : [
          {
            ...flag('picture', 'Set an album cover'),
            when: (v: Values) => ['mp3', 'm4a', 'flac'].includes(String(v.format)),
          },
        ]),
  ];
  for (const field of fields) {
    if (!field.advanced || ['stripMetadata', 'mute', 'title', 'artist', 'album', 'picture'].includes(field.key)) continue;
    const visible = field.when;
    field.when = (v) => {
      if (!encoding(v) || (visible && !visible(v))) return false;
      const limit = v.preset === 'email' ? v.mailLimit : v.preset === 'messaging' ? v.chatLimit : v.limit;
      if (['quality', 'bitrateKbps'].includes(field.key) && limit) return false;
      if (field.key === 'quality' && v.bitrateKbps) return false;
      if (field.key === 'audioKbps' && ((!isVideo && v.limit) || lossless.includes(String(v.format)))) return false;
      if (['codec', 'quality', 'bitrateKbps', 'hardware'].includes(field.key) && v.format === 'gif') return false;
      if (
        ['audioKbps', 'normalize', 'loudness', 'denoise', 'sampleRate', 'channels', 'channelMode', 'fadeIn', 'fadeOut'].includes(
          field.key,
        ) &&
        (v.mute || v.format === 'gif')
      )
        return false;
      return true;
    };
  }
  return {
    id: 'convert-' + noun,
    group: isVideo ? 'Video Tools' : 'Audio Tools',
    icon: noun,
    name: isVideo ? 'Convert and compress video' : 'Convert and extract audio',
    aliases:
      formats.join(' ') +
      (isVideo ? ' rotate flip crop portrait landscape' : ' artist album title metadata') +
      ' speed trim encode compress batch extract sound film movie',
    summary: isVideo ? 'Change format, trim clips or fit a file size' : 'Trim sound, convert music or save audio from a video',
    view: 'form',
    many: true,
    kinds: isVideo ? ['media', 'image'] : ['media'],
    button: isVideo ? 'Process video' : 'Process audio',
    fields,
    ...(isVideo
      ? {}
      : {
          extra: {
            label: 'Album cover',
            hint: 'A picture that is stored in the sound file',
            kinds: ['image'] as Kind[],
            when: (v: Values) => v.picture === true && ['mp3', 'm4a', 'flac'].includes(String(v.format)),
          },
        }),
    build: (v: Values) => ({
      steps: [{ op: 'media', format: String(v.format), settings: gather(fields, v) }],
      pattern: '{stem}-converted.{ext}',
    }),
  };
}

/** Settings as the engine takes them: only what is shown and not left at its usual value. */
function gather(fields: Field[], v: Values, more: Record<string, unknown> = {}): Record<string, unknown> {
  const settings: Record<string, unknown> = {};
  for (const field of fields) {
    const x = v[field.key];
    if (field.key === 'format' || x === null || x === undefined || x === '' || (field.when && !field.when(v))) continue;
    if (field.key === 'cuts' || field.key === 'times') {
      const read = field.key === 'cuts' ? readParts(String(x)) : readTimes(String(x));
      if (read?.length) settings[field.key] = read;
    } else if (field.key === 'mailHeight' || field.key === 'chatHeight') settings.height = x;
    else if (field.key === 'bits') settings.bits = Number(x);
    else settings[field.type === 'limit' ? 'maxBytes' : field.key] = x;
  }
  return { ...settings, ...more };
}

const quality = (value = 'high'): Field => ({
  key: 'preset',
  label: 'Quality',
  type: 'select',
  value,
  options: [
    ['original', 'Original · copy without converting'],
    ['high', 'High quality'],
    ['balanced', 'Balanced'],
    ['small', 'Small file'],
  ],
});
/** The same without the choice to copy, for work that has to change the picture. */
const changed: Field = {
  key: 'preset',
  label: 'Quality',
  type: 'select',
  value: 'high',
  options: [
    ['high', 'High quality'],
    ['balanced', 'Balanced'],
    ['small', 'Small file'],
  ],
};
const videoFormats = ['mp4', 'mov', 'mkv', 'webm'];
const soundFormats = ['mp3', 'wav', 'flac', 'aiff', 'm4a', 'ogg', 'opus'];
const saveAs = (formats: string[]): Field => ({
  key: 'format',
  label: 'Save as',
  type: 'select',
  value: formats[0]!,
  options: choices(formats),
});
const percent = (key: string, label: string, value: number, max = 100, when?: (v: Values) => boolean): Field => ({
  key,
  label,
  type: 'number',
  value,
  min: 0,
  max,
  unit: '%',
  when,
});
const M: Kind[] = ['media'];
type Form = Extract<Tool, { view: 'form' }>;
const work = (
  t: Omit<Form, 'view' | 'kinds' | 'icon' | 'group'> & Partial<Pick<Form, 'icon' | 'kinds'>>,
  video = true,
): Tool => ({
  view: 'form',
  kinds: M,
  icon: video ? 'video' : 'audio',
  group: video ? 'Video Tools' : 'Audio Tools',
  ...t,
});
const step = (format: unknown, settings: Record<string, unknown>, pattern: string, combine = false) => ({
  steps: [{ op: 'media' as const, format: String(format), settings }],
  pattern,
  ...(combine ? { combine } : {}),
});

function splitting(video: boolean): Tool {
  const by = (...all: string[]) => {
    return (v: Values) => all.includes(String(v.by));
  };
  const fields: Field[] = [
    {
      key: 'by',
      label: 'Divide',
      type: 'select',
      value: 'duration',
      options: [
        ['duration', 'Every few seconds'],
        ['count', 'Into equal parts'],
        ['size', 'By file size'],
        ['times', 'At chosen times'],
        ['chapters', 'At chapters'],
        ['silence', 'At silence'],
      ],
    },
    {
      key: 'every',
      label: 'Length of a part',
      type: 'number',
      value: 60,
      min: 0.1,
      unit: 's',
      decimal: true,
      when: by('duration'),
    },
    { key: 'count', label: 'Number of parts', type: 'number', value: 2, min: 2, max: 1000, when: by('count') },
    {
      key: 'megabytes',
      label: 'Largest part',
      type: 'number',
      value: 25,
      min: 0.05,
      unit: 'MB',
      decimal: true,
      when: by('size'),
    },
    {
      key: 'times',
      label: 'Times',
      hint: 'Separate times with spaces. A comma between digits is a decimal point.',
      type: 'text',
      value: '',
      placeholder: '1:30 4:05.5 12:00',
      when: by('times'),
    },
    {
      key: 'silenceSeconds',
      label: 'Shortest silence',
      type: 'number',
      value: 0.7,
      min: 0.05,
      max: 60,
      unit: 's',
      decimal: true,
      when: by('silence'),
    },
    {
      key: 'silenceDb',
      label: 'Counts as silence below',
      type: 'number',
      value: -40,
      min: -90,
      max: -10,
      unit: 'dB',
      decimal: true,
      when: by('silence'),
      hint: 'Raise it, for example to -30, when there is noise in the pauses',
    },
    saveAs(video ? videoFormats : soundFormats),
    ...(video
      ? [
          {
            ...quality('original'),
            hint: 'Original is quick and starts each part at the nearest key frame. The others divide exactly.',
          },
        ]
      : []),
  ];
  return work(
    {
      id: video ? 'split-video' : 'split-audio',
      name: video ? 'Split video' : 'Split audio',
      summary: video ? 'Divide a video by length, size, chapters or silence' : 'Divide sound at silence, chapters or times',
      aliases:
        'divide cut parts pieces segments chapters silence duration size count ' + (video ? 'film movie' : 'music podcast track'),
      icon: 'split',
      many: true,
      button: 'Split',
      fields,
      build: (v) => {
        const s = gather(fields, v, { task: 'split' });
        if (s.megabytes) s.partBytes = Math.round(Number(s.megabytes) * 1_000_000);
        delete s.megabytes;
        return step(v.format, s, '{stem}-{part}.{ext}');
      },
    },
    video,
  );
}
function joining(video: boolean): Tool {
  const fields: Field[] = [
    saveAs(video ? videoFormats : soundFormats),
    video
      ? { ...quality(), hint: 'Original joins files that were made the same way without converting them.' }
      : knob('audioKbps', 'Audio bitrate', 'kb/s', 1),
    ...(video ? [knob('height', 'Maximum height', 'px', 2), knob('fps', 'Frame rate', 'fps', 1, undefined, true)] : []),
  ];
  if (!video) fields[1]!.when = (v) => !lossless.includes(String(v.format));
  else for (const f of fields.slice(2)) f.when = encoding;
  return work(
    {
      id: video ? 'merge-video' : 'merge-audio',
      name: video ? 'Join videos' : 'Join audio',
      summary: video ? 'One film from several clips, with a chapter for each' : 'One file from several, without gaps',
      aliases: 'merge combine join concatenate append gapless ' + (video ? 'film movie clips' : 'music songs album'),
      icon: 'merge',
      many: true,
      min: 2,
      ordered: true,
      button: 'Join',
      fields,
      build: (v) => step(v.format, gather(fields, v, { task: 'merge' }), '{stem}-joined.{ext}', true),
    },
    video,
  );
}
const corner: Field = {
  key: 'position',
  label: 'Place',
  type: 'select',
  value: 'bottom-right',
  options: [
    ['top-left', 'Top left'],
    ['top-right', 'Top right'],
    ['bottom-left', 'Bottom left'],
    ['bottom-right', 'Bottom right'],
    ['centre', 'Centre'],
    ['tile', 'Repeated over the picture'],
  ],
};
function marking(): Tool {
  const words = (v: Values) => v.what === 'text';
  const fields: Field[] = [
    {
      key: 'what',
      label: 'Mark',
      type: 'choice',
      value: 'text',
      options: [
        ['text', 'Text'],
        ['picture', 'Picture'],
      ],
    },
    { key: 'text', label: 'Text', type: 'text', value: '', when: words },
    { key: 'textColour', label: 'Colour', type: 'colour', value: '#ffffff', when: words },
    corner,
    { key: 'textSize', label: 'Height of the text', type: 'number', value: 6, min: 1, max: 40, unit: '%', when: words },
    {
      key: 'pictureSize',
      label: 'Width of the picture',
      type: 'number',
      value: 18,
      min: 1,
      max: 100,
      unit: '%',
      when: (v) => !words(v),
    },
    { key: 'strength', label: 'Strength', type: 'number', value: 70, min: 5, max: 100, unit: '%' },
    saveAs(videoFormats),
    changed,
  ];
  return work({
    id: 'watermark-video',
    name: 'Watermark video',
    summary: 'Lay a text or a logo over every picture',
    aliases: 'logo stamp brand copyright overlay text',
    icon: 'stamp',
    many: true,
    button: 'Add watermark',
    fields,
    extra: { label: 'Picture', hint: 'PNG keeps transparent parts', kinds: ['image'], when: (v) => !words(v) },
    build: (v) =>
      step(
        v.format,
        {
          preset: v.preset,
          position: !words(v) && v.position === 'tile' ? 'centre' : v.position,
          opacity: Number(v.strength) / 100,
          ...(words(v)
            ? { text: String(v.text), textColour: v.textColour, size: Number(v.textSize) / 100 }
            : { picture: true, size: Number(v.pictureSize) / 100 }),
        },
        '{stem}-marked.{ext}',
      ),
  });
}
function sounding(): Tool {
  const mixed = (v: Values) => v.sound === 'mix';
  const fields: Field[] = [
    {
      key: 'sound',
      label: 'The new sound',
      type: 'select',
      value: 'mix',
      options: [
        ['mix', 'Mix with the sound of the video'],
        ['replace', 'Replace the sound of the video'],
        ['add', 'Add as another track'],
      ],
    },
    percent('newLevel', 'Volume of the new sound', 60, 400),
    percent('ownLevel', 'Volume of the video', 100, 400, mixed),
    { key: 'soundStart', label: 'Begins at', type: 'number', value: 0, min: 0, unit: 's', decimal: true },
    { key: 'soundLoop', label: 'Repeat until the video ends', type: 'toggle', value: false },
    { ...knob('fadeOut', 'Fade out at the end', 's', 0, 600, true), advanced: false },
    saveAs(videoFormats),
    changed,
  ];
  return work({
    id: 'video-sound',
    name: 'Add sound to a video',
    summary: 'Mix in music or speech, or replace the sound',
    aliases: 'music voice background audio mix dub soundtrack replace',
    icon: 'audio',
    many: true,
    button: 'Add sound',
    fields,
    extra: { label: 'Sound', hint: 'A sound file, or a video whose sound is used', kinds: M },
    build: (v) => {
      const s = gather(fields, v);
      s.soundVolume = Number(s.newLevel ?? 100) / 100;
      if (s.ownLevel !== undefined) s.originalVolume = Number(s.ownLevel) / 100;
      delete s.newLevel;
      delete s.ownLevel;
      return step(v.format, s, '{stem}-sound.{ext}');
    },
  });
}
function pictures(): Tool {
  const sheet = (v: Values) => v.make === 'sheet';
  const fields: Field[] = [
    {
      key: 'make',
      label: 'Make',
      type: 'choice',
      value: 'stills',
      options: [
        ['stills', 'Single pictures'],
        ['sheet', 'Contact sheet'],
      ],
    },
    {
      key: 'by',
      label: 'Take them',
      type: 'select',
      value: 'count',
      options: [
        ['count', 'Evenly over the video'],
        ['duration', 'Every few seconds'],
        ['times', 'At chosen times'],
      ],
    },
    { key: 'count', label: 'Number of pictures', type: 'number', value: 12, min: 1, max: 500, when: (v) => v.by === 'count' },
    {
      key: 'every',
      label: 'Seconds between them',
      type: 'number',
      value: 10,
      min: 0.1,
      unit: 's',
      decimal: true,
      when: (v) => v.by === 'duration',
    },
    {
      key: 'times',
      label: 'Times',
      hint: 'Separate times with spaces. A comma between digits is a decimal point.',
      type: 'text',
      value: '',
      placeholder: '0:12 1:30.5',
      when: (v) => v.by === 'times',
    },
    { key: 'columns', label: 'Pictures in a row', type: 'number', value: 4, min: 1, max: 10, when: sheet },
    saveAs(['jpg', 'png']),
    knob('start', 'Start at', 's', 0, undefined, true),
    knob('duration', 'Clip duration', 's', 0.001, undefined, true),
  ];
  return work({
    id: 'video-pictures',
    name: 'Pictures from a video',
    summary: 'Save stills or a contact sheet',
    aliases: 'still frame screenshot thumbnail contact sheet extract images capture',
    icon: 'image',
    many: true,
    button: 'Take pictures',
    fields,
    build: (v) => {
      const s = gather(fields, v);
      delete s.make;
      return step(
        v.format,
        { ...s, task: sheet(v) ? 'sheet' : 'stills' },
        sheet(v) ? '{stem}-sheet.{ext}' : '{stem}-{part}.{ext}',
      );
    },
  });
}
function subtitles(): Tool {
  const out = (v: Values) => v.do === 'extract';
  const track = (v: Values) => out(v) || (v.do === 'burn' && v.from === 'track');
  const fields: Field[] = [
    {
      key: 'do',
      label: 'What to do',
      type: 'select',
      value: 'burn',
      options: [
        ['burn', 'Draw them into the picture'],
        ['add', 'Add them as a track'],
        ['extract', 'Save them as a file'],
        ['shift', 'Move them in time'],
      ],
    },
    {
      key: 'from',
      label: 'Subtitles from',
      type: 'choice',
      value: 'file',
      options: [
        ['file', 'A file'],
        ['track', 'The video'],
      ],
      when: (v) => v.do === 'burn',
    },
    { key: 'track', label: 'Subtitle track', type: 'number', value: 1, min: 1, max: 64, when: track },
    {
      key: 'captionShift',
      label: 'Show later by',
      type: 'number',
      value: 0,
      min: -86400,
      max: 86400,
      unit: 's',
      decimal: true,
      hint: 'A number below zero shows them earlier',
    },
    { ...saveAs(videoFormats), when: (v) => !out(v) },
    {
      key: 'words',
      label: 'Save as',
      type: 'select',
      value: 'srt',
      options: [
        ['srt', 'SRT'],
        ['vtt', 'WebVTT'],
      ],
      when: out,
    },
    { ...changed, when: (v) => !out(v) },
  ];
  return work({
    id: 'video-subtitles',
    name: 'Subtitles',
    summary: 'Draw, add, move or save the subtitles of a video',
    aliases: 'captions srt vtt ass burn hardcode extract sync delay timing',
    icon: 'text',
    many: true,
    button: 'Apply',
    fields,
    extra: {
      label: 'Subtitle file',
      hint: 'SRT, VTT, ASS or SSA',
      kinds: ['file'],
      when: (v) => v.do === 'add' || (v.do === 'burn' && v.from === 'file'),
    },
    build: (v) => {
      const s: Record<string, unknown> = { captionShift: Number(v.captionShift ?? 0) };
      if (track(v)) s.captionTrack = Number(v.track) - 1;
      if (out(v)) return step(v.words, { ...s, task: 'captions' }, '{stem}.{ext}');
      if (v.do !== 'shift') s.captions = v.do;
      return step(v.format, { ...s, preset: v.preset }, '{stem}-subtitles.{ext}');
    },
  });
}
function backdrop(): Tool {
  const clear = (v: Values) => v.backdrop === 'clear';
  const fields: Field[] = [
    {
      key: 'backdrop',
      label: 'Put behind',
      type: 'select',
      value: 'file',
      options: [
        ['file', 'A picture or a video'],
        ['colour', 'A colour'],
        ['clear', 'Nothing · transparent'],
      ],
      hint: 'A short video is repeated.',
    },
    { key: 'backdropColour', label: 'New colour', type: 'colour', value: '#ffffff', when: (v) => v.backdrop === 'colour' },
    {
      key: 'find',
      label: 'Colour to remove',
      type: 'choice',
      value: 'auto',
      options: [
        ['auto', 'Find it'],
        ['own', 'Choose it'],
      ],
    },
    { key: 'key', label: 'Colour to remove', type: 'colour', value: '#00b140', when: (v) => v.find === 'own' },
    {
      key: 'strength',
      label: 'How much to remove',
      type: 'number',
      value: 12,
      min: 1,
      max: 60,
      unit: '%',
      hint: 'Raise it when some of the wall is left. Lower it when the subject gets holes.',
    },
    { key: 'softness', label: 'Softness of the edge', type: 'number', value: 6, min: 0, max: 60, unit: '%' },
    { ...saveAs(videoFormats), when: (v) => !clear(v) },
    {
      key: 'clearFormat',
      label: 'Save as',
      type: 'select',
      value: 'webm',
      options: [
        ['webm', 'WebM · small, for the web'],
        ['mov', 'MOV · large, for editing'],
      ],
      when: clear,
    },
    changed,
  ];
  return work({
    id: 'video-background',
    name: 'Replace a green screen',
    summary: 'Remove an even colour behind a person or object',
    aliases: 'chroma key greenscreen bluescreen background transparent alpha',
    icon: 'cutout',
    many: true,
    button: 'Replace background',
    fields,
    extra: {
      label: 'New background',
      hint: 'A picture or a video',
      kinds: ['image', 'media'],
      when: (v) => v.backdrop === 'file',
    },
    caution: 'Needs an evenly lit wall of one colour. A person in front of an ordinary room can’t be cut out.',
    build: (v) =>
      step(
        clear(v) ? v.clearFormat : v.format,
        {
          preset: v.preset,
          backdrop: v.backdrop,
          ...(v.backdrop === 'colour' ? { backdropColour: v.backdropColour } : {}),
          key: v.find === 'auto' ? 'auto' : v.key,
          keyStrength: Number(v.strength) / 100,
          keySoftness: Number(v.softness) / 100,
        },
        '{stem}-background.{ext}',
      ),
  });
}
const mending = (): Tool =>
  work({
    id: 'repair-media',
    name: 'Repair video or audio',
    summary: 'Save what is left of a damaged file as a new copy',
    aliases: 'fix broken damaged corrupt recover restore video audio',
    icon: 'repair',
    many: true,
    button: 'Repair',
    fields: [saveAs(['mp4', 'mkv', 'mov', 'webm', 'mp3', 'm4a', 'flac', 'wav'])],
    build: (v) => step(v.format, { task: 'repair' }, '{stem}-repaired.{ext}'),
  });

export const mediaTools: Tool[] = [
  mediaTool(true),
  mediaTool(false),
  splitting(true),
  joining(true),
  sounding(),
  pictures(),
  marking(),
  subtitles(),
  backdrop(),
  mending(),
  splitting(false),
  joining(false),
];
