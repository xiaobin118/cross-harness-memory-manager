// The only process boundary. Forward neither parent credentials nor raw diagnostics.
import {spawnSync} from 'node:child_process';
import {isAbsolute} from 'node:path';

const statuses = new Set([
  'no-match','unmapped','ambiguous','restricted','stale-version','capture-not-clean',
  'budget-exceeded','unavailable','invalid-config',
]);
export const isRecallStatus = value => statuses.has(value);

// A rooted Windows path without a drive inherits the workspace's drive.
// Pin the local volume for executable, state and host-provided cwd alike.
export function localAbsolute(value) {
  return typeof value === 'string' && !/[\r\n\0]/.test(value)
    && (process.platform === 'win32' ? /^[a-z]:[\\/]/i.test(value) : isAbsolute(value));
}

export function runRecall(chm,state,exec = spawnSync,{cwd,input,layered,expand}) {
  const env = {};
  for (const name of ['SystemRoot','WINDIR','TMP','TEMP','TMPDIR','LANG','LC_ALL']) {
    if (process.env[name]) env[name] = process.env[name];
  }
  const mode = expand ? ['--expand-codex',expand] : ['--query-stdin'];
  if (layered) mode.push('--layered-codex');
  let result;
  try {
    result = exec(chm, [
      '--state-dir',state,'--json','memory','recall','--cwd',cwd,
      ...mode,'--max-bytes',expand ? '262144' : '6144',
    ], {
      env, input, encoding:'utf8', windowsHide:true, timeout:3500,
      killSignal:'SIGKILL', maxBuffer:expand ? 262144 : 16384,
    });
  } catch {
    return {error:'unavailable'};
  }
  if (result?.error?.code === 'ETIMEDOUT') return {error:'timeout'};
  if (!result || result.error) return {error:'unavailable'};
  if (result.status !== 0) {
    try {
      const {schema_version,error} = JSON.parse(result.stderr);
      if (schema_version === 1 && (isRecallStatus(error) || [
        'database-incompatible','invalid-arguments','invalid-input','root-unavailable',
        'unsafe-path','snapshot-missing','database','io',
      ].includes(error))) return {error};
    } catch { /* Only stable codes may leave this boundary. */ }
    return {error:'unavailable'};
  }
  try {
    return {reply:JSON.parse(result.stdout)};
  } catch {
    return {error:'invalid-response'};
  }
}
