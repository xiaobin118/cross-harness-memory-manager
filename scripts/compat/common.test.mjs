import test from 'node:test';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import {isolated, modelServer, run} from './common.mjs';

test('sessions inherit no ambient credentials or harness configuration', async () => {
  let path;
  process.env.CHM_TEST_CANARY = 'must-not-inherit';
  try {
    await isolated('test', async ({dir, project, home, env}) => {
      path = dir;
      assert.notEqual(home, process.env.HOME);
      assert.equal(env.USERPROFILE, home);
      for (const key of ['CODEX_HOME','CLAUDE_CONFIG_DIR','DSH_HOME','TEMP','APPDATA','XDG_CONFIG_HOME']) {
        assert.ok(env[key].startsWith(dir));
        assert.ok(existsSync(env[key]));
      }
      const result = await run(process.execPath, ['-e', 'console.log(process.env.CHM_TEST_CANARY || "clean")'],{env,cwd:project});
      assert.equal(result.stdout.trim(), 'clean');
      assert.equal(result.code, 0);
      await assert.rejects(run(process.execPath, ['-e', 'process.stdout.write("x".repeat(5*1024*1024))'],
        {env,cwd:project}), /output limit/);
      await assert.rejects(run(process.execPath, ['-e', 'setInterval(()=>{},5000)'],{env,cwd:project,timeout:80}), /timeout/);
    });
    assert.equal(existsSync(path), false);
  } finally { delete process.env.CHM_TEST_CANARY; }
});

test('fresh directories are removed on failure and invalid names are refused', async () => {
  let dir;
  await assert.rejects(isolated('test', async data => {
    dir=data.dir;
    throw Error('expected');
  }),/expected/);
  assert.ok(dir && !existsSync(dir));
  await assert.rejects(isolated('../bad', () => {}));
});

test('a descendant holding a launcher pipe cannot extend the deadline', async () => {
  await isolated('deadline', async ({project,env}) => {
    // Finite lifetime even on failure. No files, subprocess tools or network.
    const launcher = `require('node:child_process').spawn(process.execPath,
      ['-e','setTimeout(()=>{},3200)'],{stdio:'inherit',windowsHide:true}).unref();
      setTimeout(()=>{},3500)`;
    const start = Date.now();
    await assert.rejects(run(process.execPath, ['-e', launcher],
      {env,cwd:project,timeout:900}), /probe timeout/);
    assert.ok(Date.now() - start < 2700);
  });
});

test('loopback server delivers synthetic data and closes on completion', async () => {
  let url;
  await modelServer((req,res,body) => res.end(body), async base => {
    url = base;
    assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
    const result = await fetch(base, {method:'POST',body:'synthetic'});
    assert.equal(await result.text(),'synthetic');
  });
  await assert.rejects(fetch(url));
});

test('a failed request invalidates the probe even if the client ignores it', async () => {
  await assert.rejects(modelServer(() => { throw Error('invalid'); }, async base => {
    const result = await fetch(base);
    assert.equal(result.status, 500);
  }), /probe request failed/);
});
