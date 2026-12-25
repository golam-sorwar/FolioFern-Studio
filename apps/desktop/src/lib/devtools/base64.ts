/** Pure offline Base64 encoder and decoder with explicit alphabet, padding, wrapping and strict UTF-8 checks. */

export type Base64Direction = 'encode' | 'decode';
export type Base64Alphabet = 'standard' | 'url-safe';
export type Base64WrapWidth = 0 | 64 | 76;

export interface Base64Options {
  direction: Base64Direction;
  alphabet: Base64Alphabet;
  /** Emit '=' padding when encoding, or require canonical '=' padding when strict decoding. */
  padding: boolean;
  /** Insert LF line breaks every N encoded characters (0 disables wrapping). */
  lineWrap: Base64WrapWidth;
  /** Reject invalid characters, bad padding, non-zero trailing bits and invalid UTF-8 bytes. */
  strict: boolean;
}

export const DEFAULT_BASE64_OPTIONS: Base64Options = {
  direction: 'encode',
  alphabet: 'standard',
  padding: true,
  lineWrap: 0,
  strict: true,
};

/** Matches the broker's 2 MiB UTF-8 file limit in devtools.open. */
export const BASE64_MAX_INPUT_BYTES = 2 * 1024 * 1024;

export interface Base64Result {
  ok: boolean;
  output: string;
  inputBytes: number;
  outputBytes: number;
  error: string | null;
  errorOffset: number | null;
  errorLine: number | null;
  errorColumn: number | null;
  warnings: string[];
  /** True when valid binary bytes were decoded but could not be represented as UTF-8 text. */
  binaryWarning: boolean;
}

const STANDARD_CHARS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
const URL_SAFE_CHARS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';

const encoder = new TextEncoder();
const strictUtf8 = new TextDecoder('utf-8', { fatal: true });
const lossyUtf8 = new TextDecoder('utf-8', { fatal: false });

function lineColAt(text: string, offset: number): { line: number; column: number } {
  const clamped = Math.max(0, Math.min(text.length, offset));
  let line = 1;
  let lastBreak = -1;
  for (let i = 0; i < clamped; i += 1) {
    if (text.charCodeAt(i) === 10) {
      line += 1;
      lastBreak = i;
    }
  }
  return { line, column: clamped - lastBreak };
}

function makeFailure(
  input: string,
  inputBytes: number,
  error: string,
  errorOffset: number | null = null,
  warnings: string[] = [],
  binaryWarning = false,
): Base64Result {
  const pos = errorOffset !== null ? lineColAt(input, errorOffset) : null;
  return {
    ok: false,
    output: '',
    inputBytes,
    outputBytes: 0,
    error,
    errorOffset,
    errorLine: pos?.line ?? null,
    errorColumn: pos?.column ?? null,
    warnings,
    binaryWarning,
  };
}

function encodeBytes(bytes: Uint8Array, options: Base64Options): string {
  const table = options.alphabet === 'url-safe' ? URL_SAFE_CHARS : STANDARD_CHARS;
  const parts: string[] = [];
  const len = bytes.length;
  let i = 0;

  while (i < len) {
    const b0 = bytes[i]!;
    const hasB1 = i + 1 < len;
    const hasB2 = i + 2 < len;
    const b1 = hasB1 ? bytes[i + 1]! : 0;
    const b2 = hasB2 ? bytes[i + 2]! : 0;

    const c0 = b0 >> 2;
    const c1 = ((b0 & 0x03) << 4) | (b1 >> 4);
    const c2 = ((b1 & 0x0f) << 2) | (b2 >> 6);
    const c3 = b2 & 0x3f;

    parts.push(table.charAt(c0), table.charAt(c1));
    if (hasB1) {
      parts.push(table.charAt(c2));
    } else if (options.padding) {
      parts.push('=');
    }
    if (hasB2) {
      parts.push(table.charAt(c3));
    } else if (options.padding) {
      parts.push('=');
    }
    i += 3;
  }

  const joined = parts.join('');
  if (options.lineWrap <= 0 || joined.length <= options.lineWrap) {
    return joined;
  }
  const wrapped: string[] = [];
  for (let p = 0; p < joined.length; p += options.lineWrap) {
    wrapped.push(joined.slice(p, p + options.lineWrap));
  }
  return wrapped.join('\n');
}

function buildDecodeTable(alphabet: Base64Alphabet): Int16Array {
  const table = new Int16Array(128).fill(-1);
  const chars = alphabet === 'url-safe' ? URL_SAFE_CHARS : STANDARD_CHARS;
  for (let i = 0; i < chars.length; i += 1) {
    table[chars.charCodeAt(i)] = i;
  }
  return table;
}

const STANDARD_DECODE = buildDecodeTable('standard');
const URL_SAFE_DECODE = buildDecodeTable('url-safe');

function isAsciiWhitespace(code: number): boolean {
  return code === 9 || code === 10 || code === 13 || code === 32;
}

export function runBase64(input: string, options: Base64Options = DEFAULT_BASE64_OPTIONS): Base64Result {
  const inputBytes = encoder.encode(input).byteLength;
  if (inputBytes > BASE64_MAX_INPUT_BYTES) {
    return makeFailure(
      input,
      inputBytes,
      `Input exceeds the 2 MiB limit (${inputBytes.toLocaleString('en-US')} bytes). Open or paste a smaller excerpt.`,
    );
  }

  if (options.direction === 'encode') {
    const warnings: string[] = [];
    if (!input.length) {
      return {
        ok: true,
        output: '',
        inputBytes: 0,
        outputBytes: 0,
        error: null,
        errorOffset: null,
        errorLine: null,
        errorColumn: null,
        warnings,
        binaryWarning: false,
      };
    }
    const bytes = encoder.encode(input);
    const output = encodeBytes(bytes, options);
    if (!options.padding && bytes.length % 3 !== 0) {
      warnings.push('Padding (=) omitted. Some strict decoders require padding characters.');
    }
    if (options.lineWrap > 0 && output.includes('\n')) {
      warnings.push(`Wrapped output at ${options.lineWrap} characters per line.`);
    }
    return {
      ok: true,
      output,
      inputBytes: bytes.byteLength,
      outputBytes: output.length,
      error: null,
      errorOffset: null,
      errorLine: null,
      errorColumn: null,
      warnings,
      binaryWarning: false,
    };
  }

  // Decode
  const warnings: string[] = [];
  const decodeTable = options.alphabet === 'url-safe' ? URL_SAFE_DECODE : STANDARD_DECODE;
  const wrongAlphabetChars = options.alphabet === 'url-safe' ? ['+', '/'] : ['-', '_'];

  const values: number[] = [];
  const offsets: number[] = [];
  let padCount = 0;
  let firstPadOffset: number | null = null;
  let ignoredWhitespace = 0;

  for (let i = 0; i < input.length; i += 1) {
    const code = input.charCodeAt(i);
    if (code === 13 || code === 10) {
      // Both strict and lenient decoders ignore line breaks (common in wrapped Base64).
      continue;
    }
    if (isAsciiWhitespace(code)) {
      if (options.strict) {
        const isEdge = values.length === 0 || /^\s*$/.test(input.slice(i));
        if (!isEdge) {
          return makeFailure(
            input,
            inputBytes,
            `Unexpected whitespace inside Base64 data at character ${i + 1}. Turn off Strict validation to ignore spaces.`,
            i,
          );
        }
      } else {
        ignoredWhitespace += 1;
      }
      continue;
    }
    if (code === 61) {
      // '='
      if (firstPadOffset === null) firstPadOffset = i;
      padCount += 1;
      if (padCount > 2) {
        return makeFailure(input, inputBytes, `Too many padding '=' characters at character ${i + 1}.`, i);
      }
      continue;
    }
    if (padCount > 0) {
      return makeFailure(input, inputBytes, `Unexpected character '${input[i]}' after padding '=' at character ${i + 1}.`, i);
    }
    const val = code < 128 ? decodeTable[code]! : -1;
    if (val < 0) {
      const ch = input[i]!;
      const hint = wrongAlphabetChars.includes(ch)
        ? ` Try switching to ${options.alphabet === 'url-safe' ? 'Standard' : 'URL-safe'} Base64.`
        : '';
      return makeFailure(
        input,
        inputBytes,
        `Invalid Base64 character '${ch}' (U+${code.toString(16).toUpperCase().padStart(4, '0')}) at character ${i + 1}.${hint}`,
        i,
      );
    }
    values.push(val);
    offsets.push(i);
  }

  if (values.length === 0) {
    if (padCount > 0) {
      return makeFailure(input, inputBytes, "Padding '=' found with no Base64 data.", firstPadOffset ?? 0);
    }
    return {
      ok: true,
      output: '',
      inputBytes,
      outputBytes: 0,
      error: null,
      errorOffset: null,
      errorLine: null,
      errorColumn: null,
      warnings,
      binaryWarning: false,
    };
  }

  const remainder = values.length % 4;
  if (remainder === 1) {
    const at = offsets[offsets.length - 1] ?? 0;
    return makeFailure(input, inputBytes, 'Invalid Base64 length: a single trailing character cannot represent a full byte.', at);
  }

  const expectedPad = remainder === 0 ? 0 : 4 - remainder;
  if (padCount > 0 && padCount !== expectedPad) {
    return makeFailure(
      input,
      inputBytes,
      `Invalid padding: expected ${expectedPad} '=' character${expectedPad === 1 ? '' : 's'}, found ${padCount}.`,
      firstPadOffset ?? input.length - 1,
    );
  }
  if (options.strict && options.padding && padCount === 0 && expectedPad > 0) {
    return makeFailure(
      input,
      inputBytes,
      `Missing padding: expected ${expectedPad} trailing '=' character${expectedPad === 1 ? '' : 's'}. Turn off Keep padding or Strict validation to accept unpadded input.`,
      offsets[offsets.length - 1] ?? 0,
    );
  }
  if (!options.strict && ignoredWhitespace > 0) {
    warnings.push(`Ignored ${ignoredWhitespace} whitespace character${ignoredWhitespace === 1 ? '' : 's'} while decoding.`);
  }
  if (padCount === 0 && expectedPad > 0 && (!options.strict || !options.padding)) {
    warnings.push(`Accepted unpadded input (missing ${expectedPad} '=' character${expectedPad === 1 ? '' : 's'}).`);
  }

  // Reject non-zero unused trailing bits in strict mode (canonical Base64).
  if (remainder === 2) {
    const last = values[values.length - 1]!;
    if ((last & 0x0f) !== 0) {
      const at = offsets[offsets.length - 1] ?? 0;
      if (options.strict) {
        return makeFailure(
          input,
          inputBytes,
          `Non-canonical trailing bits in '${input[at]}' at character ${at + 1}. Strict decoding rejects unused non-zero bits.`,
          at,
        );
      }
      warnings.push('Ignored non-zero unused trailing bits in the final Base64 character.');
    }
  } else if (remainder === 3) {
    const last = values[values.length - 1]!;
    if ((last & 0x03) !== 0) {
      const at = offsets[offsets.length - 1] ?? 0;
      if (options.strict) {
        return makeFailure(
          input,
          inputBytes,
          `Non-canonical trailing bits in '${input[at]}' at character ${at + 1}. Strict decoding rejects unused non-zero bits.`,
          at,
        );
      }
      warnings.push('Ignored non-zero unused trailing bits in the final Base64 character.');
    }
  }

  const outLen = Math.floor((values.length * 3) / 4);
  const outBytes = new Uint8Array(outLen);
  let outIdx = 0;

  for (let i = 0; i < values.length; i += 4) {
    const v0 = values[i]!;
    const v1 = values[i + 1]!;
    const v2 = i + 2 < values.length ? values[i + 2]! : 0;
    const v3 = i + 3 < values.length ? values[i + 3]! : 0;

    outBytes[outIdx++] = (v0 << 2) | (v1 >> 4);
    if (i + 2 < values.length) {
      outBytes[outIdx++] = ((v1 & 0x0f) << 4) | (v2 >> 2);
    }
    if (i + 3 < values.length) {
      outBytes[outIdx++] = ((v2 & 0x03) << 6) | v3;
    }
  }

  try {
    const output = strictUtf8.decode(outBytes);
    return {
      ok: true,
      output,
      inputBytes,
      outputBytes: outBytes.byteLength,
      error: null,
      errorOffset: null,
      errorLine: null,
      errorColumn: null,
      warnings,
      binaryWarning: false,
    };
  } catch {
    if (options.strict) {
      return makeFailure(
        input,
        inputBytes,
        `Decoded ${outBytes.byteLength.toLocaleString('en-US')} bytes, which are not valid UTF-8 text. Binary data is not replaced silently.`,
        null,
        warnings,
        true,
      );
    }
    const output = lossyUtf8.decode(outBytes);
    const replacements = (output.match(/\uFFFD/g) ?? []).length;
    warnings.push(
      `Decoded bytes are not valid UTF-8. Replaced ${replacements} invalid sequence${replacements === 1 ? '' : 's'} with U+FFFD because Strict validation is off.`,
    );
    return {
      ok: true,
      output,
      inputBytes,
      outputBytes: outBytes.byteLength,
      error: null,
      errorOffset: null,
      errorLine: null,
      errorColumn: null,
      warnings,
      binaryWarning: true,
    };
  }
}

export function byteLengthUtf8(text: string): number {
  return encoder.encode(text).byteLength;
}
