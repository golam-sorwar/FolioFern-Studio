/** Local Email Sandbox helpers: copyable setup examples and sandboxed email previews. */
import type { MailProject } from '@/bindings/MailProject';
import { htmlPreviewDocument, sanitizeInertMarkup } from '@/lib/devtools';

export interface EmailConfigExample {
  id: string;
  title: string;
  language: string;
  code: string;
}

export const emailDevices = [
  { id: 'desktop', label: 'Desktop', width: 1024 },
  { id: 'tablet', label: 'Tablet', width: 768 },
  { id: 'mobile', label: 'Mobile', width: 375 },
] as const;

export type EmailDeviceId = (typeof emailDevices)[number]['id'];

function projectHost(project: MailProject): string {
  return project.smtpHost === '0.0.0.0' || project.smtpHost === '::' ? '127.0.0.1' : project.smtpHost;
}

function containerHost(project: MailProject): string {
  const host = projectHost(project);
  return host === '127.0.0.1' || host === 'localhost' ? 'host.docker.internal' : host;
}

export function emailConfigExamples(project: MailProject): EmailConfigExample[] {
  const host = projectHost(project);
  const port = project.smtpPort;
  const user = project.smtpUser || 'dev';
  const pass = project.smtpPassword || 'local-test-password';
  const dockerHost = containerHost(project);
  return [
    {
      id: 'laravel',
      title: 'Laravel',
      language: 'dotenv',
      code: [
        'MAIL_MAILER=smtp',
        `MAIL_HOST=${host}`,
        `MAIL_PORT=${port}`,
        `MAIL_USERNAME=${user}`,
        `MAIL_PASSWORD=${pass}`,
        'MAIL_ENCRYPTION=null',
      ].join('\n'),
    },
    {
      id: 'php',
      title: 'PHP (PHPMailer)',
      language: 'php',
      code: [
        '<?php',
        'use PHPMailer\\PHPMailer\\PHPMailer;',
        '$mail = new PHPMailer(true);',
        '$mail->isSMTP();',
        `$mail->Host = '${host}';`,
        `$mail->Port = ${port};`,
        '$mail->SMTPAuth = true;',
        `$mail->Username = '${user}';`,
        `$mail->Password = '${pass}';`,
        "$mail->setFrom('dev@example.test');",
        "$mail->addAddress('you@example.test');",
        "$mail->Subject = 'Test';",
        "$mail->Body = 'Captured locally';",
        '$mail->send();',
      ].join('\n'),
    },
    {
      id: 'node',
      title: 'Node.js (Nodemailer)',
      language: 'javascript',
      code: [
        "import nodemailer from 'nodemailer';",
        'const transport = nodemailer.createTransport({',
        `  host: '${host}',`,
        `  port: ${port},`,
        '  secure: false,',
        `  auth: { user: '${user}', pass: '${pass}' },`,
        '});',
        "await transport.sendMail({ from: 'dev@example.test', to: 'you@example.test', subject: 'Test', text: 'Captured locally' });",
      ].join('\n'),
    },
    {
      id: 'python',
      title: 'Python',
      language: 'python',
      code: [
        'import smtplib',
        'from email.message import EmailMessage',
        'msg = EmailMessage()',
        "msg['From'] = 'dev@example.test'",
        "msg['To'] = 'you@example.test'",
        "msg['Subject'] = 'Test from Python'",
        "msg.set_content('Captured locally')",
        `with smtplib.SMTP('${host}', ${port}) as smtp:`,
        `    smtp.login('${user}', '${pass}')`,
        '    smtp.send_message(msg)',
      ].join('\n'),
    },
    {
      id: 'django',
      title: 'Django',
      language: 'python',
      code: [
        "EMAIL_BACKEND = 'django.core.mail.backends.smtp.EmailBackend'",
        `EMAIL_HOST = '${host}'`,
        `EMAIL_PORT = ${port}`,
        'EMAIL_USE_TLS = False',
        'EMAIL_USE_SSL = False',
        `EMAIL_HOST_USER = '${user}'`,
        `EMAIL_HOST_PASSWORD = '${pass}'`,
      ].join('\n'),
    },
    {
      id: 'rails',
      title: 'Ruby on Rails',
      language: 'ruby',
      code: [
        '# config/environments/development.rb',
        'config.action_mailer.delivery_method = :smtp',
        'config.action_mailer.smtp_settings = {',
        `  address: '${host}',`,
        `  port: ${port},`,
        '  authentication: :plain,',
        `  user_name: '${user}',`,
        `  password: '${pass}',`,
        '  enable_starttls_auto: false',
        '}',
      ].join('\n'),
    },
    {
      id: 'dotnet',
      title: '.NET',
      language: 'csharp',
      code: [
        'using MailKit.Net.Smtp;',
        'using MimeKit;',
        'var message = new MimeMessage();',
        'message.From.Add(MailboxAddress.Parse("dev@example.test"));',
        'message.To.Add(MailboxAddress.Parse("you@example.test"));',
        'message.Subject = "Test from .NET";',
        'message.Body = new TextPart("plain") { Text = "Captured locally" };',
        'using var client = new SmtpClient();',
        `await client.ConnectAsync("${host}", ${port}, MailKit.Security.SecureSocketOptions.None);`,
        `await client.AuthenticateAsync("${user}", "${pass}");`,
        'await client.SendAsync(message);',
        'await client.DisconnectAsync(true);',
      ].join('\n'),
    },
    {
      id: 'wordpress',
      title: 'WordPress',
      language: 'php',
      code: [
        "add_action('phpmailer_init', function ($phpmailer) {",
        '  $phpmailer->isSMTP();',
        `  $phpmailer->Host = '${host}';`,
        `  $phpmailer->Port = ${port};`,
        '  $phpmailer->SMTPAuth = true;',
        `  $phpmailer->Username = '${user}';`,
        `  $phpmailer->Password = '${pass}';`,
        "  $phpmailer->SMTPSecure = '';",
        '  $phpmailer->SMTPAutoTLS = false;',
        '});',
      ].join('\n'),
    },
    {
      id: 'docker',
      title: 'Docker',
      language: 'yaml',
      code: [
        'services:',
        '  app:',
        '    environment:',
        `      MAIL_HOST: ${dockerHost}`,
        `      MAIL_PORT: ${port}`,
        `      MAIL_USERNAME: ${user}`,
        `      MAIL_PASSWORD: ${pass}`,
        '    extra_hosts:',
        '      - "host.docker.internal:host-gateway"',
      ].join('\n'),
    },
    {
      id: 'generic',
      title: 'Generic SMTP',
      language: 'text',
      code: [
        `Host: ${host}`,
        `Port: ${port}`,
        'Encryption / TLS: none (local only)',
        `Username: ${user}`,
        `Password: ${pass}`,
      ].join('\n'),
    },
  ];
}

export function emailApiExamples(project: MailProject): EmailConfigExample[] {
  const host = project.apiHost === '0.0.0.0' || project.apiHost === '::' ? '127.0.0.1' : project.apiHost;
  const api = `http://${host}:${project.apiPort}`;
  return [
    {
      id: 'curl',
      title: 'Local REST API',
      language: 'bash',
      code: [
        `curl ${api}/api/health`,
        `curl "${api}/api/messages?search=verify"`,
        `curl "${api}/api/messages/wait?subject=Verify&timeoutMs=10000"`,
        `curl ${api}/api/messages/1`,
        `curl ${api}/api/messages/1/attachments`,
        `curl -X POST ${api}/api/messages/clear`,
      ].join('\n'),
    },
    {
      id: 'cli',
      title: 'QuireHut CLI',
      language: 'bash',
      code: [
        `quirehut-cli mail --api ${api} list`,
        `quirehut-cli mail --api ${api} wait --subject Verify --timeout-ms 10000`,
        `quirehut-cli mail --api ${api} show 1`,
        `quirehut-cli mail --api ${api} codes 1`,
        `quirehut-cli mail --api ${api} raw 1`,
        `quirehut-cli mail --api ${api} clear --yes`,
      ].join('\n'),
    },
  ];
}

function escapeRegex(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!);
}

/** Looks up inline cid images and keeps all scripts and remote requests blocked. */
export function emailPreviewDocument(
  html: string,
  text: string,
  options: {
    images: boolean;
    dark: boolean;
    inline: Map<string, string>;
  },
): string {
  let source = html.trim();
  if (!source && text.trim()) {
    source = `<pre style="white-space:pre-wrap;font-family:ui-monospace,Menlo,monospace">${escapeHtml(text)}</pre>`;
  }
  for (const [id, url] of options.inline) {
    source = source.replace(new RegExp(`cid:${escapeRegex(id)}`, 'gi'), url);
  }
  if (!options.images) {
    source = source.replace(/<img\b[^>]*>/gi, '<span class="qh-image-off">[Image hidden]</span>');
  }
  const sanitized = sanitizeInertMarkup(source).html;
  let doc = htmlPreviewDocument(sanitized);
  const style = `<style>html,body{margin:0;padding:12px;font-family:system-ui,-apple-system,"Segoe UI",sans-serif;line-height:1.5}img{max-width:100%;height:auto}.qh-image-off{display:inline-block;padding:4px 8px;border:1px dashed #999;border-radius:4px;color:#666;font-size:12px}${
    options.dark
      ? 'html{color-scheme:dark;background:#111;color:#eee}body{background:#111;color:#eee}a{color:#8ab4f8}'
      : 'html{color-scheme:light;background:#fff;color:#111}body{background:#fff;color:#111}'
  }</style>`;
  doc = doc.replace(/(<head\b[^>]*>)/i, `$1${style}`);
  return doc;
}
