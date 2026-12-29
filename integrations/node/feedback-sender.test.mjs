import assert from 'node:assert/strict';
import {createHash, generateKeyPairSync, randomBytes, verify} from 'node:crypto';
import {mkdtempSync, readFileSync, readdirSync, rmSync, truncateSync, unlinkSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {DatabaseSync} from 'node:sqlite';
import {test} from 'node:test';
import {createSender, openSender} from './feedback-sender.mjs';

const note = {
  schema_version:1, producer:'external', session_id:'synthetic-private-session',
  observations:[{memory_id:'b'.repeat(32), source_id:'c'.repeat(64),
    version:1, binding_position:7, kind:'tool-read'}],
};

function fixture(t) {
  const directory = mkdtempSync(join(tmpdir(),'chm-sender-'));
  const pair = generateKeyPairSync('ed25519');
  const config = {directory, project:'项目 / isolated', agentId:'a'.repeat(32),
    storageKey:randomBytes(32), privateKey:pair.privateKey};
  const senders = [];
  createSender(config).close();
  t.after(() => {
    for (const sender of senders) sender.close();
    rmSync(directory,{recursive:true,force:true});
  });
  function open(overrides={}) {
    const sender = openSender({...config,...overrides});
    senders.push(sender);
    return sender;
  }
  function ack(frame, inserted=1) {
    const {payload,signature} = JSON.parse(frame);
    const bytes = Buffer.from('chm-evidence-v1\n'+payload);
    assert(verify(null, bytes, pair.publicKey, Buffer.from(signature,'hex')));
    const {project,agent_id,report} = JSON.parse(payload);
    const sha = input => createHash('sha256').update(input).digest('hex');
    const scope = sha('chm-project-v1\0'+project);
    const session_ref = sha(JSON.stringify(['chm-agent-session-v1',scope,agent_id,
      report.producer,report.session_id]));
    return {schema_version:1, receipt:{inserted,session_ref,payload_digest:sha(bytes)}};
  }
  return {config, open, ack};
}

test('reopen retains the exact signed bytes but no plaintext report or key', async t => {
  const {config,open,ack} = fixture(t);
  const first = open();
  assert.deepEqual(first.stage(note),{lastSequence:0,pendingSequence:1});
  let pending;
  await assert.rejects(first.deliver(frame => { pending=frame; throw Error('lost'); }));
  assert(pending);
  first.close();
  const {directory,storageKey,project} = config;
  for (const file of readdirSync(directory)) {
    const bytes = readFileSync(join(directory,file));
    for (const marker of [storageKey,project,note.session_id,JSON.parse(pending).signature]) {
      assert.equal(bytes.includes(marker),false);
    }
  }
  const resumed = open();
  assert.throws(() => resumed.stage(note), /pending/);
  const receipt = await resumed.deliver(frame => {
    assert.equal(frame,pending);
    return ack(frame,0);
  });
  assert.equal(receipt.inserted,0);
  assert.deepEqual(open().status(),{lastSequence:1,pendingSequence:null});
  await assert.rejects(resumed.deliver(() => assert.fail()), /empty/);
});

test('wrong grant, signing key, project or storage key cannot reset state', t => {
  const {open} = fixture(t);
  const a = open();
  a.stage(note);
  a.close();
  for (const wrong of [{agentId:'e'.repeat(32)},{project:'elsewhere'},
    {storageKey:randomBytes(32)},{privateKey:generateKeyPairSync('ed25519').privateKey}]) {
    assert.throws(() => open(wrong),/sender-state/);
  }
  assert.equal(open().status().pendingSequence,1);
});

test('same-session old or malformed acknowledgements leave the next frame pending', async t => {
  const {open,ack} = fixture(t);
  const a = open();
  a.stage(note);
  const old = await a.deliver(frame => ack(frame));
  a.stage(note);
  for (const reply of [() => ({schema_version:1,receipt:old}),
    () => ({schema_version:1,error:'evidence-full'}),
    f => ({...ack(f),error:'agent-denied'}),
    f => ({...ack(f),schema_version:2}),
    f => ({...ack(f),receipt:{...ack(f).receipt,payload_digest:undefined}}),
    f => ({...ack(f),receipt:{...ack(f).receipt,session_ref:'b'.repeat(64)}}),
    f => ack(f,2)]) {
    await assert.rejects(a.deliver(reply));
    assert.deepEqual(a.status(),{lastSequence:1,pendingSequence:2});
  }
  await a.deliver(frame => ack(frame,0));
  assert.equal(a.status().lastSequence,2);
});

test('a delayed concurrent acknowledgement cannot erase a newer pending frame', async t => {
  const {open,ack} = fixture(t);
  const a = open(), b = open();
  a.stage(note);
  await assert.rejects(a.deliver(async frame => {
    await b.deliver(copy => {
      assert.equal(copy,frame);
      return ack(copy);
    });
    b.stage(note);
    return ack(frame);
  }),/changed/);
  assert.equal(b.status().pendingSequence,2);
});

test('bad reports cannot wedge the outbox or spend a sequence', t => {
  const {open} = fixture(t);
  const a = open();
  for (const report of [{...note,body:'private'}, {...note,producer:'unknown'},
    {...note,observations:[]}, {...note,session_id:'a\nb'},
    {...note,observations:[{...note.observations[0],version:0}]},
    {...note,observations:[{...note.observations[0],path:'private'}]},
    {...note,observations:Array(1000).fill(note.observations[0])}]) {
    assert.throws(() => a.stage(report), /invalid/);
  }
  assert.equal(a.stage(note).pendingSequence,1);
});

test('missing row and damaged ciphertext fail closed', t => {
  const {open,config} = fixture(t);
  const a = open();
  a.stage(note);
  a.close();
  const db = new DatabaseSync(join(config.directory,'sender.sqlite3'));
  try {
    db.exec('UPDATE sender_state SET sealed=randomblob(length(sealed))');
    assert.throws(() => open(),/sender-state/);
    db.exec('DELETE FROM sender_state');
    assert.throws(() => open(),/sender-state/);
  } finally {
    db.close();
  }
});

test('only explicit creation starts at zero and never overwrites existing state', t => {
  const {open,config} = fixture(t);
  const path = join(config.directory,'sender.sqlite3');
  const a = open();
  a.stage(note);
  a.close();
  assert.throws(() => createSender(config),/sender-state/);
  const b = open();
  assert.equal(b.status().pendingSequence,1);
  b.close();
  truncateSync(path);
  assert.throws(() => open(),/sender-state/);
  unlinkSync(path);
  assert.throws(() => open(),/sender-state/);
  assert.deepEqual(readdirSync(config.directory),[]);
});

test('known refusals keep the original frame and unsolicited errors are redacted', async t => {
  const {open} = fixture(t);
  const sender = open();
  sender.stage(note);
  for (const error of ['evidence-full','agent-denied','sequence-gap','scope-mismatch','invalid-input']) {
    await assert.rejects(sender.deliver(() => ({schema_version:1,error})),{message:error});
  }
  await assert.rejects(sender.deliver(() => ({schema_version:1,error:'private'})),/invalid-ack/);
  assert.equal(sender.status().pendingSequence,1);
});

test('a terminal response spends exactly one frame without returning a success receipt', async t => {
  const {open,config,ack} = fixture(t);
  const sender = open();
  sender.stage(note);
  const before = sender.checkpoint();
  assert(!JSON.stringify(before).includes(note.session_id));
  const termination = {agent_id:config.agentId,sequence:1,reason:'stale-version',
    payload_digest:before.pendingDigest};
  const valid = {schema_version:1,termination};
  for (const invalid of [
    {sequence:2}, {agent_id:'b'.repeat(32)}, {payload_digest:'0'.repeat(64)},
    {reason:'evidence-full'}, {reason:'invalid-input'}, {inserted:0},
  ]) {
    await assert.rejects(sender.deliver(() => ({...valid,termination:{...termination,...invalid}})),/invalid-ack/);
    assert.deepEqual(sender.checkpoint(),before);
  }
  for (const bad of [() => ({...valid,error:'invalid-input'}),frame=>({...valid,...ack(frame)})]) {
    await assert.rejects(sender.deliver(bad),/invalid-ack/);
    assert.deepEqual(sender.checkpoint(),before);
  }
  await assert.rejects(sender.deliver(() => valid),{name:'DeliveryTerminated',reason:'stale-version'});
  sender.close();
  const next = open();
  assert.deepEqual(next.status(),{lastSequence:1,pendingSequence:null});
  assert.equal(next.checkpoint().lastTermination,'stale-version');
  assert.equal(next.checkpoint().lastDigest,before.pendingDigest);
  next.stage(note);
  assert.equal(next.checkpoint().lastDigest,before.pendingDigest);
  await assert.rejects(next.deliver(() => valid),/invalid-ack/);
  await next.deliver(ack);
  assert.equal(next.checkpoint().lastTermination,null);
});

test('a concurrent terminal response cannot remove a newer pending frame', async t => {
  const {open,config} = fixture(t);
  const a = open(), b = open();
  a.stage(note);
  const reply = {schema_version:1,termination:{sequence:1,agent_id:config.agentId,
    payload_digest:a.checkpoint().pendingDigest,reason:'stale-binding'}};
  await assert.rejects(a.deliver(async () => {
    await assert.rejects(b.deliver(() => reply),{name:'DeliveryTerminated'});
    b.stage(note);
    return reply;
  }), /sender-changed/);
  assert.equal(a.status().pendingSequence,2);
});
