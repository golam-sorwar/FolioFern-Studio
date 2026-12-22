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
    label: 'Centre crop',
    type: 'select',
    value: 'none',
    advanced: true,
    when: encoding,
    options: [
      ['none', 'Keep full frame'],
      ['portrait', 'Portrait · 9∶16'],
      ['square', 'Square · 1∶1'],
      ['landscape', 'Landscape · 16∶9'],
    ],
    hint: 'Crops the centre after rotation and before resizing.',
  },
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
  flag('normalize', 'Normalize volume'),
  flag('denoise', 'Reduce noise'),
];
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
    when: (v) => v.preset !== 'original' && v.format !== 'gif',
    hint: 'Optional. The bitrate is calculated from the clip duration.',
  },
  {
    key: 'codec',
    label: 'Video codec',
    type: 'select',
    value: 'auto',
    advanced: true,
    options: codecs,
    hint: 'H.264 plays almost everywhere. AV1 makes the smallest files but takes longer and needs newer players.',
  },
  knob('height', 'Maximum height', 'px', 2),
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
    : ['mp3', 'wav', 'flac', 'aac', 'm4a', 'ogg', 'opus'];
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
            when: (v: Values) => !['wav', 'flac'].includes(String(v.format)),
          },
        ]),
    knob('start', 'Start at', 's', 0, undefined, true),
    knob('duration', 'Clip duration', 's', 0.001, undefined, true),
    {
      ...knob('speed', 'Playback speed', '×', 0.25, 4, true),
      when: encoding,
      hint: '0.25× to 4×. Trim times refer to the original clip.',
    },
    ...audio,
    flag('stripMetadata', 'Remove original metadata'),
    ...(isVideo ? [] : tags),
  ];
  for (const field of fields) {
    if (!field.advanced || ['stripMetadata', 'mute', 'title', 'artist', 'album'].includes(field.key)) continue;
    const visible = field.when;
    field.when = (v) => {
      if (!encoding(v) || (visible && !visible(v))) return false;
      if (['quality', 'bitrateKbps'].includes(field.key) && v.limit) return false;
      if (field.key === 'quality' && v.bitrateKbps) return false;
      if (field.key === 'audioKbps' && ((!isVideo && v.limit) || ['wav', 'flac'].includes(String(v.format)))) return false;
      if (['codec', 'quality', 'bitrateKbps', 'hardware'].includes(field.key) && v.format === 'gif') return false;
      if (['audioKbps', 'normalize', 'denoise', 'sampleRate', 'channels'].includes(field.key) && (v.mute || v.format === 'gif'))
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
    build: (v: Values) => {
      const settings: Record<string, unknown> = {};
      for (const field of fields) {
        const x = v[field.key];
        if (field.key === 'format' || x === null || x === undefined || (field.when && !field.when(v))) continue;
        settings[field.key === 'limit' ? 'maxBytes' : field.key] = x;
      }
      return { steps: [{ op: 'media', format: String(v.format), settings }], pattern: '{stem}-converted.{ext}' };
    },
  };
}
