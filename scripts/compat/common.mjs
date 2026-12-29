// Local-only, opt-in compatibility probes. The harness child receives a new
// project and home, never the parent process's provider or auth environment.
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {mkdir, mkdtemp, realpath, rm} from 'node:fs/promises';
import {createServer} from 'node:http';
import {tmpdir} from 'node:os';
import {join} from 'node:path';

export async function isolated(name, callback) {
  if (!/^[a-z0-9-]+$/i.test(name)) throw Error('invalid probe name');
  const dir = await mkdtemp(join(await realpath(tmpdir()), 'chm-' + name + '-'));
  try {
    const home = join(dir, 'home');
    const project = join(dir, 'project');
    const temp = join(dir, 'tmp');
    const paths = {
      HOME:home, USERPROFILE:home, TMPDIR:temp, TEMP:temp, TMP:temp,
      APPDATA:join(home,'roaming'), LOCALAPPDATA:join(home,'local'),
      XDG_CONFIG_HOME:join(home,'config'), XDG_CACHE_HOME:join(home,'cache'),
      XDG_STATE_HOME:join(home,'state'), XDG_DATA_HOME:join(home,'data'),
      CODEX_HOME:join(home,'.codex'), CLAUDE_CONFIG_DIR:join(home,'.claude'),
      DSH_HOME:join(home,'.dsh'), DSH_AGENTS_HOME:join(home,'agents'),
    };
    for (const path of new Set([project,...Object.values(paths)])) {
      await mkdir(path,{recursive:true,mode:0o700});
    }
    const env = {
      ...paths, GIT_CONFIG_NOSYSTEM:'1', GIT_CONFIG_GLOBAL:join(home,'.gitconfig'),
      GIT_TERMINAL_PROMPT:'0', LANG:'C.UTF-8', NO_COLOR:'1', TERM:'dumb',
      HTTP_PROXY:'http://127.0.0.1:1', HTTPS_PROXY:'http://127.0.0.1:1',
      NO_PROXY:'127.0.0.1,localhost', DISABLE_TELEMETRY:'1',
      DISABLE_ERROR_REPORTING:'1', DISABLE_AUTOUPDATER:'1',
      CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC:'1',
    };
    for (const key of ['PATH','SystemRoot','WINDIR','ComSpec','PATHEXT','ProgramFiles']) {
      if (process.env[key]) env[key]=process.env[key];
    }
    return await callback({dir,home,project,env});
  } finally {
    // Only remove the freshly allocated directory. Never follow child links.
    await rm(dir,{recursive:true,force:true,maxRetries:5,retryDelay:150});
  }
}

export async function run(exe,args,{env,cwd,timeout=60000,input=''}) {
  if (!env?.HOME || !cwd) throw Error('isolated environment required');
  const child=spawn(exe,args,{env,cwd,windowsHide:true,stdio:'pipe'});
  const stdout=[],stderr=[];
  let size=0, failure;
  const stop = reason => {
    if (failure) return;
    failure = reason;
    child.kill('SIGKILL');
    // A launcher can exit while a descendant still owns a copy of the pipe.
    // Close our ends too so waiting for 'close' remains bounded.
    for (const stream of child.stdio) stream?.destroy();
  };
  for (const [stream,chunks] of [[child.stdout,stdout],[child.stderr,stderr]]) {
    stream.on('data', chunk => {
      size+=chunk.length;
      if (size>4*1024*1024) stop('probe output limit');
      else chunks.push(chunk);
    });
  }
  child.stdin.on('error',()=>{}); // early exit can close stdin
  child.stdin.end(input);
  const timer=setTimeout(()=>stop('probe timeout'),timeout);
  try {
    const [code]=await once(child,'close');
    if (failure) throw Error(failure);
    return {code,stdout:Buffer.concat(stdout).toString(),stderr:Buffer.concat(stderr).toString()};
  } finally { clearTimeout(timer); }
}

export async function modelServer(handler, callback) {
  let failed=false;
  const server=createServer(async (req,res)=>{
    try {
      if (req.headers.host !== '127.0.0.1:'+server.address().port) {
        res.writeHead(403).end();
        return;
      }
      const chunks=[];
      let size=0;
      for await (const chunk of req) {
        size+=chunk.length;
        if (size>8*1024*1024) throw Error('probe request limit');
        chunks.push(chunk);
      }
      await handler(req,res,Buffer.concat(chunks).toString());
    } catch {
      failed=true;
      if (!res.headersSent) res.writeHead(500);
      res.end();
    }
  });
  server.listen(0,'127.0.0.1');
  await once(server,'listening');
  try {
    const result=await callback('http://127.0.0.1:'+server.address().port);
    if (failed) throw Error('probe request failed');
    return result;
  } finally {
    server.close();
    server.closeAllConnections();
  }
}
