// Single ephemeral Codex app-server thread for an isolated synthetic lab.
// Only accept a loopback provider. Never forward raw protocol errors or stderr.
import {spawn} from 'node:child_process';
import {writeFile} from 'node:fs/promises';
import {isAbsolute,join} from 'node:path';
import {createInterface} from 'node:readline';
import {config,defaultCli} from './codex.mjs';
import {run} from './common.mjs';

export async function withThread({env,project,url,tool,onCall},callback) {
  const deferred = tool?.type === 'namespace' && tool.name === 'chm'
    && Array.isArray(tool.tools) && tool.tools.length === 1;
  const fn = deferred ? tool.tools[0] : tool;
  const allowed = fn?.name === 'chm_read' && !('namespace' in fn)
    && (deferred ? fn.type === 'function' && fn.deferLoading === true
      : !('deferLoading' in fn) && !('type' in fn));
  if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(url) || (tool !== null && !allowed)
      || !env?.HOME || !isAbsolute(env.HOME) || !isAbsolute(project)
      || env.USERPROFILE !== env.HOME || env.USERPROFILE === process.env.USERPROFILE
      || env.GIT_CONFIG_NOSYSTEM !== '1' || env.HTTPS_PROXY !== 'http://127.0.0.1:1'
      || Object.keys(env).some(k => /(^OPENAI_|_API_KEY$|_TOKEN$)/i.test(k))
      || env.CODEX_HOME !== join(env.HOME,'.codex') || env === process.env
      || env.CODEX_HOME === process.env.CODEX_HOME || env.HOME === process.env.HOME) {
    throw Error('invalid probe');
  }
  const dynamicTools = tool ? [deferred ? tool : {type:'function',...tool}] : [];
  const cli = defaultCli();
  const [exe,...prefix] = cli.endsWith('.js') ? [process.execPath,cli] : [cli];
  const opts = {env,cwd:project,windowsHide:true};
  const info = await run(exe,[...prefix,'--version'],{...opts,timeout:10000})
    .catch(() => { throw Error('version'); });
  const version = info.stdout.trim().match(/^codex-cli (\d+\.\d+\.\d+)$/)?.[1];
  if (info.code !== 0 || !version) throw Error('version');
  await writeFile(join(env.CODEX_HOME,'config.toml'),config(url,false,false,0),{flag:'wx'})
    .catch(() => { throw Error('probe config'); });
  const child = spawn(exe,[...prefix,'app-server','--strict-config','--stdio'],
    {...opts,stdio:['pipe','pipe','ignore']});
  const closed = new Promise(resolve => child.once('close',resolve));
  const failure = Promise.withResolvers();
  const fail = stage => failure.reject(Error('codex probe: '+stage));
  const timer = setTimeout(() => fail('timeout'),90000);
  child.on('error',() => fail('process'));
  child.stdin.on('error',() => fail('stdin'));
  let bytes = 0;
  child.stdout.on('data',chunk => {
    bytes += chunk.length;
    if (bytes > 16*1024*1024) fail('output limit');
  });
  const lines = createInterface({input:child.stdout,crlfDelay:Infinity});
  lines.on('error',() => fail('stdout'));
  lines.on('close',() => fail('exit'));

  let pending,active,threadId,seq = 0;
  const validId = value => typeof value === 'string' && value.trim().length > 0;
  function send(message) {
    child.stdin.write(JSON.stringify(message)+'\n');
  }
  function request(method,params) {
    if (pending) throw Error('concurrent RPC');
    pending = {...Promise.withResolvers(),id:++seq,method};
    send({id:seq,method,params});
    return Promise.race([pending.promise,failure.promise]);
  }
  async function receive({id,method,params,result,error}) {
    if (id != null && !method) {
      if (pending?.id !== id) return fail('response id');
      if (error) return fail(pending.method);
      pending.resolve(result);
      pending = undefined;
    } else if (id != null) {
      if (!tool || method !== 'item/tool/call' || !validId(active?.id) || active.completed || active.compact
          || params.threadId !== threadId || params.turnId !== active.id
          || params.tool !== 'chm_read' || (deferred ? params.namespace !== 'chm' : params.namespace != null)) {
        return fail('unexpected call');
      }
      const turn = active;
      const output = await onCall(params);
      if (active !== turn || turn.completed) return fail('late tool result');
      send({id,result:output});
    } else if (params?.threadId === threadId && active) {
      if (method === 'turn/started') {
        if (active.id || !validId(params.turn?.id)) return fail('turn id');
        active.id = params.turn.id;
      }
      if (method === 'item/completed' && validId(active.id) && params.item.type === 'contextCompaction'
          && active.id === params.turnId) active.compacted = true;
      if (method === 'turn/completed') {
        if (!validId(active.id) || active.completed || params.turn.id !== active.id || params.turn.status !== 'completed'
            || (active.compact && !active.compacted)) return fail('turn failed');
        active.completed = true;
        active.resolve();
      }
    }
  }
  lines.on('line',line => {
    try { receive(JSON.parse(line)).catch(() => fail('dispatch')); }
    catch { fail('invalid JSON'); }
  });
  async function perform(compact,input) {
    if (active) throw Error('concurrent turns');
    active = {...Promise.withResolvers(),compact};
    const result = compact
      ? await request('thread/compact/start',{threadId})
      : await request('turn/start',{threadId,input});
    await Promise.race([active.promise,failure.promise]);
    if (!compact && result.turn.id !== active.id) throw Error('wrong turn');
    active = undefined;
  }
  try {
    await request('initialize',{clientInfo:{name:'chm_probe',version:'1.0.0'},
      capabilities:{experimentalApi:true}});
    send({method:'initialized'});
    const {thread} = await request('thread/start',{cwd:project,ephemeral:true,
      dynamicTools,sandbox:'read-only',approvalPolicy:'never'});
    if (!validId(thread?.id)) throw Error('missing thread');
    threadId = thread.id;
    const turn = (prompt,context) => perform(false,(context ? [prompt,context] : [prompt])
      .map(text => ({type:'text',text,text_elements:[]})));
    return await Promise.race([failure.promise,callback({
      turn,compact:() => perform(true),threadId,version,
    })]);
  } finally {
    active = undefined;
    clearTimeout(timer);
    child.stdin.end();
    const kill = setTimeout(() => {
      child.kill('SIGKILL');
      child.stdout.destroy();
      child.stdin.destroy();
    },1500);
    await closed;
    clearTimeout(kill);
  }
}
