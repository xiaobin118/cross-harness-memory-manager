// For a trusted local manager process with access to CHM state. A signer
// without that access should pass frames through its own trusted relay.
import {execFile} from 'node:child_process';
import {isAbsolute} from 'node:path';

export function cliTransport(config) {
  return invoke(config,['evidence','submit']);
}

// Manager only. Never derive expectedDigest from the frame seen by the
// transport; pin it to the exact pending digest previously reviewed.
export function cliTerminationTransport(config,expectedDigest) {
  if (typeof expectedDigest!=='string' || !/^[0-9a-f]{64}$/.test(expectedDigest)) {
    throw Error('invalid-transport');
  }
  return invoke(config,['evidence','terminate','--expected-digest',expectedDigest]);
}

export async function readCliCursor(config,agentId) {
  if (typeof agentId!=='string' || !/^[0-9a-f]{32}$/.test(agentId)) throw Error('invalid-transport');
  const reply = await invoke(config,['agent','cursor','--agent',agentId])('');
  if (reply?.schema_version!==1 || !reply.cursor || Object.hasOwn(reply,'error')) {
    throw Error('cursor-unavailable');
  }
  return reply.cursor;
}

function invoke({exe,stateDir,project,env},command) {
  if (!isAbsolute(exe) || !isAbsolute(stateDir) || typeof project!=='string'
    || !project.trim() || project.includes('\0')) throw Error('invalid-transport');
  const args = ['--state-dir',stateDir,'--json','memory',...command,'--project='+project];
  const options = {cwd:stateDir,env,windowsHide:true,timeout:30000,killSignal:'SIGKILL',maxBuffer:8192};
  return frame => new Promise((resolve,reject) => {
    const fail = () => reject(Error('transport-failed'));
    try {
      const child = execFile(exe,args,options,(error,out,err) => {
        try {
          if (error && (error.code!==1 || error.killed || out)) return fail();
          const reply = JSON.parse(error ? err : out);
          if (error && typeof reply?.error!=='string') return fail();
          resolve(reply);
        } catch {
          fail();
        }
      });
      child.stdin.on('error',fail);
      child.stdin.end(frame);
    } catch {
      fail();
    }
  });
}
