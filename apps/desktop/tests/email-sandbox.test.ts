import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import EmailSandboxView from '@/views/EmailSandboxView.vue';
import { DEV_TOOLS, searchDevTools } from '@/lib/devtools';
import {
  MAX_EMAIL_HTML_SOURCE,
  emailApiExamples,
  emailCleanupExamples,
  emailConfigExamples,
  emailPreviewDocument,
  emailPreviewResult,
  linkAddress,
  formatApiUrl,
} from '@/lib/emailSandbox';
import type { MailLink } from '@/bindings/MailLink';
import type { MailAttachment } from '@/bindings/MailAttachment';
import type { MailProject } from '@/bindings/MailProject';

const calls = vi.hoisted(() => [] as [string, any][]);
const delayedResolvers = vi.hoisted(() => new Map<string, (v: any) => void>());

const message = (id: number, subject = 'Invoice', projectId = 'default') => ({
  id,
  projectId,
  folder: 'inbox',
  fromName: '',
  fromAddress: 'billing@example.test',
  subject,
  preview: `preview ${id}`,
  read: false,
  starred: false,
  hasAttachments: false,
  attachmentCount: 0,
  receivedAt: '2026-01-03T00:00:00Z',
  atMs: 1000 + id,
  to: ['user@example.test'],
  cc: [],
  bcc: [],
  replyTo: [],
  tags: [],
  messageId: `<m-${id}@example.test>`,
  inReplyTo: '',
  conversationId: `c-${id}`,
  duplicateOf: null,
  encoding: 'utf-8',
  envelopeFrom: 'billing@example.test',
  envelopeTo: ['user@example.test'],
  validationCount: 0,
  size: 28,
});

const inbox: ReturnType<typeof message>[] = [];
const secondInbox: ReturnType<typeof message>[] = [];
let files: MailAttachment[] = [];
let hidden: string[] = [];
const delayNextInboxFor = vi.hoisted(() => ({ project: '' }));

const project: MailProject = {
  id: 'default',
  name: 'Default Project',
  color: '#0d5c36',
  smtpHost: '127.0.0.1',
  smtpPort: 1025,
  apiHost: '127.0.0.1',
  apiPort: 8025,
  apiEnabled: true,
  authRequired: false,
  smtpUser: 'dev',
  smtpPassword: 'random-local-password',
  autoStart: false,
  retentionDays: 0,
  maxMessages: 0,
  maxBytes: 0,
  maxAttempts: 0,
  protectStarred: true,
  notifications: false,
  notificationDetails: false,
  routingRules: [],
  simulations: [],
};

const projectB: MailProject = {
  ...project,
  id: 'proj-b',
  name: 'Project B',
  smtpPort: 1026,
  apiPort: 8026,
};

const makeStats = (count: number) => ({
  totalMessages: count,
  todayMessages: count,
  unread: count,
  duplicates: 0,
  acceptedAttempts: count,
  rejectedAttempts: 0,
  storageBytes: 4096,
  messageBytes: 0,
  attachmentBytes: 0,
  processingErrors: 0,
  attemptCount: count,
  lastCapturedAt: null,
  activeSimulations: 0,
  simulationStats: [],
});

const workspace = {
  projects: [
    {
      project,
      status: {
        projectId: 'default',
        smtpRunning: false,
        apiRunning: false,
        apiEnabled: true,
        smtpAddress: '127.0.0.1:1025',
        apiAddress: 'http://127.0.0.1:8025',
        smtpPortBound: null,
        apiPortBound: null,
        smtpError: null,
        apiError: null,
        suggestions: [],
      },
      stats: makeStats(0),
    },
    {
      project: projectB,
      status: {
        projectId: 'proj-b',
        smtpRunning: false,
        apiRunning: false,
        apiEnabled: true,
        smtpAddress: '127.0.0.1:1026',
        apiAddress: 'http://127.0.0.1:8026',
        smtpPortBound: null,
        apiPortBound: null,
        smtpError: null,
        apiError: null,
        suggestions: [],
      },
      stats: makeStats(0),
    },
  ],
  overview: {
    totalMessages: 0,
    todayMessages: 0,
    activeProjects: 0,
    acceptedAttempts: 0,
    rejectedAttempts: 0,
    duplicates: 0,
    storageBytes: 4096,
    recentAttempts: [],
    errors: [],
  },
};

vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: any) => {
    calls.push([name, args]);
    if (name === 'mailWorkspace') return Promise.resolve(workspace);
    if (name === 'mailInbox') {
      const target = args.project === 'proj-b' ? secondInbox : inbox;
      if (delayNextInboxFor.project === args.project) {
        delayNextInboxFor.project = '';
        return new Promise((resolve) => {
          delayedResolvers.set(args.project, resolve);
        });
      }
      return Promise.resolve({ messages: [...target], total: target.length, folders: [], tags: [], conversations: 0 });
    }
    if (name === 'mailSetFlags') {
      const row = inbox.find((m) => m.id === args.ids[0]);
      if (row && args.starred !== undefined) row.starred = args.starred;
    }
    if (name === 'mailMessage') {
      const list = args.project === 'proj-b' ? secondInbox : inbox;
      const row = list.find((m) => m.id === args.id)!;
      row.read = args.markRead;
      return Promise.resolve({
        message: row,
        attachments: files,
        links: [],
        validation: [],
        headers: [],
        envelope: {
          helo: 'test.local',
          from: 'billing@example.test',
          to: ['user@example.test', ...hidden],
          remoteAddr: '127.0.0.1',
          authUser: '',
          receivedAt: row.receivedAt,
          tls: false,
        },
        envelopeOnlyRecipients: hidden,
        html: '<b>hello</b>',
        text: 'hello',
        raw: 'raw message',
        verificationCodes: [],
        uncertainCodes: [],
        resetLinks: [],
        activationLinks: [],
        parseWarnings: [],
      });
    }
    if (name === 'mailInlineImages') return Promise.resolve([]);
    if (name === 'mailAttempts') return Promise.resolve([]);
    if (name === 'mailStartProject') return Promise.resolve(workspace.projects[0]!.status);
    if (name === 'mailTestConnection') return Promise.resolve({ ok: true, message: 'Connected', steps: ['220 ready'] });
    return Promise.resolve(null);
  },
}));

afterEach(() => {
  inbox.length = 0;
  secondInbox.length = 0;
  calls.length = 0;
  delayedResolvers.clear();
  delayNextInboxFor.project = '';
  localStorage.clear();
});

describe('email sandbox setup examples and previews', () => {
  it('finds Email Sandbox by all discovery names in Developer Tools', () => {
    const email = DEV_TOOLS.find((t) => t.id === 'email');
    expect(email?.title).toBe('Email Sandbox');
    for (const query of [
      'Email Sandbox',
      'SMTP',
      'Mail Testing',
      'Email Testing',
      'Local Mail',
      'Mail Catcher',
      'Email Preview',
    ]) {
      expect(
        searchDevTools(query).some((t) => t.id === 'email'),
        query,
      ).toBe(true);
    }
  });

  it('generates safe non-destructive examples from saved settings with proper escaping and IPv6 bracketing', () => {
    const p: MailProject = {
      ...project,
      smtpHost: '::1',
      smtpPort: 2525,
      apiHost: '::1',
      apiPort: 9090,
      authRequired: true,
      smtpUser: "app'user",
      smtpPassword: 'p$w\\d"quote',
    };
    expect(formatApiUrl('::1', 8025)).toBe('http://[::1]:8025');
    expect(formatApiUrl('[::1]', 8025)).toBe('http://[::1]:8025');
    expect(formatApiUrl('127.0.0.1', 8025)).toBe('http://127.0.0.1:8025');

    const masked = emailConfigExamples(p, { maskSecrets: true });
    expect(masked.find((e) => e.id === 'laravel')?.code).toContain('••••••••');
    expect(masked.find((e) => e.id === 'laravel')?.code).not.toContain('p$w');

    const examples = emailConfigExamples(p, { maskSecrets: false });
    expect(examples.map((e) => e.id)).toEqual([
      'laravel',
      'php',
      'node',
      'python',
      'django',
      'rails',
      'dotnet',
      'wordpress',
      'docker',
      'generic',
    ]);
    expect(examples.find((e) => e.id === 'laravel')?.code).toContain('MAIL_PORT=2525');
    expect(examples.find((e) => e.id === 'laravel')?.code).toContain('MAIL_PASSWORD="p\\$w\\\\d\\"quote"');
    expect(examples.find((e) => e.id === 'node')?.code).toContain("user: 'app\\'user'");
    expect(examples.find((e) => e.id === 'docker')?.note).toContain('host.docker.internal');
    expect(examples.find((e) => e.id === 'docker')?.code).toContain('network_mode: host');
    expect(examples.find((e) => e.id === 'docker')?.code).not.toContain('0.0.0.0');

    // When auth is off, default config omits invented credentials and login calls.
    const noAuth = emailConfigExamples(project);
    expect(noAuth.find((e) => e.id === 'laravel')?.code).toContain('MAIL_USERNAME=');
    expect(noAuth.find((e) => e.id === 'laravel')?.code).not.toContain('random-local-password');
    expect(noAuth.find((e) => e.id === 'python')?.code).not.toContain('smtp.login');
    expect(noAuth.find((e) => e.id === 'php')?.code).toContain('$mail->SMTPAuth = false;');

    // Explicit copy with credentials includes optional generated creds.
    const withCreds = emailConfigExamples(project, { includeCredentials: true, maskSecrets: false });
    expect(withCreds.find((e) => e.id === 'laravel')?.code).toContain('MAIL_PASSWORD=random-local-password');

    // Default API/CLI examples bracket IPv6 and contain NO destructive clear commands.
    const api = emailApiExamples(p);
    for (const ex of api) {
      expect(ex.code).not.toContain('/api/messages/clear');
      expect(ex.code).not.toContain('clear --yes');
    }
    expect(api.find((e) => e.id === 'curl')?.code).toContain(
      "'http://[::1]:9090/api/messages/wait?subject=Verify&timeoutMs=10000'",
    );
    expect(api.find((e) => e.id === 'cli')?.code).toContain("quirehut-cli mail --api 'http://[::1]:9090'");
    expect(api.find((e) => e.id === 'automation')?.code).toContain('--after-id');

    // Destructive cleanup lives strictly in its own separate helper.
    const cleanup = emailCleanupExamples(p);
    expect(cleanup.some((e) => e.code.includes('/api/messages/clear'))).toBe(true);
    expect(cleanup.some((e) => e.code.includes('clear --yes'))).toBe(true);

    // Disabled API produces clear disabled notice instead of broken URLs.
    const disabledApi = emailApiExamples({ ...p, apiEnabled: false });
    expect(disabledApi[0]?.id).toBe('api-disabled');
    expect(emailCleanupExamples({ ...p, apiEnabled: false })).toHaveLength(0);
  });

  it('preserves footer after a 200 KiB inline image and flags HTML exceeding source cap', () => {
    const bigBase64 = 'A'.repeat(200_000);
    const dataUrl = `data:image/png;base64,${bigBase64}`;
    const footer = 'UNIQUE-FOOTER-MARKER-9988';
    const html = `<html><head><meta http-equiv="refresh" content="0;url=https://evil.test"></head><body><h1>Header</h1><img src="cid:logo@test" alt="Brand logo"><img src="https://tracker.test/pixel.png"><p>${footer}</p><script>alert(1)</script></body></html>`;
    const inline = new Map([['logo@test', dataUrl]]);

    const hidden = emailPreviewResult(html, 'Fallback', { images: false, dark: false, inline });
    expect(hidden.truncated).toBe(false);
    expect(hidden.hiddenImages).toBe(2);
    expect(hidden.html).toContain(footer);
    expect(hidden.html).not.toContain('alert(1)');
    expect(hidden.html).not.toContain('tracker.test');
    expect(hidden.html).not.toContain('evil.test');
    expect(hidden.html).not.toContain(bigBase64);

    const shown = emailPreviewResult(html, 'Fallback', { images: true, dark: true, inline });
    expect(shown.truncated).toBe(false);
    expect(shown.shownImages).toBe(1);
    expect(shown.html).toContain(dataUrl);
    expect(shown.html).toContain('alt="Brand logo"');
    expect(shown.html).toContain(footer);
    expect(shown.html).not.toContain('tracker.test');
    expect(shown.html).not.toContain('evil.test');
    expect(shown.html).toContain("default-src 'none'");
    expect(shown.html).toContain('color-scheme:dark');

    // Oversized HTML source is explicitly flagged as truncated.
    const huge = '<p>x</p>'.repeat(Math.ceil((MAX_EMAIL_HTML_SOURCE + 5000) / 8));
    const cut = emailPreviewResult(huge, '', { images: false, dark: false, inline: new Map() });
    expect(cut.truncated).toBe(true);
    expect(cut.html).toContain('128,000-character preview limit');

    // CSS url(cid:...) and partial ID matches are never expanded.
    const cssAttack = '<div style="background:url(cid:logo@test)"><img src="cid:logo" alt="Partial"></div>';
    const cssRes = emailPreviewResult(cssAttack, '', { images: true, dark: false, inline });
    expect(cssRes.shownImages).toBe(0);
    expect(cssRes.missingCids).toEqual(['logo']);
    expect(cssRes.html).not.toContain(bigBase64);
  });

  it('sanitizes email HTML, blocks images by default and embeds inline cid images only when chosen', () => {
    const html =
      '<h1>Hello</h1><img src="cid:logo" alt="Logo"><img src="https://tracker.test/pixel.png"><script>alert(1)</script>';
    const inline = new Map([['logo', 'data:image/png;base64,AAAA']]);
    const hidden = emailPreviewDocument(html, 'Hello', { images: false, dark: false, inline });
    expect(hidden).toContain('Hello');
    expect(hidden).toContain('image hidden');
    expect(hidden).not.toContain('alert(1)');
    expect(hidden).not.toContain('tracker.test');
    expect(hidden).toContain("default-src 'none'");
    const shown = emailPreviewDocument(html, 'Hello', { images: true, dark: true, inline });
    expect(shown).toContain('data:image/png;base64,AAAA');
    expect(shown).not.toContain('tracker.test');
    expect(shown).toContain('color-scheme:dark');
  });

  it('strips quoted CSS @import and unclosed head blocks and escapes dotenv backticks', () => {
    const css =
      '<head><style>body{display:none}</style><style>@import "https://evil.test/quoted.css"; p{color:red}</style><p>VISIBLE</p>';
    const res = emailPreviewResult(css, '', { images: false, dark: false, inline: new Map() });
    expect(res.html).toContain('VISIBLE');
    expect(res.html).not.toContain('evil.test/quoted.css');
    expect(res.html).not.toContain('display:none');

    const envCode =
      emailConfigExamples(
        { ...project, authRequired: true, smtpUser: 'dev', smtpPassword: 'pw`tick$var\\slash"q' },
        { maskSecrets: false },
      ).find((e) => e.id === 'laravel')?.code ?? '';
    expect(envCode).toContain('MAIL_PASSWORD="pw\\`tick\\$var\\\\slash\\"q"');
  });
});

describe('links in an email', () => {
  const link = (url: string, text = 'Go') => ({ url, text, kind: 'link', note: '' }) as unknown as MailLink;

  const plain = { images: false, dark: false, inline: new Map<string, string>() };

  it('numbers only web and mail links and keeps their addresses out of the frame', () => {
    const html =
      '<a href="https://a.test/?x=1&amp;y=2">One</a><a HREF=mailto:b@a.test>Two</a><a href="javascript:alert(1)">Three</a>' +
      '<a href="file:///etc/hosts">Four</a><a data-qh-link="0" href="https://unknown.test">Five</a><a href="#end">Six</a>';
    const links = [
      link('https://a.test/?x=1&amp;y=2'),
      link('mailto:b@a.test'),
      link('javascript:alert(1)'),
      link('file:///etc/hosts'),
    ];
    const page = new DOMParser().parseFromString(emailPreviewResult(html, '', { ...plain, links }).html, 'text/html');
    const marks = [...page.querySelectorAll('a')].map((a) => [a.dataset.qhLink, a.dataset.qhAnchor, a.getAttribute('href')]);
    expect(marks.map((m) => m[0])).toEqual(['0', '1', undefined, undefined, undefined, undefined]);
    expect(marks[5]![1]).toBe('end');
    expect(page.documentElement.innerHTML).not.toContain('a.test/?x');
    expect(linkAddress('https://a.test/?x=1&amp;y=2')).toBe('https://a.test/?x=1&y=2');
  });

  it('finds addresses in an email that is only text', () => {
    const result = emailPreviewResult('', 'See https://a.test/x. <b>Not bold</b>', {
      ...plain,
      links: [link('https://a.test/x')],
    });
    expect(result.html).toContain('<a data-qh-link="0">https://a.test/x</a>. &lt;b&gt;');
  });
});

describe('email sandbox workspace', () => {
  it('shows independent status, 3-step setup, simulations and storage views', async () => {
    const w = mount(EmailSandboxView);
    await flushPromises();
    expect(w.get('[data-testid="mail-status"]').text()).toContain('Stopped');
    expect(w.get('[data-testid="mail-smtp-status"]').text()).toContain('SMTP: Stopped');
    expect(w.get('[data-testid="mail-api-status"]').text()).toContain('API: Stopped');
    expect(w.text()).toContain('No captured emails yet');
    await w.get('[data-testid="mail-tab-setup"]').trigger('click');
    await flushPromises();
    expect(w.text()).toContain('1. Start local capture');
    expect(w.text()).toContain('2. Copy configuration');
    expect(w.text()).toContain('3. Verify with a synthetic sample');
    expect(w.text()).toContain('Laravel');
    expect(w.text()).toContain('Docker');
    expect(w.text()).toContain('QuireHut CLI');
    await w.get('[data-testid="mail-tab-simulate"]').trigger('click');
    await flushPromises();
    expect(w.text()).toContain('Email failure simulation');
    expect(w.text()).toContain('Disable all simulations');
    await w.get('[data-testid="mail-tab-activity"]').trigger('click');
    await flushPromises();
    expect(w.text()).toContain('Total captured');
    expect(w.text()).toContain('Storage used');
    expect(w.text()).toContain('No captured message is ever forwarded to a real address');
    w.unmount();
  });

  it('hides a lone default project and keeps icon controls named', async () => {
    const all = workspace.projects;
    workspace.projects = [all[0]!];
    try {
      const w = mount(EmailSandboxView);
      await flushPromises();
      expect(w.find('#mail-project').exists()).toBe(false);
      expect(w.find('.mail-top .mail-nav').exists()).toBe(true);
      for (const [id, label] of [
        ['mail-tab-setup', 'Connection setup'],
        ['mail-tab-simulate', 'Failure simulation'],
        ['mail-tab-activity', 'Activity and storage'],
      ]) {
        const tab = w.get(`[data-testid="${id}"]`);
        expect(tab.attributes('aria-label')).toBe(label);
        expect(tab.text().trim()).toBe('');
      }
      expect(w.get('[data-testid="mail-smtp-status"]').text()).toBe('SMTP: Stopped');
      expect(w.get('[data-testid="mail-smtp-status"]').attributes('title')).toBe('SMTP: Stopped');
      w.unmount();
    } finally {
      workspace.projects = all;
    }
  });

  it('shows the project picker when there is more than one project', async () => {
    const w = mount(EmailSandboxView);
    await flushPromises();
    expect(w.find('#mail-project').exists()).toBe(true);
    w.unmount();
  });

  it('keeps message details compact and shows headers on request', async () => {
    inbox.push(message(1));
    const w = mount(EmailSandboxView);
    await flushPromises();
    await w.get('button.mail-row-main').trigger('click');
    await flushPromises();
    expect(w.find('.detail-head .detail-toolbar').exists()).toBe(true);
    expect(w.text()).not.toContain('SMTP Envelope:');
    const toggle = w.get('.show-headers');
    expect(toggle.attributes('aria-expanded')).toBe('false');
    await toggle.trigger('click');
    expect(toggle.attributes('aria-expanded')).toBe('true');
    expect(w.text()).toContain('SMTP Envelope:');
    w.unmount();
  });

  it('names hidden recipients as Bcc and warns about a Bcc header', async () => {
    inbox.push(message(1), { ...message(2), bcc: ['named@example.test'] as never[] });
    hidden = ['hidden@example.test'];
    try {
      const w = mount(EmailSandboxView);
      await flushPromises();
      await w.findAll('button.mail-row-main')[0]!.trigger('click');
      await flushPromises();
      expect(w.get('[data-testid="mail-bcc"]').text()).toContain('hidden@example.test');
      expect(w.find('[data-testid="mail-bcc-header"]').exists()).toBe(false);
      await w.get('[data-testid="mail-detail-tab-headers"]').trigger('click');
      const lines = w.findAll('[data-testid="mail-transaction"] tbody tr').map((l) => l.text());
      expect(lines.filter((l) => l.includes('RCPT TO'))).toHaveLength(2);
      expect(lines.find((l) => l.includes('hidden@example.test'))).toContain('Bcc');
      expect(lines.find((l) => l.includes('user@example.test'))).not.toContain('Bcc');
      hidden = [];
      await w.findAll('button.mail-row-main')[1]!.trigger('click');
      await flushPromises();
      expect(w.find('[data-testid="mail-bcc"]').exists()).toBe(false);
      expect(w.get('[data-testid="mail-bcc-header"]').text()).toContain('Everyone can see this');
      w.unmount();
    } finally {
      hidden = [];
    }
  });

  it('shows attached files below the email itself, without its embedded pictures', async () => {
    inbox.push(message(1));
    files = [
      { index: 0, filename: 'logo.png', contentType: 'image/png', size: 900, contentId: 'logo', inline: true },
      { index: 1, filename: 'invoice.pdf', contentType: 'application/pdf', size: 2048, contentId: '', inline: false },
    ];
    try {
      const w = mount(EmailSandboxView);
      await flushPromises();
      await w.get('button.mail-row-main').trigger('click');
      await flushPromises();
      const shown = w.get('[data-testid="mail-files"]');
      expect(shown.text()).toContain('invoice.pdf');
      expect(shown.text()).not.toContain('logo.png');
      // The email comes first and its files follow.
      const email = w.get('[data-testid="mail-preview-frame"]').element;
      expect(email.compareDocumentPosition(shown.element) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      await shown.get('[aria-label="Preview invoice.pdf"]').trigger('click');
      await flushPromises();
      expect(calls.filter(([name]) => name === 'mailAttachmentPreview')).toEqual([
        ['mailAttachmentPreview', { project: 'default', id: 1, index: 1 }],
      ]);
      await w.get('[data-testid="mail-detail-tab-text"]').trigger('click');
      expect(w.find('[data-testid="mail-files"]').exists()).toBe(true);
      await w.get('[data-testid="mail-detail-tab-raw"]').trigger('click');
      expect(w.find('[data-testid="mail-files"]').exists()).toBe(false);
      w.unmount();
    } finally {
      files = [];
    }
  });

  it('rejects stale inbox responses after switching projects', async () => {
    inbox.push(message(1, 'Stale from A', 'default'));
    secondInbox.push(message(2, 'Fresh from B', 'proj-b'));
    delayNextInboxFor.project = 'default';
    const w = mount(EmailSandboxView);
    await flushPromises();
    // Switch to project B while project A's inbox request is still pending.
    await w.get('#mail-project').setValue('proj-b');
    await flushPromises();
    expect(w.text()).toContain('Fresh from B');
    // Now resolve the stale response from project A.
    delayedResolvers.get('default')?.({
      messages: [...inbox],
      total: 1,
      folders: [],
      tags: [],
      conversations: 1,
    });
    await flushPromises();
    expect(w.text()).toContain('Fresh from B');
    expect(w.text()).not.toContain('Stale from A');
    w.unmount();
  });
});

it('shows boxes only while selecting and keeps selecting, opening and starring separate', async () => {
  inbox.push(message(1), message(2));
  const w = mount(EmailSandboxView);
  await flushPromises();
  const rows = w.findAll('.mail-row');
  const row = rows[1]!;
  // The list is for reading. Stars and removal are in the open email.
  expect(row.find('input').exists()).toBe(false);
  expect(row.findAll('button')).toHaveLength(1);
  const select = w.get('[data-testid="mail-select"]');
  await select.trigger('click');
  expect(select.attributes('aria-pressed')).toBe('true');
  const check = row.get('input');
  await check.trigger('keydown', { key: ' ' });
  await check.setValue(true);
  await flushPromises();
  expect(w.get('.bulk-row').text()).toContain('1 selected');
  expect(calls.some(([name]) => name === 'mailMessage')).toBe(false);
  for (const selector of ['input', 'button.mail-row-main']) {
    expect(row.get(selector).attributes('aria-label')).not.toBe(rows[0]!.get(selector).attributes('aria-label'));
  }
  const open = row.get('button.mail-row-main');
  expect(open.attributes('aria-label')).toContain('Unread');
  await open.trigger('click');
  await flushPromises();
  expect(open.attributes('aria-current')).toBe('true');
  expect(open.attributes('aria-label')).toContain('Read');
  expect(row.find('.starred').exists()).toBe(false);
  await w.get('.detail-actions [aria-label="Star email"]').trigger('click');
  await flushPromises();
  expect(row.find('.starred').exists()).toBe(true);
  expect(calls.filter(([name, args]) => name === 'mailSetFlags' && 'starred' in (args as object))).toEqual([
    ['mailSetFlags', { project: 'default', ids: [2], starred: true }],
  ]);
  // The page reads where the links are. Scripts, forms and pop-ups stay off.
  expect(w.get('[data-testid="mail-preview-frame"]').attributes('sandbox')).toBe('allow-same-origin');
  await w.get('[data-testid="mail-detail-tab-raw"]').trigger('click');
  expect(w.get('.detail-body').text()).toContain('raw message');
  expect(w.get('.message-detail').attributes('tabindex')).toBe('0');
  await w.get('.message-detail .danger').trigger('click');
  await w.get('[role="dialog"] button').trigger('click');
  expect(calls.some(([name]) => name === 'mailDeleteMessages')).toBe(false);
  await w.get('.bulk-row .danger').trigger('click');
  await w.get('[role="dialog"] button').trigger('click');
  expect(calls.some(([name]) => name === 'mailDeleteMessages')).toBe(false);
  await w.get('.bulk-row .danger').trigger('click');
  await w.get('[role="dialog"] .danger').trigger('click');
  await flushPromises();
  expect(calls.filter(([name]) => name === 'mailDeleteMessages')).toEqual([
    ['mailDeleteMessages', { project: 'default', ids: [2] }],
  ]);
  await select.trigger('click');
  expect(w.find('.mail-row input').exists()).toBe(false);
  w.unmount();
});
