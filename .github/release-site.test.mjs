import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { repo, owner } from './owner-merge.mjs';
import { files } from './verify-release.mjs';
import { checkManifest, metadataRevision } from './release-site.mjs';

const version = '1.2.3';
const sha = 'a'.repeat(40);
const merged = 'b'.repeat(40);
const checksum = 'SHA256SUMS.txt';
const digest = (value) => createHash('sha256').update(value).digest('hex');

test('only the protected metadata job receives the owner credential', () => {
  const workflow = readFileSync('.github/workflows/prepare-release.yml', 'utf8');
  const website = workflow.split('\n  website:\n')[1].split('\n  report:\n')[0];
  assert.match(website, /^    environment: release-metadata$/m);
  assert.match(website, /^          GH_TOKEN: \$\{\{ secrets\.RELEASE_PR_TOKEN \}\}$/m);
  assert.equal(workflow.split('secrets.RELEASE_PR_TOKEN').length, 2);
});

test('the metadata update rejects an installer changed after verification even if the manifest itself is unchanged', () => {
  const expected = files
    .filter((name) => name !== checksum)
    .sort()
    .map((name) => digest(name) + '  ' + name + '\n')
    .join('');
  const manifest = digest(expected);
  const release = {
    draft: false,
    prerelease: false,
    target_commitish: sha,
    name: 'QuireHut ' + version,
    tag_name: 'v' + version,
    body: 'notes',
    assets: files
      .map((name, i) => ({
        name,
        id: i + 1,
        state: 'uploaded',
        size: 50,
        digest: 'sha256:' + (name === checksum ? manifest : digest(name)),
        browser_download_url: 'https://github.com/' + repo + '/releases/download/v' + version + '/' + name,
      }))
      .reverse(),
  };
  const verify = () => checkManifest(release, version, sha, manifest, 'notes');
  verify();
  release.assets.find((asset) => asset.name.endsWith('.dmg')).digest = 'sha256:' + digest('replacement');
  assert.throws(verify, /assets changed/);
  release.assets.pop();
  assert.throws(verify);
});

function state() {
  const data = { 'README.md': 'readme', 'docs/.vitepress/release-assets.json': 'index' };
  const responses = {
    'commits/main': {
      sha: merged,
      parents: [{ sha }],
      files: Object.keys(data).map((filename) => ({ status: 'modified', filename })),
    },
    ['commits/' + merged + '/pulls']: [
      {
        user: { login: owner, type: 'User' },
        head: { ref: 'work/downloads-v' + version, repo: { full_name: repo } },
        base: { ref: 'main', repo: { full_name: repo } },
        merged_at: '2026-01-01T00:00:00Z',
        merge_commit_sha: merged,
      },
    ],
  };
  for (const [file, text] of Object.entries(data)) {
    responses['contents/' + file + '?ref=' + merged] = {
      type: 'file',
      encoding: 'base64',
      content: Buffer.from(text).toString('base64'),
    };
  }
  const options = { sha, version, data, report: () => {} };
  const get = (path, body) => {
    assert.equal(body, undefined);
    assert(Object.hasOwn(responses, path), path);
    return responses[path];
  };
  return { responses, run: (update) => metadataRevision(options, get, update ?? (() => assert.fail('Unexpected write'))) };
}

test('the first update and a read-only retry verify both files on the deployed commit', async () => {
  const first = state();
  first.responses['commits/main'].sha = sha;
  assert.equal(
    await first.run((main, ref) => {
      assert.equal(main.sha, sha);
      assert.equal(ref, 'work/downloads-v' + version);
      main.sha = merged;
      return merged;
    }),
    merged,
  );
  assert.equal(await state().run(), merged);
});

test('a retry rejects unrelated commits, ambiguous PRs and altered metadata without writing', async () => {
  for (const change of [
    (main) => (main.parents[0].sha = merged),
    (main) => main.files.push({ filename: 'other', status: 'modified' }),
    (_, prs) => (prs[0].user.login = 'other'),
    (_, prs) => (prs[0].head.ref = 'work/other'),
    (_, prs) => (prs[0].head.repo.full_name = 'someone/QuireHut'),
    (_, prs) => (prs[0].merge_commit_sha = sha),
    (_, prs) => prs.push(prs[0]),
    (_, __, responses) => (responses['contents/README.md?ref=' + merged].content = ''),
    (_, __, responses) => (responses['contents/docs/.vitepress/release-assets.json?ref=' + merged].content = ''),
  ]) {
    const { responses, run } = state();
    change(responses['commits/main'], responses['commits/' + merged + '/pulls'], responses);
    let writes = 0;
    await assert.rejects(run(() => writes++));
    assert.equal(writes, 0);
  }
});
