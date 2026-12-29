// node scripts/compat/agent-recovery.mjs <chm> [--seconds 120] [--rounds 1024]
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {generateKeyPairSync, randomUUID, sign} from 'node:crypto';
import {mkdir, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {parseArgs} from 'node:util';
import {isolated, run} from './common.mjs';

const projectID = 'recovery';
let stage = 'usage';

function options() {
  const {positionals, values} = parseArgs({allowPositionals:true, options:{
    seconds:{type:'string', default:'120'}, rounds:{type:'string', default:'1024'},
  }});
  assert.equal(positionals.length, 1);
  const seconds = Number(values.seconds);
  const rounds = Number(values.rounds);
  assert(/^\d+$/.test(values.seconds) && seconds <= 3600);
  // Each of the two agents creates one observation per round. CHM caps a project at 4096.
  assert(/^\d+$/.test(values.rounds) && rounds >= 2 && rounds <= 2048);
  return {exe:resolve(positionals[0]), seconds, rounds};
}

// A one-frame relay. At most one request is outstanding per agent. The sender
// can lose a whole reply or stop writing in the middle of an envelope.
async function serve(exe, args, {env, cwd}, work, interrupt) {
  const child = spawn(exe, args, {env, cwd, windowsHide:true, stdio:['pipe','pipe','ignore']});
  const closed = new Promise(resolve => child.once('close', (code, signal) => resolve({code, signal})));
  const replies = child.stdout.setEncoding('utf8')[Symbol.asyncIterator]();
  let failed = false;
  function stop() {
    failed = true;
    child.kill('SIGKILL');
    child.stdin.destroy();
    child.stdout.destroy();
  }
  child.on('error', stop);
  child.stdin.on('error', stop);
  child.stdout.on('error', stop);

  async function exchange(frame, mode = 'deliver') {
    const timer = setTimeout(stop, 30000);
    try {
      const bytes = mode === 'partial' ? frame.slice(0, -16) : frame + '\n';
      await new Promise((resolve, reject) =>
        child.stdin.write(bytes, err => err ? reject(err) : resolve()));
      if (mode === 'partial') return; // Leave stdin open. EOF is a valid delimiter.
      let line = '';
      while (!line.endsWith('\n')) {
        const {value, done} = await replies.next();
        assert(!done);
        line += value;
        assert(line.length <= 1024);
      }
      assert.equal(line.indexOf('\n'), line.length - 1);
      if (mode === 'drop') return; // Discard the reply before parsing or forwarding it.
      const reply = JSON.parse(line);
      assert.equal(reply.schema_version, 1);
      return reply;
    } finally {
      clearTimeout(timer);
    }
  }

  let timer;
  try {
    const result = await work(exchange);
    timer = setTimeout(stop, 30000);
    if (interrupt) assert(child.kill('SIGKILL'));
    else child.stdin.end();
    assert((await replies.next()).done); // No extra reply, including for a partial frame.
    const {code, signal} = await closed;
    assert(!failed);
    if (interrupt) assert(signal === 'SIGKILL' || (process.platform === 'win32' && code === 1));
    else assert.equal(code, 0);
    return result;
  } finally {
    clearTimeout(timer);
    if (child.exitCode === null && child.signalCode === null) stop();
    await closed;
  }
}

async function fixture(exe, {dir, env, project}) {
  const root = join(project, 'memory');
  await mkdir(root);
  await writeFile(join(root, 'topic.md'), 'Synthetic recovery note');
  const opts = {env, cwd:project};
  const args = (...cmd) => ['--state-dir',join(dir,'state'),'--json','memory',...cmd,'--project',projectID];
  async function cli(...cmd) {
    const {code, stdout} = await run(exe, args(...cmd), opts);
    assert.equal(code, 0);
    return JSON.parse(stdout);
  }
  const {root:{id}} = await cli('root','add','--harness','dsh','--path',root);
  await cli('scan');
  const status = async () => (await cli('load-status','--authenticated-only')).items[0];
  const {memory_id, source_id, version, binding_position, accepts_evidence} = await status();
  assert(accepts_evidence);
  async function grant() {
    const {publicKey, privateKey} = generateKeyPairSync('ed25519');
    const key = Buffer.from(publicKey.export({format:'jwk'}).x, 'base64url').toString('hex');
    const {agent:{agent_id, last_seq}} = await cli('agent','grant','--root',id,'--public-key',key);
    assert.equal(last_seq, 0);
    function frame(sequence) {
      const report = {schema_version:1, producer:'external', session_id:randomUUID(),
        observations:[{memory_id, source_id, version, binding_position, kind:'tool-read'}]};
      const payload = JSON.stringify({schema_version:1, project:projectID, agent_id, sequence, report});
      const signature = sign(null, Buffer.from('chm-evidence-v1\n' + payload), privateKey).toString('hex');
      return JSON.stringify({payload, signature});
    }
    return {agent_id, frame};
  }

  // Open new CLI processes and read the stored cursor and observations independently.
  async function verify(agents, sequence) {
    const {items} = await cli('agent','list');
    assert.equal(items.length, agents.length);
    for (const {agent_id} of agents) {
      assert.equal(items.find(a => a.agent_id === agent_id && !a.revoked)?.last_seq, sequence);
    }
    assert.equal((await status()).authenticated_sessions, agents.length * sequence);
  }
  return {grant, verify, history:async () => (await cli('evidence','list')).items,
    receiver:(work, interrupt = false) => serve(exe, args('evidence','serve'), opts, work, interrupt)};
}

function receipt(reply, inserted) {
  assert.equal(reply.receipt.inserted, inserted);
  assert.match(reply.receipt.session_ref, /^[0-9a-f]{64}$/);
  return reply.receipt.session_ref;
}

async function recover({grant, verify, history, receiver}) {
  const agent = await grant();
  const first = agent.frame(1);
  const second = agent.frame(2);
  const third = agent.frame(3);
  async function snapshot(sequence) {
    await verify([agent], sequence);
    const rows = await history();
    assert.equal(rows.length, sequence);
    assert(rows.every(row => row.current && row.agent_id === agent.agent_id));
    return rows;
  }

  stage = 'drop-reply';
  const committed = await receiver(async send => {
    assert.equal(await send(first, 'drop'), undefined);
    return snapshot(1);
  }, true);
  stage = 'restart-after-commit';
  assert.deepEqual(await snapshot(1), committed);
  const firstRef = committed[0].session_ref;
  await receiver(async send => {
    assert.equal(receipt(await send(first), 0), firstRef);
    assert.deepEqual(await snapshot(1), committed);
    stage = 'partial-frame';
    await send(second, 'partial');
    assert.deepEqual(await snapshot(1), committed);
  }, true);

  stage = 'restart-after-partial';
  assert.deepEqual(await snapshot(1), committed);
  const refs = await receiver(async send => {
    assert.equal((await send(third)).error, 'sequence-gap');
    assert.deepEqual(await snapshot(1), committed);
    const secondRef = receipt(await send(second), 1);
    assert.equal(receipt(await send(second), 0), secondRef);
    await snapshot(2);
    return [firstRef, secondRef, receipt(await send(third), 1)];
  });
  const rows = await snapshot(3);
  assert.deepEqual(rows.map(row => row.session_ref).sort(), refs.sort());
  return {forcedStops:2, droppedReplies:1, committedRetryInserted:0, partialFrameAdvanced:false,
    gapRejected:true, finalSequence:3, authenticatedSessions:rows.length};
}

async function sustain({grant, verify, receiver}, {seconds, rounds}) {
  const a = await grant();
  const b = await grant();
  assert.notEqual(a.agent_id, b.agent_id);
  async function pair(send, frame) {
    const ref = receipt(await send(frame), 1);
    assert.equal(receipt(await send(frame), 0), ref);
  }
  stage = 'concurrent-streams';
  const elapsedMs = await receiver(sendA => receiver(async sendB => {
    const start = performance.now();
    for (let i = 0; i < rounds; i++) {
      // Pace the first through last writes, without sleeping after the last reply.
      const due = start + i * seconds * 1000 / (rounds - 1);
      while (performance.now() < due) await delay(Math.ceil(due - performance.now()));
      await Promise.all([pair(sendA, a.frame(i + 1)), pair(sendB, b.frame(i + 1))]);
    }
    return Math.floor(performance.now() - start);
  }));
  stage = 'verify-streams';
  await verify([a, b], rounds);
  return {agents:2, seconds, elapsedMs, roundsPerAgent:rounds, streamLines:4 * rounds,
    inserted:2 * rounds, duplicateLines:2 * rounds, authenticatedSessions:2 * rounds};
}

try {
  const config = options();
  stage = 'setup-recovery';
  const recovery = await isolated('recover', async ctx => recover(await fixture(config.exe, ctx)));
  stage = 'setup-streams';
  const streams = await isolated('sustain', async ctx => sustain(await fixture(config.exe, ctx), config));
  console.log(JSON.stringify({recovery, streams, passed:true}));
} catch {
  console.error(JSON.stringify({stage, passed:false}));
  process.exitCode = 1;
}
