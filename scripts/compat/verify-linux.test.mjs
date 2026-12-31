import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {fileURLToPath} from 'node:url';
import {isolated} from './common.mjs';
import {checkDshRuntime, checkKernel, verifyDesktop, verifyReport} from './verify-linux.mjs';

test('preflight checks Linux native DSH dependencies without loading plugin code', async () => {
  await isolated('dsh-runtime', async ({project}) => {
    const cli = join(project, 'node_modules/@deepseek-ai/dsh/lib/bin.js');
    const mods = join(project, 'node_modules');
    for (const pkg of ['@koromix/koffi-linux-x64','node-addon-require-builtin-linux-x64-gnu']) {
      assert.throws(() => checkDshRuntime(cli));
      await mkdir(join(mods,pkg), {recursive:true});
      await writeFile(join(mods,pkg,'index.js'), 'throw Error("should not execute")');
    }
    checkDshRuntime(cli);
  });
});

test('the WSL single-host run cannot qualify as Linux three-host evidence', async () => {
  const report = JSON.parse(await readFile(new URL('../../docs/recall-mnemon-wsl.json', import.meta.url)));
  assert.equal(report.passed, true);
  assert.throws(() => verifyReport('mnemon', report, 'linux'));
});

test('only standalone Linux x64 kernels with readable release information qualify', () => {
  const linux = {platform:'linux', arch:'x64', release:'6.8.0', proc:'6.8.0', env:{}};
  checkKernel(linux);
  for (const change of [
    {platform:'win32'}, {arch:'arm64'}, {proc:''}, {release:'6.1.0-Microsoft'},
    {proc:'5.15.0-WSL2'}, {env:{WSL_DISTRO_NAME:'Ubuntu'}}, {env:{WSL_INTEROP:'/run/WSL'}},
  ]) assert.throws(() => checkKernel({...linux,...change}));
});

test('refuse WSL before resolving any executable or reading harness settings', () => {
  const runner = fileURLToPath(new URL('verify-linux.mjs', import.meta.url));
  const result = spawnSync(process.execPath, [runner,'--check','missing-chm'], {
    env:{WSL_DISTRO_NAME:'test', CHM_DSH_CLI:'private-path'}, encoding:'utf8',
  });
  assert.equal(result.status, 1);
  assert.deepEqual(JSON.parse(result.stdout), {passed:false, stage:'kernel'});
  assert.equal(result.stderr, '');
});

test('desktop acceptance requires clean Playwright results with at least one passing test', () => {
  const clean = {expected:2,unexpected:0,flaky:0,skipped:0};
  assert.deepEqual(verifyDesktop(clean), {passed:2});
  for (const change of [{expected:0},{expected:'2'},{unexpected:1},{flaky:1},{skipped:1}]) {
    assert.throws(() => verifyDesktop({...clean,...change}));
  }
});

for (const [suite, filename] of [
  ['topic','shared-recall-windows.json'], ['mnemon','recall-mnemon-windows.json'],
]) {
  test(suite + ' requires complete three-host reports and both controls', async () => {
    // Parse archived Windows fixtures as Windows, never relabel them as Linux evidence.
    const report = JSON.parse(await readFile(new URL('../../docs/' + filename, import.meta.url)));
    assert.throws(() => verifyReport(suite, report, 'linux'));
    verifyReport(suite, report, 'win32');
    for (const change of [
      r => r.rounds.pop(),
      r => delete r.rounds[0].hosts.claude,
      r => { r.rounds[1].hosts.codex.body_verified = false; },
      r => { r.rounds[0].hosts.dsh.scope = 'global'; },
      r => { r.rounds[0].hosts.codex.source_id = 'wrong'; },
      r => { r.rounds[0].hosts.claude.version = '0.0.0'; },
      suite === 'topic' ? r => delete r.rounds[1].writer : r => delete r.rounds[0].write_requests,
      suite === 'topic' ? r => delete r.cross_project : r => delete r.stable_ids,
      r => { r.controls.disabled.claude.session_loaded = true; },
      r => delete r.controls.unavailable.dsh,
      suite === 'topic' ? r => delete r.global_hosts.codex : r => { r.passed = false; },
    ]) {
      const copy = structuredClone(report);
      change(copy);
      assert.throws(() => verifyReport(suite, copy, 'win32'));
    }
  });
}
