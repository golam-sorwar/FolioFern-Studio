export const encodings = {
  'utf-8': 'UTF-8',
  'utf-16le': 'UTF-16 LE',
  'utf-16be': 'UTF-16 BE',
  'windows-1252': 'Windows-1252',
  'iso-8859-1': 'ISO-8859-1',
} as const;

export type Encoding = keyof typeof encodings;
export type ReadEncoding = Encoding | 'auto';
export interface TextRead {
  text: string;
  encoding: Encoding;
  bom: boolean;
}
export interface LogSection {
  text: string;
  encoding: Encoding;
  next: number;
  total: number;
  lines: number;
}
export interface LogPosition {
  offset: number;
  firstLine: number;
}
export const firstPosition = (): LogPosition => ({ offset: 0, firstLine: 1 });
export function afterSection(position: LogPosition, data: LogSection): LogPosition {
  return { offset: data.next, firstLine: position.firstLine + data.lines };
}
