#!/usr/bin/env node
// Writes the rules of the spam check in the Email Sandbox. The application itself never downloads anything.
//   node scripts/spam-rules.mjs <source> <rules> <version>
//     source is the unpacked source of Apache SpamAssassin, rules the unpacked archive that `sa-update` would fetch,
//     and version its number. Check both archives against their published digests first.
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const [source, rulesFolder, version] = process.argv.slice(2);
if (!version) throw new Error('Give the source folder, the rules folder and the version of the rules.');
const root = join(dirname(fileURLToPath(import.meta.url)), '..');

// The plugins that are on when nobody changed anything.
const plugins = new Set();
for (const f of readdirSync(join(source, 'rules')).filter((n) => n.endsWith('.pre')))
  for (const m of readFileSync(join(source, 'rules', f), 'latin1').matchAll(/^loadplugin\s+(\S+)/gm)) plugins.add(m[1]);

/** Answers a condition such as `(version >= 3.004) && plugin(Mail::SpamAssassin::Plugin::X)`. */
function holds(condition) {
  const js = condition
    .replace(/can\s*\([^)]*\)/g, 'true')
    .replace(/(?:has|plugin)\s*\(\s*([^)\s]+)\s*\)/g, (_, name) => String(plugins.has(name)))
    .replace(/\bversion\b/g, '4.000002')
    .replace(/\b(?:local_tests_only)\b/g, 'true')
    .replace(/\bperl_version\b/g, '5.034')
    .replace(/(?<=\s|\()0+(?=\d+\.)/g, '');
  if (!/^[\s\d.()&|!<>=]*(?:(?:true|false)[\s\d.()&|!<>=]*)*$/.test(js)) throw new Error(`Unknown condition: ${condition}`);
  return Boolean(Function(`return (${js})`)());
}

const rules = new Map(); // name → { type, text }
const scores = new Map();
const describe = new Map();
const flags = new Map();
const lists = { freemail: [], tlds: new Set(), tlds2: new Set(), tlds3: new Set(), addresses: {}, hosts: {}, shorteners: [], redirects: [] };
/** Tests that ask other computers, or read lists that only the owner of a mail server keeps. They never match here. */
const NEVER =
  /^(?:check_rbl|check_hashbl|check_uridnsbl|check_pyzor|check_razor2|check_dkim|check_for_spf|check_for_(?:def_)?(?:dkim|spf)|short_url_chained|have_any_bounce_relays|check_welcomelist_bounce_relays|check_for_faraway_charset|html_charset_faraway|check_uri_host_in_|check_(?:from|to|subject)_in_(?!list$))/;
const replace = { start: '<', end: '>', tag: new Map(), pre: new Map(), inter: new Map(), post: new Map(), rules: new Set() };

for (const f of readdirSync(rulesFolder).filter((n) => n.endsWith('.cf') && n !== 'local.cf').sort()) {
  const open = [];
  for (let line of readFileSync(join(rulesFolder, f), 'latin1').split('\n')) {
    line = line.replace(/(?<!\\)#.*$/, '').replaceAll('\\#', '#').trim();
    if (!line) continue;
    const [word, rest = ''] = [/^\S+/.exec(line)[0], line.replace(/^\S+\s*/, '')];
    if (word === 'ifplugin') open.push(plugins.has(rest));
    else if (word === 'if') open.push(holds(rest));
    else if (word === 'else') open.push(!open.pop());
    else if (word === 'endif') open.pop();
    else if (open.includes(false)) continue;
    else if (/^(?:header|body|rawbody|uri|full|meta|mimeheader|uri_detail)$/.test(word)) {
      const [, name, text] = /^(\S+)\s+(.*)$/.exec(rest) ?? [];
      if (name) rules.set(name, { type: word, text });
    } else if (word === 'score') {
      const [name, ...values] = rest.split(/\s+/);
      // The first number is for a check without the network and without learning.
      if (!Number.isNaN(Number(values[0]))) scores.set(name, Number(values[0]));
    } else if (word === 'describe') describe.set(rest.split(/\s+/)[0], rest.replace(/^\S+\s*/, ''));
    else if (word === 'tflags') flags.set(rest.split(/\s+/)[0], `${flags.get(rest.split(/\s+/)[0]) ?? ''} ${rest.replace(/^\S+\s*/, '')}`);
    else if (word === 'freemail_domains') lists.freemail.push(...rest.split(/\s+/));
    else if (word === 'util_rb_tld') rest.split(/\s+/).forEach((t) => lists.tlds.add(t.toLowerCase()));
    else if (word === 'util_rb_2tld') rest.split(/\s+/).forEach((t) => lists.tlds2.add(t.toLowerCase()));
    else if (word === 'util_rb_3tld') rest.split(/\s+/).forEach((t) => lists.tlds3.add(t.toLowerCase()));
    else if (word === 'enlist_addrlist' || word === 'enlist_uri_host') {
      const [name, ...values] = rest.replace(/^\(\s*(\S+?)\s*\)/, '$1').split(/\s+/);
      (lists[word === 'enlist_addrlist' ? 'addresses' : 'hosts'][name] ??= []).push(...values.map((v) => v.toLowerCase()));
    } else if (word === 'url_shortener' || word === 'url_shortener_get') lists.shorteners.push(...rest.split(/\s+/).map((v) => v.toLowerCase()));
    else if (word === 'redirector_pattern') lists.redirects.push(rest);
    else if (word === 'replace_start') replace.start = rest;
    else if (word === 'replace_end') replace.end = rest;
    else if (/^replace_(?:tag|pre|inter|post)$/.test(word)) replace[word.slice(8)].set(rest.split(/\s+/)[0], rest.replace(/^\S+\s*/, ''));
    else if (word === 'replace_rules') rest.split(/\s+/).forEach((n) => replace.rules.add(n));
  }
}

/** Writes out the shorthand of a rule, such as `<A>` for every letter that looks like an A. */
function expand(pattern) {
  for (let pass = 0, again = true; again && pass <= 5; pass++) {
    again = false;
    const take = (kind) => {
      let name;
      pattern = pattern.replace(new RegExp(`<${kind} (.+?)>`), (_, n) => ((name = n), ''));
      return name && replace[kind].get(name);
    };
    const pre = take('pre');
    const post = take('post');
    const inter = take('inter');
    let parts = pattern.split(/(<[^<>]+>)/);
    while (parts.length && parts.at(-1) === '') parts.pop();
    if (pre) parts = parts.map((p) => p.replace(/(<.+?>)/, (m) => pre + m));
    if (post) parts = parts.map((p) => p.replace(/(<.+?>)/g, (m) => m + post));
    if (inter) parts = parts.map((p) => (p === '' ? inter : p));
    pattern = parts
      .map((p) => {
        const name = /<(.+?)>/.exec(p)?.[1];
        const long = name && replace.tag.get(name);
        if (!long) return p;
        if (/<[^>]+>/.test(long)) again = true;
        return p.replaceAll(`<${name}>`, long);
      })
      .join('');
  }
  return pattern;
}

const SETS = {
  alpha: 'a-zA-Z', digit: '0-9', alnum: 'a-zA-Z0-9', punct: '!-\\/:-@\\[-`{-~', space: ' \\t-\\r', upper: 'A-Z', lower: 'a-z',
  xdigit: '0-9a-fA-F', cntrl: '\\x00-\\x1f\\x7f', print: ' -~', graph: '!-~', word: '\\w', ascii: '\\x00-\\x7f', blank: ' \\t',
};
const NOT_SPACE = '\\x00-\\x08\\x0e-\\x1f!-\\xff';
const END = '(?=\\n?(?![^]))';
const isLetter = (c) => /^[a-zA-Z]$/.test(c);
const other = (c) => (c === c.toLowerCase() ? c.toUpperCase() : c.toLowerCase());
const hex = (n) => `\\x${n.toString(16).padStart(2, '0')}`;

/**
 * Turns a Perl expression into one for this application. Null when they would not mean the same. The text is bytes,
 * so only the letters A to Z have a small and a large form, and only ASCII has spaces.
 */
export function translate(pattern, letters = '') {
  pattern = pattern.replace('|(*SKIP)(*FAIL)', '');
  for (let m; (m = /^\(\?\^?([a-z]+)\)/.exec(pattern)); pattern = pattern.slice(m[0].length)) letters += m[1];
  if (/[^imsxgoau]/.test(letters)) return null;
  const has = (l) => letters.includes(l);
  // With bytes above 127, or with parts that differ, each letter is written in both forms.
  const byHand = /\\x\{?[89a-f]|[\x80-\xff]|\(\?[ims^]*-?[ims]*i[ims]*:/i.test(pattern) || /\(\?-i/.test(pattern);
  const flags = has('i') && !byHand ? 'i' : '';
  if (byHand && has('i') && /\\[1-9]/.test(pattern)) return null;
  let on = { i: has('i') && byHand, m: has('m'), s: has('s'), x: has('x') };
  const outer = [];
  let out = '';
  let i = 0;

  /** One character inside or outside a set: its code, or null for a shorthand such as `\d`. */
  const escape = () => {
    const rest = pattern.slice(i);
    let m;
    if ((m = /^\\x\{([\da-f]+)\}/i.exec(rest)) || (m = /^\\x([\da-f]{0,2})/i.exec(rest)) || (m = /^\\([0-3][0-7]{2}|0[0-7]?)/.exec(rest))) {
      i += m[0].length;
      return m[0][1] === 'x' ? parseInt(m[1] || '0', 16) : parseInt(m[1], 8);
    }
    i += 2;
    const at = 'aefnrt'.indexOf(rest[1]);
    if (at >= 0) return [7, 27, 12, 10, 13, 9][at];
    return /[a-zA-Z0-9]/.test(rest[1] ?? '') ? rest[1] : rest.charCodeAt(1);
  };
  const literal = (code) => {
    if (code > 255) return null;
    const c = String.fromCharCode(code);
    if (on.i && isLetter(c)) return `[${c}${other(c)}]`;
    return /[\w ]/.test(c) ? c : code < 32 || code > 126 ? hex(code) : /[!"#%&',:;<=>@`~_ -]/.test(c) ? c : `\\${c}`;
  };
  const inSet = (code) => (code < 32 || code > 126 ? hex(code) : /[\\\]^-]/.test(String.fromCharCode(code)) ? `\\${String.fromCharCode(code)}` : String.fromCharCode(code));

  const set = () => {
    let text = '[';
    i += 1;
    if (pattern[i] === '^') {
      text += '^';
      i += 1;
    }
    for (let first = true, from = null; ; first = false) {
      if (i >= pattern.length) return null;
      const c = pattern[i];
      if (c === ']' && !first) {
        i += 1;
        return `${text}]`;
      }
      let code;
      const named = /^\[:(\w+):\]/.exec(pattern.slice(i));
      if (named) {
        if (!SETS[named[1]]) return null;
        i += named[0].length;
        text += SETS[named[1]];
        from = null;
        continue;
      }
      if (c === '\\') {
        code = escape();
        if (typeof code === 'string') {
          if (code === 'b') code = 8;
          else {
            const short = { s: ' \\t-\\r', S: NOT_SPACE, h: ' \\t', w: '\\w', W: '\\W', d: '\\d', D: '\\D', v: '\\n-\\r' }[code];
            if (!short) return null;
            text += short;
            from = null;
            continue;
          }
        }
      } else {
        code = c.charCodeAt(0);
        i += 1;
        if (c === '-' && from !== null && pattern[i] !== ']') {
          let to;
          if (pattern[i] === '\\') to = escape();
          else to = pattern.charCodeAt(i++);
          if (typeof to === 'string' || to < from) return null;
          if (to > 255) return null;
          text += `-${inSet(to)}`;
          if (on.i)
            for (const [low, high, move] of [[97, 122, -32], [65, 90, 32]]) {
              const [a, b] = [Math.max(from, low), Math.min(to, high)];
              if (a <= b) text += `${inSet(a + move)}-${inSet(b + move)}`;
            }
          from = null;
          continue;
        }
      }
      if (code > 255) return null;
      text += inSet(code);
      if (on.i && isLetter(String.fromCharCode(code)) && !(pattern[i] === '-' && pattern[i + 1] !== ']')) text += other(String.fromCharCode(code));
      from = code;
    }
  };

  while (i < pattern.length) {
    const c = pattern[i];
    const rest = pattern.slice(i);
    if (c === '\\') {
      if (/^\\[1-9](?![0-7]{2})/.test(rest)) {
        out += rest.slice(0, 2);
        i += 2;
        continue;
      }
      const code = escape();
      const text =
        typeof code === 'number'
          ? literal(code)
          : { A: '(?<![^])', z: '(?![^])', Z: END, s: '[ \\t-\\r]', S: '[^ \\t-\\r]', h: '[ \\t]', d: '\\d', D: '\\D', w: '\\w', W: '\\W', b: '\\b', B: '\\B', R: '(?:\\r\\n|[\\n-\\r])' }[code];
      if (!text) return null;
      out += out === '' && text === '(?<![^])' ? '^' : text;
    } else if (c === '[') {
      const text = set();
      if (text === null) return null;
      out += text;
    } else if (on.x && /\s/.test(c)) i += 1;
    else if (rest.startsWith('(?#')) i = pattern.indexOf(')', i) + 1;
    else if (c === '(') {
      outer.push(on);
      let m;
      if (rest.startsWith('(?>')) {
        // Never giving back is a matter of speed in these rules, not of meaning.
        out += '(?:';
        i += 3;
      } else if ((m = /^\(\?P?(<[A-Za-z]\w*>)/.exec(rest)) || (m = /^\(\?(:|=|!|<=|<!)/.exec(rest))) {
        out += `(?${m[1]}`;
        i += m[0].length;
      } else if ((m = /^\(\?(\^?)([imsx]*)(?:-([imsx]*))?:/.exec(rest))) {
        on = m[1] ? { i: false, m: false, s: false, x: false } : { ...on };
        for (const l of m[2]) on[l] = true;
        for (const l of m[3] ?? '') on[l] = false;
        if (flags) on.i = false;
        out += '(?:';
        i += m[0].length;
      } else if (/^\(\?|^\(\*/.test(rest)) return null;
      else {
        out += '(';
        i += 1;
      }
    } else if (c === ')') {
      on = outer.pop() ?? on;
      out += ')';
      i += 1;
    } else if (/[*+?]/.test(c) || /^\{\d+(?:,\d*)?\}/.test(rest)) {
      const text = c === '{' ? /^\{[^}]*\}/.exec(rest)[0] : c;
      i += text.length;
      out += text;
      if (pattern[i] === '+') i += 1;
      else if (pattern[i] === '?') {
        out += '?';
        i += 1;
      }
    } else if (c === '.') {
      out += on.s ? '[^]' : '[^\\n]';
      i += 1;
    } else if (c === '^') {
      out += on.m ? '(?<![^\\n])' : '^';
      i += 1;
    } else if (c === '$') {
      out += on.m ? '(?=\\n|(?![^]))' : END;
      i += 1;
    } else if (c === '|') {
      out += c;
      i += 1;
    } else {
      out += literal(c.charCodeAt(0));
      i += 1;
    }
  }
  try {
    new RegExp(out, flags);
  } catch {
    return null;
  }
  return flags ? [out, flags] : [out];
}

/** Reads `/pattern/letters` or `m{pattern}letters`. */
function regex(text, name) {
  text = text.trim();
  if (text[0] === 'm' && /[^\w\s]/.test(text[1])) text = text.slice(1);
  const close = { '{': '}', '(': ')', '[': ']', '<': '>' }[text[0]] ?? text[0];
  const end = text.lastIndexOf(close);
  if (end < 1 || !/^[a-z]*$/.test(text.slice(end + 1))) return null;
  let pattern = text.slice(1, end);
  if (close !== '|' && close !== '.' && close === text[0]) pattern = pattern.replaceAll(`\\${close}`, close);
  if (replace.rules.has(name)) pattern = expand(pattern);
  return translate(pattern, text.slice(end + 1));
}

const list = [];
const left = [];
for (const [name, { type, text }] of rules) {
  const rule = { name, type };
  const evaluated = /^eval:\s*(\w+)\s*\(?(.*?)\)?$/.exec(text);
  if (type === 'meta') rule.meta = text;
  else if (evaluated) {
    rule.type = 'test';
    rule.test = evaluated[1];
    const args = [...evaluated[2].matchAll(/\s*(?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)"|([^,\s]+))\s*(?:,|$)/g)].map((m) => m[1] ?? m[2] ?? m[3]);
    if (NEVER.test(rule.test)) continue;
    if (args.length) rule.args = args;
    if (/^html_text_match$|^check_freemail_header$/.test(rule.test) && args[1]) {
      rule.args = [args[0]];
      rule.re = translate(args[1]);
      if (!rule.re) left.push(`${name}: ${text}`.slice(0, 160));
    }
  } else if (type === 'header' || type === 'mimeheader') {
    const m = /^(\S+)\s*([=!]~)\s*(.*?)(?:\s+\[if-unset:\s*(.*?)\])?$/.exec(text);
    const exists = /^exists:(\S+)$/.exec(text);
    if (exists) rule.exists = exists[1];
    else if (m) {
      rule.head = m[1];
      if (m[2] === '!~') rule.not = 1;
      if (m[4] !== undefined) rule.unset = m[4];
      rule.re = regex(m[3], name);
    }
    if (!exists && !rule.re) left.push(`${name}: ${text}`.slice(0, 160));
  } else if (type === 'uri_detail') left.push(`${name}: ${text}`.slice(0, 160));
  else {
    rule.re = regex(text, name);
    if (!rule.re) left.push(`${name}: ${text}`.slice(0, 160));
  }
  const flag = flags.get(name) ?? '';
  if (/\bmultiple\b/.test(flag)) rule.many = Number(/maxhits=(\d+)/.exec(flag)?.[1] ?? 1000);
  if (/\bnet\b/.test(flag)) continue;
  if (/\bnosubject\b/.test(flag)) rule.part = 'text';
  if (!name.startsWith('__')) {
    rule.score = scores.get(name) ?? (name.startsWith('T_') ? 0.01 : 1);
    if (/\bnice\b/.test(flag) && !scores.has(name)) rule.score = -rule.score;
    if (describe.has(name)) rule.about = describe.get(name);
  }
  // A rule that cannot be translated stays without a test, and so do the rules that need it.
  if (rule.re === null) delete rule.re;
  list.push(rule);
}

const words = (meta) => [...new Set(meta.match(/[A-Za-z_]\w*/g) ?? [])];
const byName = new Map(list.map((r) => [r.name, r]));
const wanted = new Set();
const want = (name) => {
  if (wanted.has(name) || !byName.has(name)) return;
  wanted.add(name);
  if (byName.get(name).meta) words(byName.get(name).meta).forEach(want);
};
list.filter((r) => r.score).forEach((r) => want(r.name));

const kept = list.filter((r) => wanted.has(r.name));

// The many forms of one letter are written once. A single character from the private range stands for them in a rule.
const pieces = new Set();
for (const map of [replace.tag, replace.pre, replace.inter, replace.post])
  for (const text of map.values())
    for (const [letters, mark] of [['i', ''], ['', ''], ['i', '\\xff'], ['', '\\xff']]) {
      const piece = translate(expand(text) + mark, letters)?.[0].slice(0, mark ? -4 : undefined);
      if (piece?.length > 12) pieces.add(piece);
    }
const letters = [...pieces].sort((a, b) => b.length - a.length);
for (const rule of kept)
  if (rule.re) letters.forEach((piece, n) => (rule.re[0] = rule.re[0].replaceAll(piece, String.fromCharCode(0xe000 + n))));
if (process.env.SPAM_RULES_STUDY) writeFileSync(process.env.SPAM_RULES_STUDY, JSON.stringify({ kept, left }));
writeFileSync(
  join(root, 'apps/desktop/src/lib/spam/rules.json'),
  JSON.stringify({
    source: 'Apache SpamAssassin',
    version,
    notice: readFileSync(join(source, 'NOTICE'), 'latin1').split('\n\n').slice(0, 2).join('\n\n').trim(),
    freemail: lists.freemail.join(' ').toLowerCase(),
    tlds: [...lists.tlds].join(' '),
    tlds2: [...lists.tlds2].join(' '),
    tlds3: [...lists.tlds3].join(' '),
    shorteners: lists.shorteners.join(' '),
    addresses: lists.addresses,
    hosts: lists.hosts,
    redirects: lists.redirects.map((r) => regex(r)).filter(Boolean),
    letters,
    rules: kept,
  }) + '\n',
);
console.log(`${kept.length} of ${list.length} rules, ${kept.filter((r) => r.score).length} with a score, ${left.length} not translated`);
