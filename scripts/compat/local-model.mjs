// Reuse the M12 offline service for synthetic tasks, without provider credentials.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {createHash} from 'node:crypto';
import {createReadStream} from 'node:fs';
import {createInterface} from 'node:readline';
import {fileURLToPath} from 'node:url';

export async function sha256(path) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  return hash.digest('hex');
}

export async function withLocalModel(paths,exe,model,callback) {
  const previous = process.cwd();
  const script = fileURLToPath(new URL('../utility/plan_server.py',import.meta.url));
  const child = spawn(process.platform === 'win32' ? 'python' : 'python3',
    ['-X','utf8','-B',script,exe,model],{env:paths.env,cwd:paths.dir,windowsHide:true,
      stdio:['pipe','pipe','inherit']});
  const closed = new Promise(resolve => child.once('close',resolve));
  child.on('error',() => child.stdout.destroy());
  child.stdin.on('error',() => child.stdout.destroy());
  const lines = createInterface({input:child.stdout,crlfDelay:Infinity})[Symbol.asyncIterator]();
  const next = async () => JSON.parse((await lines.next()).value);
  const ask = async body => {
    child.stdin.write(JSON.stringify(body)+'\n');
    return next();
  };
  try {
    assert.ok((await next()).ready);
    process.chdir(paths.project);
    return await callback(ask);
  } finally {
    process.chdir(previous);
    child.stdin.end();
    assert.equal(await closed,0);
  }
}
