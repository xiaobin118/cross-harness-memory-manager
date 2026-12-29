// One sender-owned SQLite file per grant. Only encrypted snapshots are
// written. The receiver never gets the signing key or the local storage key.
import {createCipheriv, createDecipheriv, createHash, createPublicKey,
  createSecretKey, randomBytes, sign} from 'node:crypto';
import {closeSync, lstatSync, openSync} from 'node:fs';
import {isAbsolute, join} from 'node:path';
import {DatabaseSync} from 'node:sqlite';

const sha = value => createHash('sha256').update(value).digest('hex');
const message = payload => Buffer.from('chm-evidence-v1\n'+payload);
const positive = value => Number.isSafeInteger(value) && value > 0;
const digest = value => typeof value==='string' && /^[0-9a-f]{64}$/.test(value);
const stale = reason => ['stale-version','stale-binding'].includes(reason);
const text = value => typeof value === 'string' && value.isWellFormed()
  && value.trim() !== '' && !/\p{Cc}/u.test(value);

function fields(object, names) {
  return object && typeof object === 'object' && !Array.isArray(object)
    && Object.keys(object).length === names.length && names.every(name => Object.hasOwn(object,name));
}

function validate(report) {
  if (!fields(report,['schema_version','producer','session_id','observations'])
    || report.schema_version !== 1 || !['external','dsh-headless'].includes(report.producer)
    || !text(report.session_id) || Buffer.byteLength(report.session_id)>128
    || !Array.isArray(report.observations) || !report.observations.length) throw Error('invalid-report');
  for (const row of report.observations) {
    if (!fields(row,['memory_id','source_id','version','binding_position','kind'])
      || typeof row.memory_id !== 'string' || !/^[A-Za-z0-9_:.-]{1,128}$/.test(row.memory_id)
      || typeof row.source_id !== 'string' || !/^[0-9a-f]{64}$/.test(row.source_id)
      || !positive(row.version) || !positive(row.binding_position)
      || !['tool-read','session-loaded'].includes(row.kind)) throw Error('invalid-report');
  }
}

function vault(key, context) {
  return {
    seal(state) {
      const nonce = randomBytes(12);
      const cipher = createCipheriv('aes-256-gcm',key,nonce);
      cipher.setAAD(context);
      const data = cipher.update(JSON.stringify(state),'utf8');
      return Buffer.concat([nonce,data,cipher.final(),cipher.getAuthTag()]);
    },
    read(bytes) {
      const cipher = createDecipheriv('aes-256-gcm',key,bytes.subarray(0,12));
      cipher.setAAD(context);
      cipher.setAuthTag(bytes.subarray(-16));
      const plain = Buffer.concat([cipher.update(bytes.subarray(12,-16)),cipher.final()]);
      try {
        return JSON.parse(plain.toString('utf8'));
      } finally {
        plain.fill(0);
      }
    },
  };
}

// Never keep a transaction open across a transport call. Concurrent workers
// may deliver the same frame, but only one can replace the snapshot it read.
function snapshots(path, box, create, readOnly) {
  const db = new DatabaseSync(path,{timeout:5000,readOnly});
  function load() {
    try {
      const {sealed} = db.prepare('SELECT sealed FROM sender_state WHERE id=1').get();
      return {sealed,...box.read(sealed)};
    } catch {
      throw Error('sender-state');
    }
  }
  function replace(previous, next) {
    const result = db.prepare('UPDATE sender_state SET sealed=? WHERE id=1 AND sealed=?')
      .run(box.seal(next),previous.sealed);
    if (result.changes !== 1) throw Error('sender-changed');
  }
  try {
    db.exec('PRAGMA trusted_schema=OFF');
    db.exec(readOnly ? 'BEGIN' : 'PRAGMA synchronous=FULL; BEGIN IMMEDIATE');
    const {user_version} = db.prepare('PRAGMA user_version').get();
    if (create && user_version===0 && !db.prepare('SELECT 1 FROM sqlite_schema LIMIT 1').get()) {
      db.exec('CREATE TABLE sender_state(id INTEGER PRIMARY KEY CHECK(id=1),sealed BLOB NOT NULL) STRICT');
      db.prepare('INSERT INTO sender_state VALUES(1,?)').run(box.seal({last:0,frame:null}));
      db.exec('PRAGMA user_version=1');
    } else if (create || user_version!==1) {
      throw Error('sender-state');
    }
    load();
    db.exec('COMMIT');
  } catch {
    db.close();
    throw Error('sender-state');
  }
  return {load, replace, close:() => db.close()};
}

function status({last,frame}) {
  return {lastSequence:last,pendingSequence:frame===null ? null : last+1};
}

// A terminal ACK clears a frame, but must never resolve a caller's existing
// "deliver and count a success" code path.
export class DeliveryTerminated extends Error {
  constructor({reason,sequence,payload_digest}) {
    super('delivery-terminated');
    this.name = 'DeliveryTerminated';
    this.reason = reason;
    this.sequence = sequence;
    this.payloadDigest = payload_digest;
  }
}

function compare(local,remote,{senderBatch,receiverBatch,rootId}={}) {
  const batchMatch = text(senderBatch) && text(receiverBatch) ? senderBatch===receiverBatch : null;
  if (!remote || remote.agent_id!==local.agentId || remote.scope!==local.scope
    || remote.key_fingerprint!==local.keyFingerprint || !digest(remote.root_id)
    || (rootId!==undefined && remote.root_id!==rootId)) throw Error('grant-mismatch');
  const {last_seq:last,last_digest:hash,last_termination:reason,revoked} = remote;
  if (typeof revoked!=='boolean' || !(reason===null || stale(reason))
    || (last===0 ? hash!==null || reason!==null : !positive(last) || !digest(hash))) {
    throw Error('invalid-cursor');
  }
  const progress = last===local.lastSequence ? 'equal'
    : last<local.lastSequence ? 'receiver-behind' : 'sender-behind';
  const result = status => ({status,progress,batchMatch,senderSequence:local.lastSequence,
    pendingSequence:local.pendingSequence,receiverSequence:last});
  if (revoked) return result('grant-revoked');
  if (last===local.pendingSequence) {
    if (local.pendingDigest!==hash) return result('digest-mismatch');
    return result(reason===null ? 'retry-accepted' : 'retry-terminated');
  }
  if (progress!=='equal') return result(progress);
  if (last>0 && local.lastDigest===null) return result('digest-unavailable');
  if (local.lastDigest!==hash) return result('digest-mismatch');
  if (local.lastTermination!==reason) return result('disposition-mismatch');
  if (batchMatch===false) return result('batch-mismatch');
  return result(local.pendingSequence===null ? 'in-sync' : 'pending');
}

/**
 * Use a new grant and a dedicated private local directory. Reopen with the
 * same two independent keys after restart. Transport must be trusted.
 */
export function createSender(config) {
  return sender(config,true);
}

export function openSender(config) {
  return sender(config,false);
}

// Offline backup inspection must not open a write transaction or create a
// missing database. Close before returning even on a mismatched grant.
export function reconcileSender(config,cursor,options) {
  const reader = sender(config,false,true);
  try {
    return reader.reconcile(cursor,options);
  } finally { reader.close(); }
}

function sender({directory,project,agentId,privateKey,storageKey},create,readOnly=false) {
  if (!isAbsolute(directory) || !lstatSync(directory).isDirectory()
    || !text(project) || typeof agentId !== 'string' || !/^[0-9a-f]{32}$/.test(agentId)
    || privateKey?.type !== 'private' || privateKey.asymmetricKeyType !== 'ed25519'
    || !Buffer.isBuffer(storageKey) || storageKey.length!==32) throw Error('invalid-sender');
  const publicKey = createPublicKey(privateKey).export({format:'jwk'}).x;
  const context = Buffer.from(JSON.stringify(['chm-feedback-sender-v1',project,agentId,publicKey]));
  const scope = sha('chm-project-v1\0'+project);
  const path = join(directory,'sender.sqlite3');
  try {
    if (create) closeSync(openSync(path,'wx',0o600));
    const file = lstatSync(path);
    if (!file.isFile() || file.nlink!==1 || (!create && !file.size)) throw Error('sender-state');
  } catch {
    throw Error('sender-state');
  }
  const store = snapshots(path,vault(createSecretKey(storageKey),context),create,readOnly);
  function checkpoint() {
    const current = store.load();
    return {...status(current),agentId,scope,keyFingerprint:sha(Buffer.from(publicKey,'base64url')),
      // Legacy v1 snapshots have no lastDigest. Never manufacture one.
      lastDigest:current.lastDigest ?? null,lastTermination:current.lastTermination ?? null,
      pendingDigest:current.frame===null ? null : sha(message(JSON.parse(current.frame).payload))};
  }
  let closed = false;
  return {
    status:() => status(store.load()),
    checkpoint,
    reconcile:(cursor,options) => compare(checkpoint(),cursor,options),
    stage(input) {
      const current = store.load();
      if (current.frame!==null) throw Error('sender-pending');
      const sequence = current.last+1;
      if (!positive(sequence)) throw Error('sequence-exhausted');
      let payload;
      try {
        payload = JSON.stringify({schema_version:1,project,agent_id:agentId,sequence,report:input});
        if (Buffer.byteLength(payload)>65536) throw Error();
        validate(JSON.parse(payload).report);
      } catch {
        throw Error('invalid-report');
      }
      const signature = sign(null,message(payload),privateKey).toString('hex');
      const frame = JSON.stringify({payload,signature});
      if (Buffer.byteLength(frame)>131072) throw Error('invalid-report');
      const next = {last:current.last,frame,lastDigest:current.lastDigest,lastTermination:current.lastTermination};
      store.replace(current,next);
      return status(next);
    },
    async deliver(transport) {
      const current = store.load();
      if (current.frame===null) throw Error('sender-empty');
      const {payload} = JSON.parse(current.frame);
      const {report} = JSON.parse(payload);
      const session = sha(JSON.stringify(['chm-agent-session-v1',scope,agentId,
        report.producer,report.session_id]));
      const reply = await transport(current.frame);
      const hash = sha(message(payload));
      if (reply?.schema_version===1 && Object.hasOwn(reply,'termination')) {
        const end = reply.termination;
        if (!fields(reply,['schema_version','termination'])
          || !fields(end,['reason','sequence','agent_id','payload_digest'])
          || !stale(end.reason) || end.agent_id!==agentId || end.sequence!==current.last+1
          || end.payload_digest!==hash) throw Error('invalid-ack');
        store.replace(current,{last:end.sequence,lastDigest:hash,lastTermination:end.reason,frame:null});
        throw new DeliveryTerminated(end);
      }
      if (reply?.schema_version===1 && !Object.hasOwn(reply,'receipt')
        && ['evidence-full','agent-denied','invalid-input','scope-mismatch','sequence-gap',
          'stale-version','stale-binding','not-stale']
          .includes(reply.error)) throw Error(reply.error);
      const receipt = reply?.receipt;
      if (reply?.schema_version!==1 || Object.hasOwn(reply,'error')
        || receipt?.payload_digest!==hash || receipt.session_ref!==session
        || !Number.isSafeInteger(receipt.inserted) || receipt.inserted<0
        || receipt.inserted>report.observations.length) throw Error('invalid-ack');
      store.replace(current,{last:current.last+1,lastDigest:hash,lastTermination:null,frame:null});
      return receipt;
    },
    close() {
      if (!closed) store.close();
      closed = true;
    },
  };
}
