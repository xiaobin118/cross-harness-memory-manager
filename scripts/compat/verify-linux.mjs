// Offline native Linux acceptance. See docs/native-linux-recall.md.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {constants, createReadStream} from 'node:fs';
import {access, lstat, mkdir, readdir, readFile, realpath, stat, symlink} from 'node:fs/promises';
import {createRequire} from 'node:module';
import {release} from 'node:os';
import {dirname, isAbsolute, join} from 'node:path';
import {parseArgs} from 'node:util';
import {checkAncestors, checkHost} from './claude.mjs';
import {isolated, run} from './common.mjs';

const versions = {dsh:'0.1.0-rc.8', claude:'2.1.220', codex:'0.153.4'};
// Same signed linux-x64 release as linux-claude.sh.
const claudeHash = '674f61f20ff306f3100cf9200e4c36c4b70278b5bef2884549819b942a89c863';

export function checkKernel({platform, arch, release, proc, env}) {
  assert(platform === 'linux' && arch === 'x64' && release && proc.trim());
  assert(!/microsoft|wsl/i.test(release + ' ' + proc));
  assert(!env.WSL_INTEROP && !env.WSL_DISTRO_NAME);
}

// Resolve only. The pinned npm install needs the Linux optional dependencies
// for DSH subprocesses and Cordis profile-relative plugin imports.
export function checkDshRuntime(cli) {
  const loader = createRequire(cli);
  loader.resolve('@koromix/koffi-linux-x64');
  loader.resolve('node-addon-require-builtin-linux-x64-gnu');
}

export function verifyDesktop({expected,unexpected,flaky,skipped}) {
  assert(Number.isSafeInteger(expected) && expected > 0);
  assert(unexpected === 0 && flaky === 0 && skipped === 0);
  return {passed:expected};
}

export function verifyReport(suite, report, platform) {
  assert(report.schema_version === 1 && report.platform === platform && report.arch === 'x64');
  assert(report.synthetic === true && report.provider === 'loopback mock');
  assert.deepEqual(report.rounds.map(r => r.version), [1,2]);
  const {memory_id,source_id} = report.rounds[0].hosts.dsh;
  assert(memory_id && source_id);
  function verifyHosts(hosts, mode, scope, version) {
    for (const [name,expected] of Object.entries(versions)) {
      const host = hosts[name];
      assert(host.version === expected && host.mode === mode && host.first_request_verified === true);
      if (mode === 'automatic') {
        assert(host.body_verified === true && host.session_loaded === true);
        assert(host.harness === 'dsh' && host.scope === scope && host.memory_version === version);
        assert(host.memory_id === memory_id && host.source_id === source_id);
      } else assert.equal(host.session_loaded, 'unknown');
    }
  }
  for (const round of report.rounds) {
    if (suite === 'topic') {
      assert(round.writer.tool === 'memory_write' && round.writer.file_verified === true);
      assert(round.writer.requests === 2 && round.repeat_scan === 'unchanged');
    } else assert.equal(round.write_requests, 2);
    verifyHosts(round.hosts, 'automatic', 'project', round.version);
    const status = suite === 'topic' ? round.load_status : round.transient_load_status;
    assert.equal(status.session_loaded, 'reported');
    assert.equal(status.recorded_sessions, suite === 'topic' ? 3 : 0);
    assert(status.file_published === 'unknown' && status.tool_read === 'unknown');
  }
  for (const mode of ['disabled','unavailable']) verifyHosts(report.controls[mode], mode);
  if (suite === 'topic') {
    assert(report.cross_project === 'isolated' && report.global_v1 === 'approved');
    assert.equal(report.global_v2, 'stale-version');
    verifyHosts(report.global_hosts, 'automatic', 'global', 1);
  } else {
    assert(report.passed === true && report.mnemon === '0.2.12');
    assert(report.stable_ids === true && report.rescan_stable === true);
    assert.equal(report.write_tool, 'mnemon_document_manage');
  }
}

async function executable(path) {
  const file = await realpath(path);
  assert((await stat(file)).isFile());
  await access(file, constants.X_OK);
  return file;
}

async function requireAbsent(path) {
  try { await lstat(path); }
  catch (error) {
    if (error.code === 'ENOENT') return;
    throw error;
  }
  throw Error('managed settings');
}

const desktop = join(import.meta.dirname, '../../desktop');
const playwright = join(desktop, 'node_modules/@playwright/test/cli.js');
let stage = 'arguments';

async function verify() {
  const {positionals,values} = parseArgs({allowPositionals:true, options:{
    check:{type:'boolean'}, desktop:{type:'boolean'},
  }});
  assert.equal(positionals.length, 1);
  stage = 'kernel';
  const kernel = release();
  const proc = process.platform === 'linux' ? await readFile('/proc/sys/kernel/osrelease','utf8') : '';
  checkKernel({platform:process.platform, arch:process.arch, release:kernel, proc, env:process.env});
  stage = 'policy';
  await checkHost();
  await requireAbsent('/etc/claude-code');
  await requireAbsent('/etc/codex');
  process.env.TMPDIR = '/tmp';
  return isolated('linux-recall', async ({dir,project,env}) => {
    checkAncestors(project);
    for (let path = dirname(dir); ; path = dirname(path)) {
      for (const file of ['.claude','.codex','.agents','AGENTS.md','.dsh']) {
        await requireAbsent(join(path,file));
      }
      if (dirname(path) === path) break;
    }
    stage = 'runtime';
    assert.equal(process.versions.node.split('.')[0], '24');
    assert(process.report.getReport().header.glibcVersionRuntime);
    const chm = await executable(positionals[0]);
    const bin = join(dir,'bin');
    await mkdir(bin);
    // Only the pinned clients and the guest runtime are on the probe PATH.
    env.PATH = [bin,dirname(process.execPath),'/usr/bin','/bin'].join(':');
    for (const name of ['claude','codex']) {
      stage = 'CHM_' + name.toUpperCase() + '_CLI';
      assert(isAbsolute(process.env[stage]));
      const cli = await executable(process.env[stage]);
      if (name === 'claude') {
        const digest = createHash('sha256');
        for await (const chunk of createReadStream(cli)) digest.update(chunk);
        assert.equal(digest.digest('hex'), claudeHash);
      }
      await symlink(cli, join(bin,name));
    }
    for (const [key,entry] of Object.entries({
      CHM_DSH_CLI:'', CHM_DSH_PLUGIN:'src/index.js', CHM_DSH_MNEMON:'package.json',
    })) {
      stage = key;
      assert(isAbsolute(process.env[key]));
      env[key] = await realpath(process.env[key]);
      assert((await stat(join(env[key],entry))).isFile());
      if (key !== 'CHM_DSH_PLUGIN') {
        const cli = key === 'CHM_DSH_CLI';
        const file = join(env[key],cli ? '../../package.json' : entry);
        const pkg = JSON.parse(await readFile(file,'utf8'));
        assert.equal(pkg.name, cli ? '@deepseek-ai/dsh' : 'dsh-mnemon');
        assert.equal(pkg.version, cli ? versions.dsh : '0.2.12');
      }
    }
    stage = 'dsh-native-dependencies';
    checkDshRuntime(env.CHM_DSH_CLI);
    if (values.desktop) {
      stage = 'desktop-prerequisites';
      await access(playwright);
      await access(join(desktop,'dist/index.html'));
      const binaries = join(desktop,'src-tauri/binaries');
      const sidecar = 'chm-sidecar-x86_64-unknown-linux-gnu';
      // The Playwright fixture selects the first sidecar. Reject mixed-target directories.
      assert.deepEqual((await readdir(binaries)).filter(f => f.startsWith('chm-sidecar-')), [sidecar]);
      await executable(join(binaries,sidecar));
      await executable(join(desktop,'src-tauri/target/debug/examples/test_bridge'));
      assert(isAbsolute(process.env.PLAYWRIGHT_BROWSERS_PATH));
      assert((await stat(process.env.PLAYWRIGHT_BROWSERS_PATH)).isDirectory());
    }
    const info = {kernel, node:process.version, arch:process.arch};
    if (values.check) return {...info, preflight:true, executed:false};
    async function probe(suite, script, ...args) {
      stage = suite;
      const result = await run(process.execPath,[join(import.meta.dirname,script),chm,...args],
        {cwd:project, env, timeout:30*60_000});
      assert.equal(result.code, 0);
      const report = JSON.parse(result.stdout);
      verifyReport(suite, report, 'linux');
      return report;
    }
    const topic = await probe('topic','recall-loop.mjs');
    const mnemon = await probe('mnemon','recall-dsh-mnemon.mjs','--all-hosts');
    let desktop_bridge;
    if (values.desktop) {
      stage = 'desktop-bridge';
      const result = await run(process.execPath, [playwright, 'test','--reporter=json',
        '--output',join(dir,'playwright-output')], {cwd:desktop,timeout:10*60_000, env:{
          ...env, npm_config_offline:'true', PLAYWRIGHT_BROWSERS_PATH:process.env.PLAYWRIGHT_BROWSERS_PATH,
        }});
      assert.equal(result.code, 0);
      desktop_bridge = verifyDesktop(JSON.parse(result.stdout).stats);
    }
    return {...info, topic, mnemon, desktop_bridge, passed:true};
  });
}

if (import.meta.main) try {
  console.log(JSON.stringify(await verify(),null,2));
} catch {
  // Do not surface arbitrary child output, harness paths or task text.
  console.log(JSON.stringify({passed:false,stage}));
  process.exitCode = 1;
}
