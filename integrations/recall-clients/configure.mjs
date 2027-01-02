// Print a fragment for manual review and merge. Never edit either host's
// configuration or enable a hook on the operator's behalf.
import {fileURLToPath} from 'node:url';
import {localAbsolute} from './hook.mjs';

export function hookConfig(host, chm, state, ...options) {
  const activity = options.at(-1) === '--activity';
  if (activity) options.pop();
  if (options.length > 1) throw Error('invalid recall mode');
  const [mode] = options;
  const task = mode === '--task-codex' || mode === '--repair-checklist-codex';
  const entry = task ? 'task-context.mjs' : 'hook.mjs';
  const paths = [process.execPath, fileURLToPath(new URL(entry, import.meta.url)), chm, state];
  if (!['claude','codex'].includes(host) || !paths.every(localAbsolute)) {
    throw Error('invalid configuration');
  }
  if (mode !== undefined && mode !== '--profile' && (host !== 'codex' || (!task && mode !== '--layered-codex'))) {
    throw Error('invalid recall mode');
  }
  const command = paths.map(path => {
    if (process.platform === 'win32') path = path.replaceAll('\\','/');
    return "'" + path.replaceAll("'", "'\\''") + "'";
  }).join(' ');
  const handler = {type:'command',command,timeout:task ? 10 : 6};
  if (process.platform === 'win32') {
    const powershell = '& ' + paths.map(path => "'" + path.replaceAll("'", "''") + "'").join(' ');
    if (host === 'codex') handler.commandWindows = powershell;
    else Object.assign(handler,{shell:'powershell',command:powershell});
  }
  for (const flag of [mode,activity && '--activity-'+host].filter(Boolean)) {
    handler.command += ' ' + flag;
    if (handler.commandWindows) handler.commandWindows += ' ' + flag;
  }
  return {hooks:{UserPromptSubmit:[{hooks:[handler]}]}};
}

if (import.meta.main) {
  try {
    if (![5,6,7].includes(process.argv.length)) throw Error('usage');
    console.log(JSON.stringify(hookConfig(...process.argv.slice(2)),null,2));
  } catch {
    console.error('Usage: node configure.mjs <claude|codex> <absolute CHM executable> <absolute state directory> [--profile|--layered-codex|--task-codex|--repair-checklist-codex] [--activity]');
    process.exitCode = 1;
  }
}
