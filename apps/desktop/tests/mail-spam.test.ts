import { mount } from '@vue/test-utils';
import { beforeAll, describe, expect, it } from 'vitest';
import MailSpam from '@/components/MailSpam.vue';
import { ADVICE, advice, points, spamLevel } from '@/lib/spam';
import { checker, type RuleSet } from '@/lib/spam/engine';
import rules from '@/lib/spam/rules.json';

const set = rules as unknown as RuleSet;
const check = checker(set);
const mail = (headers: string[], body: string) => [...headers, 'MIME-Version: 1.0', '', body].join('\r\n');
const good = [
  'From: Harbour Shop <orders@shop.example>',
  'To: Sam <sam@example.test>',
  'Subject: Your order has shipped',
  `Date: ${new Date().toUTCString().replace('GMT', '+0000')}`,
  'Message-ID: <a1b2c3@shop.example>',
];
const names = (source: string, sender?: string) => check(source, sender).hits.map((h) => h.name);
const words = 'Your parcel left our shop this morning and should reach you within three days. '.repeat(4);

describe('spam analysis', () => {
  // The first email prepares every rule, which takes longer on a busy computer.
  beforeAll(() => void check(mail(good, words)), 60_000);

  it('finds_little_in_an_ordinary_email', () => {
    const report = check(mail([...good, 'Content-Type: text/plain; charset=utf-8'], words), 'orders@shop.example');
    expect(report.score).toBeLessThan(1);
    expect(report.checked).toBeGreaterThan(500);
  });

  it('calls_the_standard_test_text_spam', () => {
    const text = 'XJS*C4JDBQADN1.NSBN3*2IDNEN*GTUBE-STANDARD-ANTI-UBE-TEST-EMAIL*C.34X';
    const report = check(mail([...good, 'Content-Type: text/plain'], text));
    expect(report.hits[0]?.name).toBe('GTUBE');
    expect(spamLevel(report.score)).toBe('spam');
  });

  it('notices_missing_headers_and_a_missing_text_version', () => {
    const found = names(mail(['From: a@shop.example', 'Content-Type: text/html'], `<html><body><p>${words}</p></body></html>`));
    expect(found).toEqual(expect.arrayContaining(['MISSING_DATE', 'MISSING_MID', 'MISSING_HEADERS', 'MIME_HTML_ONLY']));
    expect(names(mail([...good, 'Content-Type: text/plain'], words))).not.toContain('MIME_HTML_ONLY');
  });

  it('reads_encoded_text_before_it_looks', () => {
    const text = 'XJS*C4JDBQADN1.NSBN3*2IDNEN*GTUBE-STANDARD-ANTI-UBE-TEST-EMAIL*C.34X';
    const source = mail([...good, 'Content-Type: text/plain', 'Content-Transfer-Encoding: base64'], btoa(text));
    expect(names(source)).toContain('GTUBE');
  });

  it('sees_a_link_that_shows_another_address', () => {
    const html = `<html><body><p>${words}</p><a href="http://example.org/a">https://example.net/login</a></body></html>`;
    expect(names(mail([...good, 'Content-Type: text/html'], html))).toContain('HTTPS_HTTP_MISMATCH');
  });

  it('survives_broken_and_hostile_emails', () => {
    const nested = Array.from({ length: 400 }, (_, i) => `Content-Type: multipart/mixed; boundary=b${i}\r\n\r\n--b${i}\r\n`).join(
      '',
    );
    const sources = ['', '\r\n\r\n', 'no header at all', '\0'.repeat(1000), nested, mail(good, '<a href="'.repeat(20_000))];
    const start = performance.now();
    for (const s of sources) expect(Number.isFinite(check(s).score)).toBe(true);
    expect(performance.now() - start).toBeLessThan(15_000);
  }, 20_000);

  it('gives_advice_only_for_rules_that_exist', () => {
    for (const [re] of ADVICE)
      expect(
        set.rules.some((r) => r.score && re.test(r.name)),
        String(re),
      ).toBe(true);
    expect(advice('MIME_HTML_ONLY')).toMatch(/plain text/);
    expect(advice('SOMETHING_ELSE')).toBe('');
  });

  it('writes_points_with_one_decimal', () => {
    expect([points(2.739), points(-0.001), points(-1.25), points(1000), points(0)]).toEqual([
      '2.7',
      '0.0',
      '−1.3',
      '1000.0',
      '0.0',
    ]);
  });

  it('shows_the_score_every_rule_and_what_is_not_checked', () => {
    const report = check(mail(['From: a@shop.example', 'Content-Type: text/html'], `<p>${words}</p>`));
    const w = mount(MailSpam, { props: { report, state: 'ready' } });
    expect(w.get('[data-testid="mail-spam-score"]').text()).toMatch(/of 5 points/);
    expect(w.text()).toContain('Add a correct Date header.');
    expect(w.text()).toMatch(/Not in the score: blacklists, SPF, DKIM, DMARC/);
    expect(w.findAll('tbody tr')).toHaveLength(report.hits.length);
  });

  it('offers_to_try_again_after_a_failure', async () => {
    const w = mount(MailSpam, { props: { report: null, state: 'failed' } });
    await w.get('[role="alert"] button').trigger('click');
    expect(w.emitted('again')).toHaveLength(1);
  });

  it('has_no_online_blacklist_or_dns_controls', () => {
    const report = check(mail(['From: a@shop.example', 'Content-Type: text/html'], `<p>${words}</p>`));
    const w = mount(MailSpam, { props: { report, state: 'ready' } });
    expect(w.find('[data-testid="mail-check-blacklists"]').exists()).toBe(false);
    expect(w.find('[data-testid="mail-blacklists"]').exists()).toBe(false);
    expect(w.text()).not.toContain('Check blacklists');
  });
});
