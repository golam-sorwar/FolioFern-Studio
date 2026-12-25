/** Reads amounts and currencies the way the engine does, so totals can follow a review without a new comparison. */
import type { CurrencyTotal, ReconcileEntry, ReconcileOptions, ReconcileReport } from '@/lib/data';

const PLACES = 6;
const LARGEST = 2n ** 127n - 1n;

/** Signs, each with its code where it means only one currency. */
const SIGNS: [string, string][] = [
  ['$', '$'],
  ['€', 'EUR'],
  ['£', '£'],
  ['¥', '¥'],
  ['₹', 'INR'],
  ['৳', 'BDT'],
  ['₩', 'KRW'],
  ['₽', 'RUB'],
  ['₺', 'TRY'],
];

/** ISO 4217. A shared test holds this list and the engine's to the same codes. */
export const ISO_CODES = new Set(
  (
    'AED AFN ALL AMD ANG AOA ARS AUD AWG AZN BAM BBD BDT BGN BHD BIF BMD BND BOB BRL BSD BTN BWP ' +
    'BYN BZD CAD CDF CHF CLP CNY COP CRC CUP CVE CZK DJF DKK DOP DZD EGP ERN ETB EUR FJD FKP GBP GEL GHS GIP GMD GNF ' +
    'GTQ GYD HKD HNL HTG HUF IDR ILS INR IQD IRR ISK JMD JOD JPY KES KGS KHR KMF KPW KRW KWD KYD KZT LAK LBP LKR LRD ' +
    'LSL LYD MAD MDL MGA MKD MMK MNT MOP MRU MUR MVR MWK MXN MYR MZN NAD NGN NIO NOK NPR NZD OMR PAB PEN PGK PHP PKR ' +
    'PLN PYG QAR RON RSD RUB RWF SAR SBD SCR SDG SEK SGD SHP SLE SOS SRD SSP STN SVC SYP SZL THB TJS TMT TND TOP TRY ' +
    'TTD TWD TZS UAH UGX USD UYU UZS VED VES VND VUV WST XAF XCD XCG XOF XPF YER ZAR ZMW ZWG'
  ).split(' '),
);

export interface Amount {
  /** Millionths, so that no sum drifts. */
  value: bigint;
  currency: string | null;
}

function splitCurrency(text: string): [string, string] | null {
  if (ISO_CODES.has(text.slice(0, 3))) return [text.slice(0, 3), text.slice(3)];
  if (text.length >= 3 && ISO_CODES.has(text.slice(-3))) return [text.slice(-3), text.slice(0, -3)];
  for (const [sign, name] of SIGNS) {
    if (text.startsWith(sign)) return [name, text.slice(sign.length)];
    if (text.endsWith(sign)) return [name, text.slice(0, -sign.length)];
  }
  return null;
}

/** The dot is the decimal mark. `2,300` and `12,50` are not guessed. */
export function readAmount(input: string): Amount | null {
  let rest = input.trim();
  let currency: string | null = null;
  let sign = '';
  let bracketed = false;
  for (;;) {
    const found: [string, string] | null = currency === null ? splitCurrency(rest) : null;
    if (rest.startsWith('-') || rest.startsWith('+')) {
      if (sign) return null;
      sign = rest[0]!;
      rest = rest.slice(1);
    } else if (found) {
      [currency, rest] = found;
    } else if (!bracketed && rest.length > 1 && rest.startsWith('(') && rest.endsWith(')')) {
      bracketed = true;
      rest = rest.slice(1, -1);
    } else break;
    rest = rest.trim();
  }
  if (bracketed && sign) return null;
  if (rest.includes(',')) {
    // A comma stands between thousands only with a dot after it, or more than once.
    if (!/^[1-9]\d{0,2}(?:(?:,\d{3})+\.\d*|(?:,\d{3}){2,})$/.test(rest)) return null;
    rest = rest.replaceAll(',', '');
  }
  const parts = /^(\d*)(?:\.(\d*))?$/.exec(rest);
  if (!parts || !(parts[1] || parts[2])) return null;
  const fraction = parts[2] ?? '';
  if (/[1-9]/.test(fraction.slice(PLACES))) return null;
  const value = BigInt((parts[1] || '0') + fraction.slice(0, PLACES).padEnd(PLACES, '0'));
  if (value > LARGEST) return null;
  return { value: sign === '-' || bracketed ? -value : value, currency };
}

export function formatAmount(value: bigint): string {
  const digits = (value < 0n ? -value : value).toString().padStart(PLACES + 1, '0');
  const fraction = digits.slice(-PLACES).replace(/0{1,4}$/, '');
  return `${value < 0n ? '-' : ''}${digits.slice(0, -PLACES)}.${fraction}`;
}

function currencyLabel(raw: string | null | undefined): string | null {
  const text = raw?.trim();
  if (!text) return null;
  const code = /^[A-Za-z]{3}$/.test(text) ? text.toUpperCase() : '';
  return ISO_CODES.has(code) ? code : (SIGNS.find(([sign]) => sign === text)?.[1] ?? text);
}

/** Yields each readable amount of some entries with the currency written beside it and the one its row names. */
function* amountsOf(entries: readonly ReconcileEntry[], options: ReconcileOptions) {
  const amount = options.mappings.find((m) => m.isAmount);
  const currency = options.mappings.find((m) => m.isCurrency);
  if (!amount) return;
  for (const entry of entries) {
    for (const side of ['left', 'right'] as const) {
      for (const row of side === 'left' ? entry.leftValues : entry.rightValues) {
        const read = readAmount(row[amount[side]] ?? '');
        if (!read) continue;
        const named = currencyLabel(currency && row[currency[side]]) ?? currencyLabel(options.defaultCurrency);
        yield { entry, side, value: read.value, written: read.currency, named };
      }
    }
  }
}

/** Whether the comparison keeps written currencies apart also in rows that name none. It never changes in a review. */
const apart = new WeakMap<ReconcileReport, boolean>();
function keepsApart(base: ReconcileReport): boolean {
  let known = apart.get(base);
  if (known === undefined) {
    const written = new Set<string | null>();
    if (!base.options.requireMatchingCurrency) for (const a of amountsOf(base.entries, base.options)) written.add(a.written);
    known = base.options.requireMatchingCurrency || !written.has(null) || written.size > 2;
    apart.set(base, known);
  }
  return known;
}

/**
 * The totals after a review. Decisions move amounts between matched and changed;
 * what each side adds up to stays as the engine counted it.
 */
export function reviewedTotals(base: ReconcileReport, entries: readonly ReconcileEntry[]): CurrencyTotal[] {
  const sums = new Map(base.summary.currencyTotals.map((t) => [t.currency, { matched: 0n, left: 0n, right: 0n }]));
  const settled = entries.filter((e) => e.status === 'matched' || e.status === 'changed');
  for (const { entry, side, value, written, named } of amountsOf(settled, base.options)) {
    const currency = (named !== null || keepsApart(base) ? written : null) ?? named ?? 'UNSPECIFIED';
    const sum = sums.get(currency);
    if (!sum) continue;
    if (entry.status === 'changed') sum[side] += value;
    else if (side === 'left') sum.matched += value;
  }
  return base.summary.currencyTotals.map((t) => {
    const sum = sums.get(t.currency)!;
    return {
      ...t,
      matchedTotal: formatAmount(sum.matched),
      changedLeftTotal: formatAmount(sum.left),
      changedRightTotal: formatAmount(sum.right),
    };
  });
}
