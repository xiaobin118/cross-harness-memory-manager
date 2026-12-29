// For a trusted local manager process with access to CHM state. A signer
// without that access should pass frames through its own trusted relay.
import {execFile} from 'node:child_process';
import {isAbsolute} from 'node:path';

export function cliTransport({exe,stateDir,project,env}) {
  if (!isAbsolute(exe) || !isAbsolute(stateDir) || typeof project!=='string'
    || !project.trim() || project.includes('\0')) throw Error('invalid-transport');
  const args = ['--state-dir',stateDir,'--json','memory','evidence','submit','--project='+project];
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
