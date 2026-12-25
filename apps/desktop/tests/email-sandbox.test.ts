import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import EmailSandboxView from '@/views/EmailSandboxView.vue';
import { DEV_TOOLS, searchDevTools } from '@/lib/devtools';
import { emailApiExamples, emailConfigExamples, emailPreviewDocument } from '@/lib/emailSandbox';
import type { MailProject } from '@/bindings/MailProject';

const calls = vi.hoisted(() => [] as [string, any][]);
const message = (id: number) => ({
  id,
  subject: 'Invoice',
  fromAddress: 'billing@example.test',
  read: false,
  starred: false,
  receivedAt: '2026-01-03T00:00:00Z',
  to: [],
  cc: [],
  bcc: [],
  replyTo: [],
  tags: [],
  envelopeTo: [],
  size: 28,
});
const inbox: ReturnType<typeof message>[] = [];
const project: MailProject = {
  id: 'default',
  name: 'Default Project',
  color: '#0d5c36',
  smtpHost: '127.0.0.1',
  smtpPort: 1025,
  apiHost: '127.0.0.1',
  apiPort: 8025,
  authRequired: false,
  smtpUser: 'dev',
  smtpPassword: 'random-local-password',
  autoStart: false,
  retentionDays: 0,
  maxMessages: 0,
  notifications: false,
  routingRules: [],
  simulations: [],
};
const workspace = {
  projects: [
    {
      project,
      status: {
        projectId: 'default',
        smtpRunning: false,
        apiRunning: false,
        smtpAddress: '127.0.0.1:1025',
        apiAddress: 'http://127.0.0.1:8025',
        smtpError: null,
        apiError: null,
        suggestions: [],
      },
      stats: {
        totalMessages: 0,
        todayMessages: 0,
        unread: 0,
        duplicates: 0,
        acceptedAttempts: 0,
        rejectedAttempts: 0,
        storageBytes: 4096,
        messageBytes: 0,
        attachmentBytes: 0,
        processingErrors: 0,
      },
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
    if (name === 'mailInbox')
      return Promise.resolve({ messages: [...inbox], total: inbox.length, folders: [], tags: [], conversations: 0 });
    if (name === 'mailSetFlags') inbox[args.ids[0] - 1]!.starred = args.starred;
    if (name === 'mailMessage') {
      const row = inbox[args.id - 1]!;
      row.read = args.markRead;
      return Promise.resolve({
        message: row,
        attachments: [],
        links: [],
        validation: [],
        html: '<b>hello</b>',
        text: 'hello',
        raw: 'raw message',
      });
    }
    if (name === 'mailAttempts') return Promise.resolve([]);
    if (name === 'mailStartProject') return Promise.resolve(workspace.projects[0]!.status);
    if (name === 'mailTestConnection') return Promise.resolve({ ok: true, message: 'Connected', steps: ['220 ready'] });
    return Promise.resolve(null);
  },
}));

afterEach(() => {
  inbox.length = 0;
  calls.length = 0;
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

  it('generates copyable configuration examples from the current project settings', () => {
    const p = { ...project, smtpPort: 2525, authRequired: true, smtpUser: 'app', smtpPassword: 'secret', apiPort: 9090 };
    const examples = emailConfigExamples(p);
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
    expect(examples.find((e) => e.id === 'laravel')?.code).toContain('MAIL_USERNAME=app');
    expect(examples.find((e) => e.id === 'node')?.code).toContain("pass: 'secret'");
    expect(examples.find((e) => e.id === 'docker')?.code).toContain('host.docker.internal');
    const plain = emailConfigExamples(project).find((e) => e.id === 'laravel')?.code ?? '';
    expect(plain).toContain('MAIL_PORT=1025');
    expect(plain).toContain('MAIL_USERNAME=dev');
    expect(plain).toContain('MAIL_PASSWORD=random-local-password');
    expect(plain).toContain('MAIL_ENCRYPTION=null');
    expect(plain).not.toContain('MAIL_USERNAME=null');
    expect(plain).not.toContain('MAIL_PASSWORD=null');
    const api = emailApiExamples(p);
    expect(api.find((e) => e.id === 'curl')?.code).toContain('http://127.0.0.1:9090/api/messages/wait');
    expect(api.find((e) => e.id === 'cli')?.code).toContain('quirehut-cli mail --api http://127.0.0.1:9090');
  });

  it('sanitizes email HTML, blocks images by default and embeds inline cid images only when chosen', () => {
    const html =
      '<h1>Hello</h1><img src="cid:logo" alt="Logo"><img src="https://tracker.test/pixel.png"><script>alert(1)</script>';
    const inline = new Map([['logo', 'data:image/png;base64,AAAA']]);
    const hidden = emailPreviewDocument(html, 'Hello', { images: false, dark: false, inline });
    expect(hidden).toContain('Hello');
    expect(hidden).toContain('Image hidden');
    expect(hidden).not.toContain('alert(1)');
    expect(hidden).not.toContain('tracker.test');
    expect(hidden).toContain("default-src 'none'");
    const shown = emailPreviewDocument(html, 'Hello', { images: true, dark: true, inline });
    expect(shown).toContain('data:image/png;base64,AAAA');
    expect(shown).not.toContain('tracker.test');
    expect(shown).toContain('color-scheme:dark');
  });
});

describe('email sandbox workspace', () => {
  it('shows direct section navigation, setup examples and diagnostics', async () => {
    const w = mount(EmailSandboxView);
    await flushPromises();
    expect(w.get('[data-testid="mail-status"]').text()).toContain('Stopped');
    expect(w.text()).toContain('No captured emails yet');
    await w.get('[data-testid="mail-tab-setup"]').trigger('click');
    await flushPromises();
    expect(w.text()).toContain('Connect your application');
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
});

it('keeps selection, starring and opening separate for identical subjects', async () => {
  inbox.push(message(1), message(2));
  const w = mount(EmailSandboxView);
  await flushPromises();
  const rows = w.findAll('.mail-row');
  const row = rows[1]!;
  const check = row.get('input');
  await check.trigger('keydown', { key: ' ' });
  await check.setValue(true);
  await flushPromises();
  expect(w.get('.bulk-row').text()).toContain('1 selected');
  expect(calls.some(([name]) => name === 'mailMessage')).toBe(false);
  for (const selector of ['input', '.star-btn', 'button.mail-row-main']) {
    expect(row.get(selector).attributes('aria-label')).not.toBe(rows[0]!.get(selector).attributes('aria-label'));
  }
  const star = row.get('.star-btn');
  await star.trigger('keydown', { key: 'Enter' });
  await star.trigger('click');
  await flushPromises();
  expect(star.attributes('aria-pressed')).toBe('true');
  expect(calls.filter(([name]) => name === 'mailSetFlags')).toEqual([
    ['mailSetFlags', { project: 'default', ids: [2], starred: true }],
  ]);
  expect(calls.some(([name]) => name === 'mailMessage')).toBe(false);
  const open = row.get('button.mail-row-main');
  expect(open.attributes('aria-label')).toContain('Unread');
  await open.trigger('click');
  await flushPromises();
  expect(open.attributes('aria-current')).toBe('true');
  expect(open.attributes('aria-label')).toContain('Read');
  expect(w.get('[data-testid="mail-preview-frame"]').attributes('sandbox')).toBe('');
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
  w.unmount();
});
