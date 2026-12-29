// Real CLI + Node. Stop every writer before copying each synthetic directory.
// node scripts/compat/sender-reconcile.mjs <chm> [M8 chm]
import assert from 'node:assert/strict';
import {createHash, generateKeyPairSync, randomBytes, randomUUID} from 'node:crypto';
import {cp, mkdir, readFile, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {createSender, openSender, reconcileSender} from '../../integrations/node/feedback-sender.mjs';
import {cliTransport, cliTerminationTransport, readCliCursor} from '../../integrations/node/cli-transport.mjs';
import {isolated, run} from './common.mjs';

const exe = resolve(process.argv[2]);
const legacy = process.argv[3] && resolve(process.argv[3]);
let stage = 'setup';

async function verify({dir,project,env}) {
  const root = join(project,'notes');
  const stateDir = join(dir,'state'), directory = join(dir,'sender');
  const receiver = {exe,env,stateDir,project:'demo'};
  const send = cliTransport(receiver);
  const copy = (from,to) => cp(from,to,{recursive:true,force:false,errorOnExist:true});
  async function cli(args,binary=exe) {
    const out = await run(binary,['--state-dir',stateDir,'--json','memory',...args,'--project','demo'],
      {env,cwd:project});
    assert.equal(out.code,0);
    return JSON.parse(out.stdout);
  }
  const setup = args => cli(args,legacy || exe);
  await mkdir(root);
  await mkdir(directory,{mode:0o700});
  await writeFile(join(root,'stable.md'),'Synthetic unchanged');
  const path = join(root,'moving.md');
  await writeFile(path,'Synthetic v1');
  const {root:{id:rootId}} = await setup(['root','add','--path',root,'--harness','dsh']);
  await setup(['scan']);
  const load = ['load-status','--authenticated-only'];
  const items = (await setup(load)).items;
  const source = createHash('sha256').update(JSON.stringify(['source-v1',rootId,'moving.md'])).digest('hex');
  const moving = items.find(item => item.source_id===source);
  const stable = items.find(item => item.source_id!==source);
  assert(moving.accepts_evidence && stable.accepts_evidence);
  const report = (...endpoints) => ({schema_version:1,session_id:randomUUID(),producer:'external',
    observations:endpoints.map(({memory_id,source_id,version,binding_position}) =>
      ({memory_id,source_id,version,binding_position,kind:'tool-read'}))});
  const {privateKey,publicKey} = generateKeyPairSync('ed25519');
  const key = Buffer.from(publicKey.export({format:'jwk'}).x,'base64url').toString('hex');
  const {agent:{agent_id:agentId}} = await setup(['agent','grant','--root',rootId,'--public-key',key]);
  const config = {directory,privateKey,storageKey:randomBytes(32),project:'demo',agentId};
  const cursor = (target=receiver) => readCliCursor(target,agentId);
  const history = async () => (await cli(['evidence','list'])).items;
  async function checkCounts(count) {
    assert.equal((await history()).length,count);
    const unchanged = (await cli(load)).items.find(item => item.source_id===stable.source_id);
    assert.equal(unchanged.authenticated_sessions,1);
  }
  const initial = join(dir,'initial');
  createSender(config).close();
  await copy(directory,initial);
  let sender = openSender(config);
  try {
    sender.stage(report(stable));
    const first = legacy ? cliTransport({...receiver,exe:legacy}) : send;
    assert.equal((await sender.deliver(first)).inserted,1);
    assert.equal(sender.reconcile(await cursor(),{rootId}).status,'in-sync');
    await checkCounts(1);
    if (legacy) {
      const old = await run(legacy,['--state-dir',stateDir,'--json','memory','agent','list','--project','demo'],
        {env,cwd:project});
      assert.equal(old.code,1);
      assert.equal(JSON.parse(old.stderr).error,'database-incompatible');
    }

    stage = 'dual-backup';
    sender.close();
    const saved = join(dir,'receiver-1'), paired = join(dir,'sender-1');
    await copy(stateDir,saved);
    await copy(directory,paired);
    const olderReceiver = {...receiver,stateDir:saved};
    const restore = (remote,options) => reconcileSender({...config,directory:paired},remote,options);
    const options = {rootId,senderBatch:'one',receiverBatch:'one'};
    const old = await cursor(olderReceiver);
    assert.equal(restore(old,options).status,'in-sync');
    assert.equal(restore(old,{...options,senderBatch:'two'}).status,'batch-mismatch');
    assert.equal(restore({...old,last_digest:'a'.repeat(64)},options).status,'digest-mismatch');
    assert.equal(restore({...old,last_termination:'stale-binding'},options).status,'disposition-mismatch');
    assert.throws(() => restore({...old,agent_id:'other'}),/grant-mismatch/);
    assert.throws(() => restore(old,{rootId:'0'.repeat(64)}),/grant-mismatch/);

    stage = 'stale-batch';
    sender = openSender(config);
    sender.stage(report(stable,moving));
    const pending = sender.checkpoint();
    await writeFile(path,'Synthetic v2');
    await cli(['scan']);
    await assert.rejects(sender.deliver(send),{message:'stale-version'});
    await assert.rejects(sender.deliver(cliTerminationTransport(receiver,'f'.repeat(64))),/invalid-input/);
    assert.deepEqual(sender.checkpoint(),pending);
    assert.equal(sender.reconcile(await cursor()).status,'pending');
    assert.equal((await cursor()).last_seq,1);
    await checkCounts(1);

    stage = 'terminal-ack-lost';
    const end = cliTerminationTransport(receiver,pending.pendingDigest);
    let committed,original;
    await assert.rejects(sender.deliver(async frame => {
      original = frame;
      committed = await end(frame);
      throw Error('lost-ack');
    }),/lost-ack/);
    assert.equal(committed.termination.reason,'stale-version');
    assert(!Object.hasOwn(committed,'receipt'));
    assert.deepEqual(sender.checkpoint(),pending);
    sender.close();
    sender = openSender(config);
    assert.equal(sender.reconcile(await cursor()).status,'retry-terminated');
    await assert.rejects(sender.deliver(async frame => {
      assert.equal(frame,original);
      const replay = await send(frame);
      assert.deepEqual(replay,committed);
      return replay;
    }),{name:'DeliveryTerminated',reason:'stale-version',sequence:2});
    assert.equal(sender.reconcile(await cursor()).status,'in-sync');
    assert.equal((await cursor()).last_termination,'stale-version');
    await checkCounts(1);

    stage = 'receiver-behind';
    const now = (await cli(load)).items.find(item => item.source_id===source);
    sender.stage(report(now));
    const remote = await cursor(olderReceiver);
    const ahead = sender.checkpoint();
    assert.equal(sender.reconcile(remote).status,'receiver-behind');
    await assert.rejects(sender.deliver(cliTransport(olderReceiver)),/sequence-gap/);
    assert.deepEqual(await cursor(olderReceiver),remote);
    assert.deepEqual(sender.checkpoint(),ahead);

    stage = 'sender-behind';
    const restored = openSender({...config,directory:initial});
    const fork = openSender({...config,directory:paired});
    try {
      const other = await cursor();
      assert.equal(restored.reconcile(other).status,'sender-behind');
      fork.stage(report(stable));
      const bytes = () => readFile(join(paired,'sender.sqlite3'));
      const before = await bytes();
      const conflict = fork.reconcile(other);
      assert.equal(conflict.progress,'sender-behind');
      assert.equal(conflict.status,'digest-mismatch');
      assert.deepEqual(await bytes(),before);
      await assert.rejects(fork.deliver(send),/sequence-gap/);
      assert.deepEqual(await bytes(),before);
      assert.deepEqual(await cursor(),other);
    } finally { restored.close(); fork.close(); }

    stage = 'successful-ack-lost';
    let accepted;
    await assert.rejects(sender.deliver(async frame => {
      accepted = await send(frame);
      throw Error('lost-ack');
    }),/lost-ack/);
    assert.equal(accepted.receipt.inserted,1);
    assert.equal(sender.reconcile(await cursor()).status,'retry-accepted');
    await writeFile(path,'Synthetic v3');
    await cli(['scan']);
    const retry = await sender.deliver(cliTerminationTransport(receiver,ahead.pendingDigest));
    assert.deepEqual(retry,{...accepted.receipt,inserted:0});
    assert.equal((await cursor()).last_termination,null);
    assert.equal(sender.reconcile(await cursor()).status,'in-sync');
    assert.equal((await send(original)).error,'sequence-gap');
    await checkCounts(2);
    await cli(['agent','revoke','--agent',agentId]);
    assert.equal(sender.reconcile(await cursor()).status,'grant-revoked');
    assert.equal((await history()).length,2);
    return {passed:true,legacyUpgrade:!!legacy,terminalAckReplayed:true,acceptedAckReplayed:true,
      restoredPair:true,receiverBehind:true,senderBehind:true,differentDigest:true,
      finalSequence:3,evidenceRows:2,unchangedSessionsBeforeRevoke:1};
  } finally { sender.close(); }
}

try {
  console.log(JSON.stringify(await isolated('reconcile',verify)));
} catch {
  console.error(JSON.stringify({passed:false,stage}));
  process.exitCode = 1;
}
