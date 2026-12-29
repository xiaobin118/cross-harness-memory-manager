// node scripts/compat/sender-recovery.mjs <chm> [M7 chm]
import assert from 'node:assert/strict';
import {fork} from 'node:child_process';
import {createHash, createPrivateKey, generateKeyPairSync, randomBytes, randomUUID} from 'node:crypto';
import {once} from 'node:events';
import {mkdir, readdir, readFile, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {isolated, run} from './common.mjs';

const projectID = 'sender-recovery';
let stage = 'usage';

// The worker never invokes CHM. Its transport blocks until the supervisor
// forwards a complete reply. A restarted worker receives no copy of the report.
async function worker() {
  const [config] = await once(process, 'message');
  const {directory, agentId, signingKey, storageKey, sequence, report} = config;
  const {createSender, openSender} = await import('../../integrations/node/feedback-sender.mjs');
  const privateKey = createPrivateKey({key:signingKey, format:'der', type:'pkcs8'});
  const open = sequence === 1 && report ? createSender : openSender;
  const sender = open({directory, project:projectID, agentId, privateKey, storageKey});
  try {
    const lastSequence = sequence - 1;
    const pending = {lastSequence, pendingSequence:sequence};
    if (report) {
      assert.deepEqual(sender.status(), {lastSequence, pendingSequence:null});
      assert.deepEqual(sender.stage(report), pending);
    }
    assert.deepEqual(sender.status(), pending);
    let reply;
    const delivery = sender.deliver(async frame => {
      const response = once(process, 'message');
      process.send(frame);
      [reply] = await response;
      return reply;
    });
    if (config.rejectLegacyAck) {
      await assert.rejects(delivery, /invalid-ack/);
      assert.deepEqual(sender.status(), pending);
      return;
    }
    const receipt = await delivery;
    assert.deepEqual(receipt, reply.receipt);
    assert.deepEqual(sender.status(), {lastSequence:sequence, pendingSequence:null});
  } finally {
    sender.close();
  }
}

async function attempt({env, project}, config, relay) {
  const child = fork(import.meta.filename, ['--sender'], {
    env, cwd:project, serialization:'advanced', silent:true, windowsHide:true,
    execArgv:['--disable-warning=ExperimentalWarning'], // node:sqlite on Node 24
  });
  const closed = new Promise(resolve => child.once('close', (code, signal) => resolve({code, signal})));
  let failed = false;
  function abort() {
    if (failed) return;
    failed = true;
    child.kill('SIGKILL');
  }
  child.on('error', abort);
  child.stdout.on('data', abort);
  child.stderr.on('data', abort);
  const timer = setTimeout(abort, 30000);
  try {
    const ready = once(child, 'message');
    child.send(config);
    const [frame] = await Promise.race([ready, closed.then(() => [])]);
    assert.equal(typeof frame, 'string');
    assert(!/[\r\n]/.test(frame));
    const reply = await relay(frame);
    if (reply) child.send(reply);
    else assert(child.kill('SIGKILL'));
    const {code, signal} = await closed;
    assert(!failed);
    if (reply) assert.equal(code, 0);
    else assert(signal === 'SIGKILL' || (process.platform === 'win32' && code === 1));
    return reply;
  } finally {
    clearTimeout(timer);
    if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL');
    await closed;
  }
}

async function fixture(exe, ctx, setupExe = exe) {
  const {dir, env, project} = ctx;
  const state = join(dir, 'state');
  const directory = join(dir, 'sender');
  const root = join(project, 'notes');
  await mkdir(directory, {mode:0o700});
  await mkdir(root);
  await writeFile(join(root, 'topic.md'), 'Synthetic sender recovery note');
  const {publicKey, privateKey} = generateKeyPairSync('ed25519');
  const signingKey = privateKey.export({format:'der', type:'pkcs8'});
  const storageKey = randomBytes(32);
  const sessions = [randomUUID(), randomUUID()];
  const markers = [...sessions];
  for (const key of [storageKey, signingKey, signingKey.subarray(-32)]) {
    markers.push(key, key.toString('hex'), key.toString('base64'), key.toString('base64url'));
  }
  function checkPrivate(bytes) {
    for (const marker of markers) assert(!bytes.includes(marker));
  }
  async function inspectFiles(path) {
    let data = false;
    for (const file of await readdir(path, {recursive:true, withFileTypes:true})) {
      assert(file.isDirectory() || file.isFile());
      checkPrivate(Buffer.from(file.name));
      if (file.isFile()) {
        const bytes = await readFile(join(file.parentPath, file.name));
        checkPrivate(bytes);
        if (bytes.length) data = true;
      }
    }
    assert(data);
  }
  async function cli(args, input = '', binary = exe) {
    const argv = ['--state-dir', state, '--json', 'memory', ...args, '--project', projectID];
    checkPrivate(Buffer.from(argv.join('\0')));
    const result = await run(binary, argv, {env, cwd:project, input, timeout:15000});
    assert.equal(result.code, 0);
    assert.equal(result.stderr, '');
    checkPrivate(Buffer.from(result.stdout));
    const json = JSON.parse(result.stdout);
    assert.equal(json.schema_version, 1);
    return json;
  }
  // A pre-v7 receiver cannot open a database initialized by a v7 receiver.
  const {root:{id}} = await cli(['root','add','--harness','dsh','--path',root], '', setupExe);
  await cli(['scan'], '', setupExe);
  const status = async () => (await cli(['load-status','--authenticated-only'])).items[0];
  const {items:[{memory_id, source_id, version, binding_position, accepts_evidence}]} =
    await cli(['load-status','--authenticated-only'], '', setupExe);
  assert(accepts_evidence);
  const hex = Buffer.from(publicKey.export({format:'jwk'}).x, 'base64url').toString('hex');
  const {agent:{agent_id}} = await cli(['agent','grant','--root',id,'--public-key',hex], '', setupExe);
  const config = {directory, agentId:agent_id, signingKey, storageKey};
  const reports = sessions.map(session_id => ({schema_version:1, producer:'external', session_id,
    observations:[{memory_id, source_id, version, binding_position, kind:'tool-read'}]}));

  function verifyFrame(frame, sequence) {
    const {payload, signature} = JSON.parse(frame);
    assert.match(signature, /^[0-9a-f]{128}$/);
    markers.push(signature);
    assert.deepEqual(JSON.parse(payload), {
      schema_version:1, project:projectID, agent_id, sequence, report:reports[sequence - 1],
    });
  }
  async function submit(frame, inserted, legacyExe) {
    const reply = await cli(['evidence','submit'], frame, legacyExe);
    assert.equal(reply.receipt.inserted, inserted);
    assert.match(reply.receipt.session_ref, /^[0-9a-f]{64}$/);
    if (legacyExe) assert(!Object.hasOwn(reply.receipt, 'payload_digest'));
    else {
      const bytes = 'chm-evidence-v1\n' + JSON.parse(frame).payload;
      assert.equal(reply.receipt.payload_digest, createHash('sha256').update(bytes).digest('hex'));
    }
    return reply;
  }
  async function snapshot(refs) {
    await inspectFiles(directory);
    await inspectFiles(state);
    const {items:agents} = await cli(['agent','list']);
    assert.equal(agents.length, 1);
    assert.equal(agents[0].agent_id, agent_id);
    assert.equal(agents[0].last_seq, refs.length);
    const {items:rows} = await cli(['evidence','list']);
    assert(rows.every(row => row.current && row.agent_id === agent_id));
    assert.deepEqual(rows.map(row => row.session_ref).sort(), [...refs].sort());
    const {authenticated_sessions} = await status();
    assert.equal(authenticated_sessions, refs.length);
    return {rows, sequence:agents[0].last_seq, authenticatedSessions:authenticated_sessions};
  }
  function start(sequence, relay, rejectLegacyAck = false) {
    const report = reports[sequence - 1];
    return attempt(ctx, {...config, sequence, report, rejectLegacyAck}, frame => {
      verifyFrame(frame, sequence);
      return relay(frame);
    });
  }
  const retryFirst = relay => attempt(ctx, {...config, sequence:1}, relay);
  return {start, retryFirst, submit, snapshot};
}

async function recover({start, retryFirst, submit, snapshot}) {
  stage = 'kill-before-submit';
  let staged;
  await start(1, frame => { staged = frame; });
  const initial = await snapshot([]);

  stage = 'kill-before-ack';
  let committed;
  await retryFirst(async frame => {
    assert.equal(frame, staged);
    committed = (await submit(frame, 1)).receipt;
    // Deliberately withhold the receipt. The worker is still waiting in deliver.
  });
  const before = await snapshot([committed.session_ref]);

  stage = 'replay';
  const replay = await retryFirst(async frame => {
    assert.equal(frame, staged);
    const reply = await submit(frame, 0);
    assert.deepEqual(reply.receipt, {...committed, inserted:0});
    return reply;
  });
  assert.deepEqual(await snapshot([committed.session_ref]), before);

  stage = 'next-sequence';
  const {receipt:next} = await start(2, frame => submit(frame, 1));
  assert.notEqual(next.session_ref, committed.session_ref);
  assert.notEqual(next.payload_digest, committed.payload_digest);
  const last = await snapshot([committed.session_ref, next.session_ref]);
  return {forcedStops:2, beforeSubmitSequence:initial.sequence, beforeAckSequence:before.sequence,
    identicalReplay:true, replayInserted:replay.receipt.inserted, finalSequence:last.sequence,
    authenticatedSessions:last.authenticatedSessions, plaintextMarkersFound:false};
}

async function upgrade({start, retryFirst, submit, snapshot}, legacyExe) {
  stage = 'legacy-ack';
  let staged;
  const {receipt:legacy} = await start(1, frame => {
    staged = frame;
    return submit(frame, 1, legacyExe);
  }, true);
  const before = await snapshot([legacy.session_ref]);

  stage = 'upgraded-replay';
  const {receipt} = await retryFirst(frame => {
    assert.equal(frame, staged);
    return submit(frame, 0);
  });
  assert.equal(receipt.session_ref, legacy.session_ref);
  assert.deepEqual(await snapshot([receipt.session_ref]), before);
  return {legacyInserted:legacy.inserted, legacyAckRejected:true, pendingAfterReopen:1,
    identicalReplay:true, replayInserted:receipt.inserted, authenticatedSessions:before.authenticatedSessions};
}

if (process.send && process.argv[2] === '--sender') {
  try {
    await worker();
  } catch {
    process.exitCode = 1;
  } finally {
    process.disconnect();
  }
} else {
  try {
    assert(process.argv.length === 3 || process.argv.length === 4);
    const exe = resolve(process.argv[2]);
    stage = 'setup';
    const result = await isolated('sender-recovery', async ctx => recover(await fixture(exe, ctx)));
    if (process.argv[3]) {
      stage = 'legacy-setup';
      const legacyExe = resolve(process.argv[3]);
      result.upgrade = await isolated('sender-upgrade', async ctx => upgrade(await fixture(exe, ctx, legacyExe), legacyExe));
    }
    console.log(JSON.stringify({...result, passed:true}));
  } catch {
    console.error(JSON.stringify({stage, passed:false}));
    process.exitCode = 1;
  }
}
