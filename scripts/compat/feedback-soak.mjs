// Node 24. Two long-lived, independently authorized senders in one temporary project.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {generateKeyPairSync, randomUUID, sign} from 'node:crypto';
import {mkdir, readFile, stat, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {parseArgs} from 'node:util';
import {isolated, run} from './common.mjs';

let stage = 'usage';
const windows = process.platform === 'win32';

function options() {
  const {positionals, values} = parseArgs({allowPositionals:true, options:{
    seconds:{type:'string', default:'300'}, rounds:{type:'string', default:'2048'},
  }});
  assert(windows || process.platform === 'linux');
  assert.equal(positionals.length, 1);
  const seconds = Number(values.seconds);
  const rounds = Number(values.rounds);
  assert(/^\d+$/.test(values.seconds) && seconds <= 3600);
  assert(/^\d+$/.test(values.rounds) && rounds >= 2 && rounds <= 2048);
  return {exe:resolve(positionals[0]), seconds, rounds};
}

async function memoryBytes(pids, opts) {
  assert(pids.every(pid => Number.isSafeInteger(pid) && pid > 0));
  if (windows) {
    // Preserve sender order, query only our children, and never include PIDs in the report.
    const command = '$ErrorActionPreference="Stop"; foreach ($id in @(' +
      pids.join(',') + ')) { (Get-Process -Id $id).WorkingSet64 }';
    const shell = join(opts.env.SystemRoot, 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
    const {code, stdout} = await run(shell,
      ['-NoProfile','-NonInteractive','-Command',command], {...opts, timeout:10000});
    assert.equal(code, 0);
    return stdout.trim().split(/\s+/).map(Number);
  }
  return Promise.all(pids.map(async pid => {
    const status = await readFile('/proc/' + pid + '/status', 'utf8');
    return Number(status.match(/^VmRSS:\s+(\d+) kB$/m)?.[1]) * 1024;
  }));
}

async function storage(db) {
  const dbBytes = (await stat(db)).size;
  assert(dbBytes > 0);
  let walBytes = 0;
  try { walBytes = (await stat(db + '-wal')).size; }
  catch (err) { if (err.code !== 'ENOENT') throw err; }
  return {dbBytes, walBytes};
}

async function grant(cli, root, observation) {
  const {publicKey, privateKey} = generateKeyPairSync('ed25519');
  const key = Buffer.from(publicKey.export({format:'jwk'}).x, 'base64url').toString('hex');
  const {agent:{agent_id, last_seq}} = await cli('agent','grant','--root',root,'--public-key',key);
  assert.equal(last_seq, 0);
  function frame(sequence) {
    const report = {schema_version:1, producer:'external', session_id:randomUUID(),
      observations:[observation]};
    const payload = JSON.stringify({schema_version:1, project:'soak', agent_id, sequence, report});
    const signature = sign(null, Buffer.from('chm-evidence-v1\n' + payload), privateKey).toString('hex');
    return JSON.stringify({payload, signature}) + '\n';
  }
  return {agent_id, frame};
}

async function serve(exe, args, opts, work) {
  const child = spawn(exe, args, {...opts, windowsHide:true, stdio:['pipe','pipe','ignore']});
  const closed = new Promise(resolve => child.once('close', code => resolve(code)));
  const output = child.stdout[Symbol.asyncIterator]();
  let failed = false;
  function stop() {
    if (failed) return;
    failed = true;
    child.kill('SIGKILL');
    child.stdin.destroy();
    child.stdout.destroy();
  }
  child.on('error', stop);
  child.stdin.on('error', stop);
  child.stdout.on('error', stop);

  async function send(frame, inserted) {
    const timer = setTimeout(stop, 30000);
    try {
      await new Promise((resolve, reject) =>
        child.stdin.write(frame, err => err ? reject(err) : resolve()));
      let line = '';
      while (!line.endsWith('\n')) {
        const {done, value} = await output.next();
        assert(!done);
        line += value;
        assert(line.length <= 1024);
      }
      assert.equal(line.indexOf('\n'), line.length - 1);
      const reply = JSON.parse(line);
      assert.equal(reply.schema_version, 1);
      assert.equal(reply.receipt.inserted, inserted);
      assert.match(reply.receipt.session_ref, /^[0-9a-f]{64}$/);
      return reply.receipt.session_ref;
    } finally { clearTimeout(timer); }
  }

  let timer;
  try {
    const result = await work({send, pid:child.pid});
    timer = setTimeout(stop, 30000);
    child.stdin.end();
    assert((await output.next()).done);
    assert.equal(await closed, 0);
    assert(!failed);
    return result;
  } finally {
    clearTimeout(timer);
    if (child.exitCode === null && child.signalCode === null) stop();
    await closed;
  }
}

async function measure({seconds, rounds}, workers, agents, db, opts) {
  const samples = [];
  let pending = 0, maxPending = 0, inserted = 0, retries = 0;
  async function pair({send}, frame) {
    maxPending = Math.max(maxPending, ++pending);
    const ref = await send(frame, 1);
    inserted++;
    assert.equal(await send(frame, 0), ref);
    retries++;
    pending--;
  }
  const start = performance.now();
  for (let round = 1; round <= rounds; round++) {
    stage = 'stream';
    const due = start + seconds * 1000 * (round - 1) / (rounds - 1);
    while (performance.now() < due) await delay(Math.ceil(due - performance.now()));
    await Promise.all(workers.map((worker, i) => pair(worker, agents[i].frame(round))));
    assert.equal(pending, 0);
    // Bound sampling overhead to 17 snapshots, including the first and last round.
    if (round === 1 || round === rounds || round % Math.ceil(rounds / 16) === 0) {
      stage = 'sample';
      const workerBytes = await memoryBytes(workers.map(w => w.pid), opts);
      assert.equal(workerBytes.length, workers.length);
      assert(workerBytes.every(n => Number.isSafeInteger(n) && n > 0));
      const sizes = await storage(db);
      samples.push({round, ms:Math.round(performance.now() - start), workerBytes, ...sizes});
    }
  }
  const elapsedMs = Math.max(1, Math.round(performance.now() - start));
  assert.equal(inserted, 2 * rounds);
  assert.equal(retries, inserted);
  assert.equal(maxPending, 2);
  return {seconds, elapsedMs, roundsPerAgent:rounds, inserted, retries, maxPending, pending,
    linesPerSecond:Number(((inserted + retries) * 1000 / elapsedMs).toFixed(2)),
    metric:windows ? 'WorkingSet64' : 'VmRSS', samples};
}

async function probe(config, {dir, env, project}) {
  const root = join(project, 'memory');
  const state = join(dir, 'state');
  const db = join(state, 'memory.sqlite3');
  await mkdir(root);
  await writeFile(join(root, 'topic.md'), 'Synthetic soak note');
  const opts = {env, cwd:project};
  const args = (...cmd) => ['--state-dir',state,'--json','memory',...cmd,'--project','soak'];
  async function cli(...cmd) {
    const {code, stdout} = await run(config.exe, args(...cmd), opts);
    assert.equal(code, 0);
    const result = JSON.parse(stdout);
    assert.equal(result.schema_version, 1);
    return result;
  }
  const {root:{id}} = await cli('root','add','--harness','dsh','--path',root);
  await cli('scan');
  const status = async () => (await cli('load-status','--authenticated-only')).items[0];
  const {memory_id, source_id, version, binding_position, accepts_evidence} = await status();
  assert(accepts_evidence);
  const observation = {memory_id, source_id, version, binding_position, kind:'tool-read'};
  const agents = [await grant(cli, id, observation), await grant(cli, id, observation)];
  assert.notEqual(agents[0].agent_id, agents[1].agent_id);
  const receiver = work => serve(config.exe, args('evidence','serve'), opts, work);
  const result = await receiver(a => receiver(b => measure(config, [a,b], agents, db, opts)));
  stage = 'verify';
  const afterClose = await storage(db);
  const {items} = await cli('agent','list');
  assert.equal(items.length, agents.length);
  const sequences = agents.map(({agent_id}) => items.find(a => !a.revoked && a.agent_id === agent_id)?.last_seq);
  assert.deepEqual(sequences, [config.rounds, config.rounds]);
  const {authenticated_sessions} = await status();
  assert.equal(authenticated_sessions, result.inserted);
  return {...result, afterClose, sequences, authenticatedSessions:authenticated_sessions};
}

try {
  const config = options();
  stage = 'setup';
  const result = await isolated('soak', ctx => probe(config, ctx));
  console.log(JSON.stringify({platform:process.platform, ...result, passed:true}));
} catch {
  console.error(JSON.stringify({stage, passed:false}));
  process.exitCode = 1;
}
