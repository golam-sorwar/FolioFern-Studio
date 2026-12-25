/** Local Email Sandbox helpers: safe copyable setup examples and isolated email previews. */
import type { MailProject } from '@/bindings/MailProject';
import type { MailLink } from '@/bindings/MailLink';
import { sanitizeInertMarkup } from '@/lib/devtools';

export interface EmailConfigExample {
  id: string;
  title: string;
  language: string;
  code: string;
  note?: string;
}

export interface ExampleOptions {
  /** Mask password values for on-screen display. */
  maskSecrets?: boolean;
  /** Include optional generated credentials even when authentication is not required. */
  includeCredentials?: boolean;
  /** Override API port with the currently bound port (e.g. if different from saved). */
  boundApiPort?: number | null;
  /** Override SMTP port with the currently bound port. */
  boundSmtpPort?: number | null;
}

export interface PreviewOptions {
  images: boolean;
  dark: boolean;
  inline: Map<string, string>;
  blockedReasons?: Map<string, string>;
  /** The links that can be chosen, as the service found them. */
  links?: readonly MailLink[];
}

export interface EmailPreviewResult {
  html: string;
  truncated: boolean;
  hiddenImages: number;
  shownImages: number;
  missingCids: string[];
  blockedCids: { id: string; reason: string }[];
  blockedScripts: number;
  blockedEvents: number;
  blockedRemoteRefs: number;
  blockedDangerousTags: number;
}

export const MAX_EMAIL_HTML_SOURCE = 128_000;
const MAX_INLINE_EXPANSIONS = 50;
const MAX_EXPANDED_IMAGE_CHARS = 14_000_000;
const SAFE_DATA_IMAGE = /^data:image\/(?:png|jpeg|gif|webp|bmp);base64,[A-Za-z0-9+/=]+$/i;
const EMAIL_PREVIEW_CSP =
  "default-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:; form-action 'none'; base-uri 'none'";

export const emailDevices = [
  { id: 'desktop', label: 'Desktop', width: 1024 },
  { id: 'tablet', label: 'Tablet', width: 768 },
  { id: 'mobile', label: 'Mobile', width: 375 },
] as const;

export type EmailDeviceId = (typeof emailDevices)[number]['id'];

function hasControlChars(s: string): boolean {
  for (let i = 0; i < s.length; i += 1) {
    const code = s.charCodeAt(i);
    if (code < 0x20 || code === 0x7f) return true;
  }
  return false;
}

function stripBrackets(host: string): string {
  const trimmed = host.trim();
  return trimmed.startsWith('[') && trimmed.endsWith(']') ? trimmed.slice(1, -1) : trimmed;
}

function projectHost(project: MailProject): string {
  const raw = project.smtpHost.trim();
  if (!raw || hasControlChars(raw) || raw === '0.0.0.0' || raw === '::' || raw === '[::]') return '127.0.0.1';
  return stripBrackets(raw);
}

function apiHostBare(project: MailProject): string {
  const raw = project.apiHost.trim();
  if (!raw || hasControlChars(raw) || raw === '0.0.0.0' || raw === '::' || raw === '[::]') return '127.0.0.1';
  return stripBrackets(raw);
}

/** Formats an HTTP base URL for a loopback API host, bracketing IPv6 literals. */
export function formatApiUrl(host: string, port: number): string {
  const bare = stripBrackets(host.trim() || '127.0.0.1');
  if (bare.includes(':')) return `http://[${bare}]:${port}`;
  return `http://${bare}:${port}`;
}

/** Formats a host:port string for display, bracketing IPv6 literals. */
export function formatHostPort(host: string, port: number): string {
  const bare = stripBrackets(host.trim() || '127.0.0.1');
  if (bare.includes(':')) return `[${bare}]:${port}`;
  return `${bare}:${port}`;
}

function escDotenv(value: string): string {
  const escaped = value.replace(/\\/g, '\\\\').replace(/"/g, '\\"').replace(/\$/g, '\\$').replace(/`/g, '\\`');
  return /[\s"'#\\$`]/.test(value) ? `"${escaped}"` : escaped;
}
function escPhpSingle(value: string): string {
  return value.replace(/\\/g, '\\\\').replace(/'/g, "\\'");
}
function escJsSingle(value: string): string {
  return value.replace(/\\/g, '\\\\').replace(/'/g, "\\'");
}
function escPySingle(value: string): string {
  return value.replace(/\\/g, '\\\\').replace(/'/g, "\\'");
}
function escRubySingle(value: string): string {
  return value.replace(/\\/g, '\\\\').replace(/'/g, "\\'");
}
function escCSharp(value: string): string {
  return value.replace(/\\/g, '\\\\').replace(/"/g, '\\"');
}
function escYaml(value: string): string {
  return `"${value.replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"`;
}
function escSh(value: string): string {
  if (/^[A-Za-z0-9._/:@%+=,-]+$/.test(value)) return value;
  return `'${value.replace(/'/g, "'\\''")}'`;
}

function sanitizeConfigText(value: string, fallback = ''): string {
  if (hasControlChars(value)) return fallback;
  return value;
}

export function emailConfigExamples(project: MailProject, options: ExampleOptions = {}): EmailConfigExample[] {
  const host = projectHost(project);
  const port = options.boundSmtpPort ?? project.smtpPort;
  const useAuth = project.authRequired || (!!options.includeCredentials && !!(project.smtpUser && project.smtpPassword));
  const user = sanitizeConfigText(project.smtpUser);
  const rawPass = sanitizeConfigText(project.smtpPassword);
  const pass = options.maskSecrets && rawPass ? '••••••••' : rawPass;
  const isIpv6 = host.includes(':');
  const displayHostPort = formatHostPort(host, port);
  const hasInvalidCreds = useAuth && (!user || !rawPass);

  const authNote = hasInvalidCreds
    ? 'Set a valid SMTP username and password in Connection setup before copying credentials.'
    : project.authRequired
      ? 'Authentication is required for this project. Secrets are masked on screen by default.'
      : useAuth
        ? 'Optional credentials shown for testing. Authentication is not required by this project.'
        : 'Authentication is off for this project; no username or password is needed.';

  return [
    {
      id: 'laravel',
      title: 'Laravel',
      language: 'dotenv',
      note: authNote,
      code: [
        'MAIL_MAILER=smtp',
        `MAIL_HOST=${escDotenv(host)}`,
        `MAIL_PORT=${port}`,
        ...(useAuth
          ? [`MAIL_USERNAME=${escDotenv(user)}`, `MAIL_PASSWORD=${escDotenv(pass)}`]
          : ['MAIL_USERNAME=', 'MAIL_PASSWORD=']),
        'MAIL_ENCRYPTION=null',
      ].join('\n'),
    },
    {
      id: 'php',
      title: 'PHP (PHPMailer)',
      language: 'php',
      note: authNote,
      code: [
        '<?php',
        'use PHPMailer\\PHPMailer\\PHPMailer;',
        '$mail = new PHPMailer(true);',
        '$mail->isSMTP();',
        `$mail->Host = '${escPhpSingle(host)}';`,
        `$mail->Port = ${port};`,
        `$mail->SMTPAuth = ${useAuth ? 'true' : 'false'};`,
        ...(useAuth ? [`$mail->Username = '${escPhpSingle(user)}';`, `$mail->Password = '${escPhpSingle(pass)}';`] : []),
        "$mail->SMTPSecure = '';",
        '$mail->SMTPAutoTLS = false;',
        "$mail->setFrom('dev@example.test');",
        "$mail->addAddress('you@example.test');",
        "$mail->Subject = 'Local sandbox test';",
        "$mail->Body = 'Captured locally — never delivered.';",
        '$mail->send();',
      ].join('\n'),
    },
    {
      id: 'node',
      title: 'Node.js (Nodemailer)',
      language: 'javascript',
      note: authNote,
      code: [
        "import nodemailer from 'nodemailer';",
        'const transport = nodemailer.createTransport({',
        `  host: '${escJsSingle(host)}',`,
        `  port: ${port},`,
        '  secure: false,',
        '  ignoreTLS: true,',
        ...(useAuth ? [`  auth: { user: '${escJsSingle(user)}', pass: '${escJsSingle(pass)}' },`] : []),
        '});',
        "await transport.sendMail({ from: 'dev@example.test', to: 'you@example.test', subject: 'Local sandbox test', text: 'Captured locally' });",
      ].join('\n'),
    },
    {
      id: 'python',
      title: 'Python',
      language: 'python',
      note: authNote,
      code: [
        'import smtplib',
        'from email.message import EmailMessage',
        'msg = EmailMessage()',
        "msg['From'] = 'dev@example.test'",
        "msg['To'] = 'you@example.test'",
        "msg['Subject'] = 'Test from Python'",
        "msg.set_content('Captured locally')",
        `with smtplib.SMTP('${escPySingle(host)}', ${port}) as smtp:`,
        ...(useAuth ? [`    smtp.login('${escPySingle(user)}', '${escPySingle(pass)}')`] : []),
        '    smtp.send_message(msg)',
      ].join('\n'),
    },
    {
      id: 'django',
      title: 'Django',
      language: 'python',
      note: authNote,
      code: [
        "EMAIL_BACKEND = 'django.core.mail.backends.smtp.EmailBackend'",
        `EMAIL_HOST = '${escPySingle(host)}'`,
        `EMAIL_PORT = ${port}`,
        'EMAIL_USE_TLS = False',
        'EMAIL_USE_SSL = False',
        ...(useAuth
          ? [`EMAIL_HOST_USER = '${escPySingle(user)}'`, `EMAIL_HOST_PASSWORD = '${escPySingle(pass)}'`]
          : ["EMAIL_HOST_USER = ''", "EMAIL_HOST_PASSWORD = ''"]),
      ].join('\n'),
    },
    {
      id: 'rails',
      title: 'Ruby on Rails',
      language: 'ruby',
      note: authNote,
      code: [
        '# config/environments/development.rb',
        'config.action_mailer.delivery_method = :smtp',
        'config.action_mailer.smtp_settings = {',
        `  address: '${escRubySingle(host)}',`,
        `  port: ${port},`,
        ...(useAuth
          ? ['  authentication: :plain,', `  user_name: '${escRubySingle(user)}',`, `  password: '${escRubySingle(pass)}',`]
          : []),
        '  enable_starttls_auto: false',
        '}',
      ].join('\n'),
    },
    {
      id: 'dotnet',
      title: '.NET',
      language: 'csharp',
      note: authNote,
      code: [
        'using MailKit.Net.Smtp;',
        'using MimeKit;',
        'var message = new MimeMessage();',
        'message.From.Add(MailboxAddress.Parse("dev@example.test"));',
        'message.To.Add(MailboxAddress.Parse("you@example.test"));',
        'message.Subject = "Test from .NET";',
        'message.Body = new TextPart("plain") { Text = "Captured locally" };',
        'using var client = new SmtpClient();',
        `await client.ConnectAsync("${escCSharp(host)}", ${port}, MailKit.Security.SecureSocketOptions.None);`,
        ...(useAuth ? [`await client.AuthenticateAsync("${escCSharp(user)}", "${escCSharp(pass)}");`] : []),
        'await client.SendAsync(message);',
        'await client.DisconnectAsync(true);',
      ].join('\n'),
    },
    {
      id: 'wordpress',
      title: 'WordPress',
      language: 'php',
      note: authNote,
      code: [
        "add_action('phpmailer_init', function ($phpmailer) {",
        '  $phpmailer->isSMTP();',
        `  $phpmailer->Host = '${escPhpSingle(host)}';`,
        `  $phpmailer->Port = ${port};`,
        `  $phpmailer->SMTPAuth = ${useAuth ? 'true' : 'false'};`,
        ...(useAuth
          ? [`  $phpmailer->Username = '${escPhpSingle(user)}';`, `  $phpmailer->Password = '${escPhpSingle(pass)}';`]
          : []),
        "  $phpmailer->SMTPSecure = '';",
        '  $phpmailer->SMTPAutoTLS = false;',
        '});',
      ].join('\n'),
    },
    {
      id: 'docker',
      title: 'Docker',
      language: 'yaml',
      note: 'QuireHut binds to loopback only and never listens on 0.0.0.0. On Linux, use --network host so the container shares the host loopback namespace. On macOS/Windows Docker Desktop, host.docker.internal works only when the container runtime routes it to host loopback.',
      code: [
        '# Linux (same network namespace as QuireHut — recommended):',
        '# docker run --network host ...',
        'services:',
        '  app:',
        '    network_mode: host',
        '    environment:',
        `      MAIL_HOST: ${escYaml(isIpv6 ? '::1' : host)}`,
        `      MAIL_PORT: ${port}`,
        ...(useAuth ? [`      MAIL_USERNAME: ${escYaml(user)}`, `      MAIL_PASSWORD: ${escYaml(pass)}`] : []),
        '',
        '# Harmless TCP check (does not send or delete mail):',
        `# python3 -c "import socket; s=socket.create_connection((${JSON.stringify(host)}, ${port}), 2); print(s.recv(120).decode()); s.close()"`,
      ].join('\n'),
    },
    {
      id: 'generic',
      title: 'Generic SMTP',
      language: 'text',
      note: `${authNote} Plain local SMTP only (no TLS or STARTTLS).`,
      code: [
        `Address: ${displayHostPort}`,
        `Host: ${host}`,
        `Port: ${port}`,
        'Encryption / TLS: none (plain loopback SMTP only)',
        `Authentication: ${project.authRequired ? 'required (PLAIN or LOGIN)' : 'optional (disabled)'}`,
        ...(useAuth ? [`Username: ${user}`, `Password: ${pass}`] : []),
      ].join('\n'),
    },
  ];
}

export function emailApiExamples(project: MailProject, options: ExampleOptions = {}): EmailConfigExample[] {
  if (!project.apiEnabled) {
    return [
      {
        id: 'api-disabled',
        title: 'Local REST API (disabled)',
        language: 'text',
        note: 'Enable the local REST API in Connection setup to use HTTP or CLI inspection.',
        code: '# The local REST API is disabled for this project.\n# SMTP capture continues to work without the HTTP API.',
      },
    ];
  }
  const host = apiHostBare(project);
  const port = options.boundApiPort ?? project.apiPort;
  const api = formatApiUrl(host, port);
  const q = escSh;
  return [
    {
      id: 'curl',
      title: 'Local REST API (read-only)',
      language: 'bash',
      note: 'Tokenless loopback API. Another program on this computer can read or change captured mail while the API is running. SMTP auth does not secure REST.',
      code: [
        `curl ${q(`${api}/api/health`)}`,
        `curl ${q(`${api}/api/checkpoint`)}`,
        `curl ${q(`${api}/api/messages?search=verify`)}`,
        `curl ${q(`${api}/api/messages/wait?subject=Verify&timeoutMs=10000`)}`,
        `curl ${q(`${api}/api/messages/1`)}`,
        `curl ${q(`${api}/api/messages/1/attachments`)}`,
      ].join('\n'),
    },
    {
      id: 'cli',
      title: 'QuireHut CLI (read-only)',
      language: 'bash',
      note: 'Non-destructive commands only. Use `quirehut-cli mail serve --temp` for isolated headless test runs.',
      code: [
        `quirehut-cli mail --api ${q(api)} checkpoint`,
        `quirehut-cli mail --api ${q(api)} list`,
        `quirehut-cli mail --api ${q(api)} wait --subject Verify --timeout-ms 10000`,
        `quirehut-cli mail --api ${q(api)} show 1`,
        `quirehut-cli mail --api ${q(api)} codes 1`,
        `quirehut-cli mail --api ${q(api)} raw 1`,
      ].join('\n'),
    },
    {
      id: 'automation',
      title: 'Automation recipe (non-destructive)',
      language: 'bash',
      note: 'Uses a monotonic checkpoint instead of clearing the inbox, so concurrent test runs with the same subject do not collide.',
      code: [
        `API=${q(api)}`,
        '# 1. Record a monotonic checkpoint before triggering your app',
        'AFTER_ID=$(quirehut-cli mail --api "$API" checkpoint)',
        '# 2. Trigger a synthetic local email with a correlation header (e.g. X-Test-Run: run-1)',
        '# 3. Wait only for messages captured after AFTER_ID',
        'MSG_JSON=$(quirehut-cli mail --api "$API" wait --after-id "$AFTER_ID" --envelope-to user@example.test --subject Verify --header "X-Test-Run:run-1" --timeout-ms 10000 --json)',
        'MSG_ID=$(printf "%s" "$MSG_JSON" | python3 -c "import json,sys; print(json.load(sys.stdin)[\'message\'][\'id\'])")',
        '# 4. Read verification code as a string (preserves leading zeros)',
        'quirehut-cli mail --api "$API" codes "$MSG_ID" --json',
        '# 5. Verify attachments without clearing the mailbox',
        'quirehut-cli mail --api "$API" attachments "$MSG_ID"',
      ].join('\n'),
    },
  ];
}

/** Separate destructive cleanup examples — never mixed into quick-start setup blocks. */
export function emailCleanupExamples(project: MailProject, options: ExampleOptions = {}): EmailConfigExample[] {
  if (!project.apiEnabled) return [];
  const host = apiHostBare(project);
  const port = options.boundApiPort ?? project.apiPort;
  const api = formatApiUrl(host, port);
  const q = escSh;
  return [
    {
      id: 'cleanup-curl',
      title: `Clear messages in ${project.name} (REST)`,
      language: 'bash',
      note: `Permanently deletes all captured messages and attachments in ${project.name}. Does not affect other projects or reset the checkpoint counter.`,
      code: `curl -X POST ${q(`${api}/api/messages/clear`)}`,
    },
    {
      id: 'cleanup-cli',
      title: `Clear messages in ${project.name} (CLI)`,
      language: 'bash',
      note: `Permanently deletes all captured messages and attachments in ${project.name}. Requires explicit --yes confirmation.`,
      code: `quirehut-cli mail --api ${q(api)} clear --yes`,
    },
  ];
}

/** The address of a link as a person reads it. HTML writes `&` in another way. */
export function linkAddress(url: string): string {
  return url
    .replace(/&(?:quot|#34);/g, '"')
    .replace(/&#(?:39|x27);/gi, "'")
    .replace(/&(?:amp|#38|#x26);/gi, '&')
    .trim();
}

/** Whether a link can leave the email: only web and mail addresses can. */
const opens = (url: string) => /^(?:https?:\/\/[^/?#]|mailto:.)/i.test(linkAddress(url));

/** Numbers the links of an email, so that the page can say which one was chosen. Their addresses stay out of the frame. */
function markLinks(html: string, links: readonly MailLink[]): string {
  const at = new Map<string, number>();
  links.forEach((l, i) => at.has(l.url) || at.set(l.url, i));
  return html.replace(/<a\b((?:[^>"']|"[^"]*"|'[^']*')*)>/gi, (_tag, all: string) => {
    const attributes = all.replace(/\sdata-qh-[\w-]+(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+))?/gi, '');
    const m = /\shref\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/i.exec(attributes);
    const href = (m?.[1] ?? m?.[2] ?? m?.[3] ?? '').trim();
    if (/^#./.test(href)) return `<a data-qh-anchor="${escapeHtml(linkAddress(href.slice(1)))}"${attributes.replace(m![0], '')}>`;
    const index = at.get(href);
    return index === undefined || !opens(href) ? `<a${attributes}>` : `<a data-qh-link="${index}"${attributes}>`;
  });
}

/** Plain text with its web addresses as links. */
function linkedText(text: string, links: readonly MailLink[]): string {
  const at = new Map<string, number>();
  links.forEach((l, i) => at.has(l.url) || at.set(l.url, i));
  let out = '';
  let from = 0;
  for (const m of text.matchAll(/\b(?:https?:\/\/|mailto:)[^\s<>"')\]]+/gi)) {
    const address = m[0].replace(/[.,;]+$/, '');
    const index = at.get(address);
    if (index === undefined || !opens(address)) continue;
    out += `${escapeHtml(text.slice(from, m.index))}<a data-qh-link="${index}">${escapeHtml(address)}</a>`;
    from = m.index + address.length;
  }
  return out + escapeHtml(text.slice(from));
}

function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!);
}

/** Normalizes a MIME Content-ID or cid: reference for exact comparison. */
export function normalizeContentId(raw: string): string {
  let s = raw.trim();
  s = s.replace(/^cid:/i, '');
  try {
    s = decodeURIComponent(s);
  } catch {
    // Keep literal value when percent encoding is malformed.
  }
  s = s.trim();
  if (s.startsWith('<') && s.endsWith('>') && s.length >= 2) {
    s = s.slice(1, -1).trim();
  }
  return s.toLowerCase();
}

function extractBodyContent(sanitized: string): string {
  // Never reuse a message-provided <head> (closed or unclosed) inside our isolated frame document.
  let withoutHead = sanitized.replace(/<head\b[^>]*>[\s\S]*?<\/head\s*>/gi, '');
  withoutHead = withoutHead.replace(
    /<head\b[^>]*>(?:\s*<(?:style|title|meta|link|base|script)\b[^>]*>[\s\S]*?<\/(?:style|title|script)\s*>|\s*<(?:meta|link|base)\b[^>]*\/?>|\s*<!--[\s\S]*?-->|\s)*/gi,
    '',
  );
  const bodyMatch = withoutHead.match(/<body\b[^>]*>([\s\S]*?)<\/body\s*>/i);
  const body = bodyMatch ? (bodyMatch[1] ?? '') : withoutHead.replace(/<\/?(?:!doctype|html|body)\b[^>]*>/gi, '');
  // Strip CSS @import rules (including quoted forms without url(...)) inside <style> blocks.
  return body.replace(/<style\b[^>]*>[\s\S]*?<\/style\s*>/gi, (styleTag) => styleTag.replace(/@import\b[^;]*(?:;|$)/gi, ''));
}

/**
 * Safely prepares an isolated email preview document:
 * 1. Bounds untrusted HTML source BEFORE any binary/base64 expansion.
 * 2. Replaces `<img src="cid:...">` with inert `data-qh-cid` placeholders.
 * 3. Runs the shared inert sanitizer without weakening it.
 * 4. Wraps only body markup in a fresh document with a strict CSP constructed by the app.
 * 5. Expands only exact Content-ID matches using verified raster data URLs when images are enabled.
 */
export function emailPreviewResult(html: string, text: string, options: PreviewOptions): EmailPreviewResult {
  let raw = html.trim();
  let truncated = false;
  if (!raw && text.trim()) {
    const plainSource = text.length > MAX_EMAIL_HTML_SOURCE ? text.slice(0, MAX_EMAIL_HTML_SOURCE) : text;
    if (text.length > MAX_EMAIL_HTML_SOURCE) truncated = true;
    raw = `<pre style="white-space:pre-wrap;font-family:ui-monospace,Menlo,monospace">${linkedText(plainSource, options.links ?? [])}</pre>`;
  } else if (raw.length > MAX_EMAIL_HTML_SOURCE) {
    raw = raw.slice(0, MAX_EMAIL_HTML_SOURCE);
    truncated = true;
  }
  if (html.trim()) raw = markLinks(raw, options.links ?? []);

  // Step 2: Convert `<img src="cid:...">` into inert placeholders BEFORE sanitizing or expanding blobs.
  let hiddenImages = 0;
  let shownImages = 0;
  const missingCids: string[] = [];
  const blockedCids: { id: string; reason: string }[] = [];

  const placeholderized = raw.replace(/<img\b((?:[^>"']|"[^"]*"|'[^']*')*)>/gi, (fullTag, attrs: string) => {
    const srcMatch = attrs.match(/\bsrc\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/i);
    const src = (srcMatch?.[1] ?? srcMatch?.[2] ?? srcMatch?.[3] ?? '').trim();
    const altMatch = attrs.match(/\balt\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/i);
    const alt = (altMatch?.[1] ?? altMatch?.[2] ?? altMatch?.[3] ?? '').trim();
    if (/^cid:/i.test(src)) {
      const cid = normalizeContentId(src);
      if (!options.images) {
        hiddenImages += 1;
        return `<span class="qh-image-off" data-qh-placeholder="hidden">[Embedded image hidden${alt ? `: ${escapeHtml(alt)}` : ''}]</span>`;
      }
      return `<img data-qh-cid="${escapeHtml(cid)}" alt="${escapeHtml(alt)}">`;
    }
    if (!options.images) {
      hiddenImages += 1;
      return `<span class="qh-image-off" data-qh-placeholder="hidden">[Image hidden${alt ? `: ${escapeHtml(alt)}` : ''}]</span>`;
    }
    if (/^data:image\/(?:png|jpeg|gif|webp|bmp);base64,/i.test(src) && SAFE_DATA_IMAGE.test(src)) {
      return fullTag;
    }
    blockedCids.push({ id: src.slice(0, 80) || 'image', reason: 'Remote or unsupported image blocked offline.' });
    return `<span class="qh-image-off">[Blocked image${alt ? `: ${escapeHtml(alt)}` : ''}]</span>`;
  });

  // Also strip any CSS url(cid:...) references so CID expansion never leaks into CSS.
  const withoutCssCid = placeholderized.replace(/url\(\s*(['"]?)cid:[^)]+\1\s*\)/gi, 'none');

  // Step 3: Sanitize with shared strict sanitizer.
  const sanitized = sanitizeInertMarkup(withoutCssCid);
  const bodyOnly = extractBodyContent(sanitized.html);

  // Build normalized exact-match lookup map from approved raster data URLs only.
  const approved = new Map<string, string>();
  for (const [key, url] of options.inline) {
    if (SAFE_DATA_IMAGE.test(url)) {
      approved.set(normalizeContentId(key), url);
    }
  }
  const reasons = new Map<string, string>();
  if (options.blockedReasons) {
    for (const [key, why] of options.blockedReasons) {
      reasons.set(normalizeContentId(key), why);
    }
  }

  // Step 5: Expand approved `data-qh-cid` placeholders with strict count & total-size budgets.
  let expandedChars = 0;
  let expandedCount = 0;
  const resolved = bodyOnly.replace(/<img\b([^>]*\bdata-qh-cid="([^"]*)"[^>]*)>/gi, (_tag, attrs: string, rawCid: string) => {
    const altMatch = attrs.match(/\balt="([^"]*)"/i);
    const alt = altMatch?.[1] ?? '';
    const cid = normalizeContentId(rawCid);
    const dataUrl = approved.get(cid);
    if (!dataUrl) {
      const reason = reasons.get(cid);
      if (reason) {
        if (!blockedCids.some((b) => b.id === cid)) blockedCids.push({ id: cid, reason });
        return `<span class="qh-image-off">[Image blocked: ${escapeHtml(reason)}]</span>`;
      }
      if (!missingCids.includes(cid)) missingCids.push(cid);
      return `<span class="qh-image-off">[Missing embedded image: cid:${escapeHtml(cid)}]</span>`;
    }
    if (expandedCount >= MAX_INLINE_EXPANSIONS) {
      const reason = 'Exceeded maximum embedded image count (50).';
      if (!blockedCids.some((b) => b.id === cid)) blockedCids.push({ id: cid, reason });
      return `<span class="qh-image-off">[Image skipped: ${escapeHtml(reason)}]</span>`;
    }
    if (expandedChars + dataUrl.length > MAX_EXPANDED_IMAGE_CHARS) {
      const reason = 'Exceeded total embedded image display budget.';
      if (!blockedCids.some((b) => b.id === cid)) blockedCids.push({ id: cid, reason });
      return `<span class="qh-image-off">[Image skipped: ${escapeHtml(reason)}]</span>`;
    }
    expandedCount += 1;
    expandedChars += dataUrl.length;
    shownImages += 1;
    return `<img src="${dataUrl}" alt="${alt}">`;
  });

  const truncationBanner = truncated
    ? '<div class="qh-truncation-banner" role="note">This message exceeded the 128,000-character preview limit and was shortened for display. Use Save EML… to inspect the complete message.</div>'
    : '';

  const style = `<style>html,body{margin:0;padding:12px;font-family:system-ui,-apple-system,"Segoe UI",sans-serif;line-height:1.5;overflow-wrap:anywhere}img{max-width:100%;height:auto}.qh-image-off{display:inline-block;padding:3px 7px;margin:2px;border:1px dashed #888;border-radius:4px;color:#555;font-size:12px}.qh-truncation-banner{margin-bottom:10px;padding:8px 10px;border:1px solid #c27803;border-radius:6px;background:#fef3c7;color:#78350f;font-size:12px}:where(a[data-qh-link],a[data-qh-anchor]){color:#0b57d0;text-decoration:underline}${
    options.dark
      ? 'html{color-scheme:dark;background:#111;color:#eee}body{background:#111;color:#eee}:where(a[data-qh-link],a[data-qh-anchor]){color:#8ab4f8}.qh-image-off{color:#bbb;border-color:#666}.qh-truncation-banner{background:#3b2706;color:#fde68a;border-color:#92400e}'
      : 'html{color-scheme:light;background:#fff;color:#111}body{background:#fff;color:#111}'
  }</style>`;

  const doc = `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${EMAIL_PREVIEW_CSP}">${style}</head><body>${truncationBanner}${resolved}</body></html>`;

  return {
    html: doc,
    truncated,
    hiddenImages,
    shownImages,
    missingCids,
    blockedCids,
    blockedScripts: sanitized.blockedScripts,
    blockedEvents: sanitized.blockedEvents,
    blockedRemoteRefs: sanitized.blockedRemoteRefs,
    blockedDangerousTags: sanitized.blockedDangerousTags,
  };
}

/** Convenience wrapper returning only the sanitized HTML document string. */
export function emailPreviewDocument(html: string, text: string, options: PreviewOptions): string {
  return emailPreviewResult(html, text, options).html;
}
