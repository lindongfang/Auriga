import assert from 'node:assert/strict';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';

import {
  findDuplicateIssue,
  formatIssueTitle,
  isSafeCleanupDir,
  parseCliArgs,
  renderIssueBody,
  resolveCloudinaryConfig,
  resolveSafeScreenshotPath,
  selectIssues,
  signCloudinaryParams,
} from './publish-issues.mjs';

test('signCloudinaryParams 按字典序拼接参数并生成正确 SHA-1 签名', () => {
  const secret = 'test_secret_xyz';
  const params = {
    timestamp: 1700000000,
    folder: 'auriga-ui-qa/20261208-2250',
    public_id: 'BUG-01-s3-at',
    ignoredEmpty: '',
    ignoredNull: null,
  };
  const expected = crypto
    .createHash('sha1')
    .update(
      `folder=auriga-ui-qa/20261208-2250&public_id=BUG-01-s3-at&timestamp=1700000000${secret}`,
      'utf8',
    )
    .digest('hex');

  assert.equal(signCloudinaryParams(params, secret), expected);
});

test('resolveCloudinaryConfig 支持独立变量与 CLOUDINARY_URL 回退解析且报错不泄露密钥', () => {
  const direct = resolveCloudinaryConfig({
    CLOUDINARY_CLOUD_NAME: 'demo-cloud',
    CLOUDINARY_API_KEY: 'demo-key',
    CLOUDINARY_API_SECRET: 'demo-secret',
  });
  assert.deepEqual(direct, {
    cloudName: 'demo-cloud',
    apiKey: 'demo-key',
    apiSecret: 'demo-secret',
  });

  const fromUrl = resolveCloudinaryConfig({
    CLOUDINARY_URL: 'cloudinary://k123:s456@mycloud',
  });
  assert.deepEqual(fromUrl, {
    cloudName: 'mycloud',
    apiKey: 'k123',
    apiSecret: 's456',
  });

  assert.throws(
    () =>
      resolveCloudinaryConfig({
        CLOUDINARY_URL: 'http://bad-secret-value@invalid',
      }),
    err => !String(err.message).includes('bad-secret-value'),
  );

  assert.throws(
    () =>
      resolveCloudinaryConfig({
        CLOUDINARY_CLOUD_NAME: 'only-name',
      }),
    /CLOUDINARY_API_KEY.*CLOUDINARY_API_SECRET/,
  );
});

test('formatIssueTitle 自动规范前缀且不重复拼接', () => {
  assert.equal(
    formatIssueTitle({ id: 'BUG-01', scenario: 'S3', severity: 'p1', title: '窄屏浮层遮挡' }),
    '[UI-QA][S3][P1] 窄屏浮层遮挡',
  );
  assert.equal(
    formatIssueTitle({
      id: 'BUG-02',
      scenario: 'S4',
      severity: 'P0',
      title: '[UI-QA][S4][P0] 审批门禁可绕过',
    }),
    '[UI-QA][S4][P0] 审批门禁可绕过',
  );
});

test('resolveSafeScreenshotPath 拦截路径穿越与非法扩展名', () => {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'auriga-qa-shot-test-'));
  try {
    const validPng = path.join(tmpDir, 's3-at.png');
    fs.writeFileSync(validPng, Buffer.from([0x89, 0x50, 0x4e, 0x47]));

    assert.equal(resolveSafeScreenshotPath(tmpDir, './s3-at.png', true), validPng);

    assert.throws(
      () => resolveSafeScreenshotPath(tmpDir, '../outside.png', false),
      /路径越界/,
    );
    assert.throws(
      () => resolveSafeScreenshotPath(tmpDir, 'notes.txt', false),
      /不支持的截图扩展名/,
    );
    assert.throws(
      () => resolveSafeScreenshotPath(tmpDir, 'missing.png', true),
      /不存在/,
    );
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test('selectIssues 强制要求 --ids 或 --all 并按严重度过滤', () => {
  const list = [
    { id: 'BUG-01', severity: 'P0', title: '崩溃' },
    { id: 'BUG-02', severity: 'p1', title: '错位' },
    { id: 'BUG-03', severity: 'P2', title: '间距' },
  ];

  assert.throws(() => selectIssues(list, {}), /--ids.*--all/);
  assert.throws(() => selectIssues(list, { ids: ['BUG-99'] }), /BUG-99/);

  const pickedIds = selectIssues(list, { ids: ['BUG-02', 'BUG-03'], minSeverity: 'P1' });
  assert.deepEqual(
    pickedIds.map(i => i.id),
    ['BUG-02'],
  );

  const pickedAll = selectIssues(list, { all: true, minSeverity: 'P1' });
  assert.deepEqual(
    pickedAll.map(i => i.id),
    ['BUG-01', 'BUG-02'],
  );
});

test('renderIssueBody 与 findDuplicateIssue 正确生成结构并识别重复标题', () => {
  const body = renderIssueBody(
    {
      id: 'BUG-01',
      severity: 'P1',
      scenario: 'S3',
      viewport: '390x600',
      steps: ['打开只读预览 · 项目概览', '输入合成草稿并按 Enter'],
      actual: '只读预览拒绝后清空了草稿',
      expected: '显示拒绝提示，保留原草稿',
      consoleEvidence: 'TypeError: x is undefined',
      suspectedModule: 'clients/apps/desktop/vue/features/conversation/composer/ComposerDock.vue',
      e2eTarget: 'clients/tests/e2e/vue-preview.spec.ts',
      e2eAssertion: '断言拒绝后消息正文仍为合成草稿',
    },
    { runId: '20261208-2250', targetUrl: 'http://127.0.0.1:5175/', baseCommit: 'abc1234' },
    [{ relPath: 's3.png', secureUrl: 'https://res.cloudinary.com/demo/image/upload/v1/s3.png' }],
  );

  assert.match(body, /!\[s3\.png\]\(https:\/\/res\.cloudinary\.com\/demo\/image\/upload\/v1\/s3\.png\)/);
  assert.match(body, /1\. 打开只读预览 · 项目概览/);
  assert.ok(body.includes('`http://127.0.0.1:5175/`'));
  assert.ok(body.includes('`clients/apps/desktop/vue/features/conversation/composer/ComposerDock.vue`'));
  assert.ok(body.includes('`clients/tests/e2e/vue-preview.spec.ts`'));
  assert.match(body, /Fixes #<本Issue编号>/);

  const dup = findDuplicateIssue(' [UI-QA][S3][P1] 草稿丢失 ', [
    { number: 42, title: '[ui-qa][s3][p1] 草稿丢失', url: 'https://github.com/x/y/issues/42' },
  ]);
  assert.equal(dup?.number, 42);
  assert.equal(findDuplicateIssue('[UI-QA][S3][P1] 新问题', []), null);
});

test('renderIssueBody 缺省指向只读预览，保留批次及单项实测入口', () => {
  const issue = { id: 'BUG-02', severity: 'P1', scenario: 'S7' };
  const preview = renderIssueBody(issue, {}, []);
  assert.ok(preview.includes('`http://127.0.0.1:5175/`'));
  assert.ok(preview.includes('`clients/tests/e2e/vue-*.spec.ts`'));

  const batch = { targetUrl: 'http://127.0.0.1:4176/' };
  assert.ok(renderIssueBody(issue, batch, []).includes('`http://127.0.0.1:4176/`'));
  const controlled = renderIssueBody(
    { ...issue, targetUrl: 'http://127.0.0.1:4175/', e2eTarget: 'clients/tests/e2e/vue-commands.spec.ts' },
    batch,
    [],
  );
  assert.ok(controlled.includes('`http://127.0.0.1:4175/`'));
  assert.ok(controlled.includes('`clients/tests/e2e/vue-commands.spec.ts`'));
  assert.ok(!controlled.includes(batch.targetUrl));
});

test('isSafeCleanupDir 仅放行 artifacts 下的子目录', () => {
  const repoRoot = path.resolve('/repo-root');
  const artifactsRoot = path.join(repoRoot, 'testing', 'ai-qa', 'artifacts');

  assert.equal(isSafeCleanupDir(path.join(artifactsRoot, '20261208-2250'), repoRoot), true);
  assert.equal(isSafeCleanupDir(artifactsRoot, repoRoot), false);
  assert.equal(isSafeCleanupDir(repoRoot, repoRoot), false);
  assert.equal(isSafeCleanupDir(path.join(repoRoot, 'testing', 'ai-qa', 'scenarios'), repoRoot), false);
});

test('parseCliArgs 解析基本参数组合', () => {
  const parsed = parseCliArgs([
    'testing/ai-qa/artifacts/20261208-2250',
    '--ids',
    'BUG-01, BUG-02',
    '--min-severity',
    'p1',
    '--dry-run',
    '--cleanup',
  ]);
  assert.equal(parsed.runDir, 'testing/ai-qa/artifacts/20261208-2250');
  assert.deepEqual(parsed.ids, ['BUG-01', 'BUG-02']);
  assert.equal(parsed.minSeverity, 'P1');
  assert.equal(parsed.dryRun, true);
  assert.equal(parsed.cleanup, true);
});
