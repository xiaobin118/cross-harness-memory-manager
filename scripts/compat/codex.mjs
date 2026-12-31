// Launch fresh Codex CLI processes against a synthetic Responses endpoint.
// Only the first turn's model input is evidence of automatic loading.
import { randomUUID } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { delimiter, isAbsolute, join } from "node:path";
import { parseArgs } from "node:util";
import { isolated, modelServer, run } from "./common.mjs";
import { prepareFeedback } from "./signed-feedback.mjs";

export function defaultCli() {
  // Node cannot launch npm's Windows .cmd shim without a shell.
  if (process.platform === "win32") {
    for (const dir of (process.env.PATH ?? "").split(delimiter)) {
      if (!isAbsolute(dir) || !existsSync(join(dir, "codex.cmd"))) continue;
      const root = join(dir, "node_modules", "@openai", "codex");
      const arch = process.arch === "arm64" ? "aarch64" : "x86_64";
      const native = join(root, "node_modules", "@openai", "codex-win32-" + process.arch,
        "vendor", arch + "-pc-windows-msvc", "bin", "codex.exe");
      if (existsSync(native)) return native;
      const js = join(root, "bin", "codex.js");
      if (existsSync(js)) return js;
    }
  }
  return "codex";
}

function config(url, useMemories, hooks, projectDocMaxBytes) {
  return `model = "gpt-5.4"
model_provider = "probe"
cli_auth_credentials_store = "ephemeral"
mcp_oauth_credentials_store = "file"
approval_policy = "never"
sandbox_mode = "read-only"
web_search = "disabled"
allow_login_shell = false
check_for_update_on_startup = false
project_doc_max_bytes = ${projectDocMaxBytes}
[model_providers.probe]
name = "Local compatibility probe"
base_url = "${url}/v1"
wire_api = "responses"
requires_openai_auth = false
supports_websockets = false
request_max_retries = 0
stream_max_retries = 0
[analytics]
enabled = false
[feedback]
enabled = false
[otel]
exporter = "none"
metrics_exporter = "none"
trace_exporter = "none"
[features]
apps = false
plugins = false
hooks = ${hooks}
remote_models = false
shell_snapshot = false
shell_tool = false
skip_host_skill_discovery = true
external_agent_memory_import = false
${useMemories === undefined ? "" : "memories = true"}
[memories]
${useMemories === undefined ? "" : "use_memories = " + useMemories}
generate_memories = false
`;
}

function finish(res) {
  const message = {
    id: "msg_probe", type: "message", role: "assistant", status: "completed",
    content: [{ type: "output_text", text: "probe-ok", annotations: [] }],
  };
  res.writeHead(200, { "content-type": "text/event-stream" });
  for (const event of [
    { type: "response.created", response: { id: "resp_probe", status: "in_progress" } },
    { type: "response.output_item.done", output_index: 0, item: message },
    { type: "response.completed", response: { id: "resp_probe", status: "completed" } },
  ]) res.write(`event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`);
  res.end();
}

export async function codexSession({
  cli, project, env, enabled, prompt, hooks = false, args = [], projectDocMaxBytes = 0,
}, inspect) {
  // Only the isolated instruction probe opts in. Never interpolate caller text into TOML.
  if ((projectDocMaxBytes !== 0 && projectDocMaxBytes !== 1024)
      || typeof hooks !== "boolean" || (enabled !== undefined && typeof enabled !== "boolean")) {
    throw new Error("invalid probe config");
  }
  const launch = (args, opts) => cli.endsWith(".js")
    ? run(process.execPath, [cli, ...args], opts)
    : run(cli, args, opts);
  const codex = env.CODEX_HOME;
  const options = { env: { ...env, CODEX_HOME: codex }, cwd: project };
  const info = await launch(["--version"], options);
  const version = info.stdout.trim().match(/^codex-cli (\d+\.\d+\.\d+)$/)?.[1];
  if (info.code !== 0 || !version) throw new Error("version");

  let requests = 0;
  return modelServer((req, res, raw) => {
    if (req.method !== "POST" || req.url !== "/v1/responses") {
      res.writeHead(404).end();
      return;
    }
    requests++;
    inspect(JSON.parse(raw));
    finish(res);
  }, async (url) => {
    if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(url)) throw new Error("loopback");
    await writeFile(join(codex, "config.toml"), config(url, enabled, hooks, projectDocMaxBytes), { flag: "wx" });
    const result = await launch([
      "exec", "--strict-config", "--json", "--ephemeral",
      "--skip-git-repo-check", "--ignore-rules", ...args, prompt,
    ], options);
    if (result.code !== 0) throw new Error(requests ? "response" : "startup");
    const events = result.stdout.trim().split(/\r?\n/).map(line => JSON.parse(line));
    const id = events.find(event => event.type === "thread.started")?.thread_id;
    if (!id || requests !== 1 || !events.some(event => event.type === "turn.completed")) {
      throw new Error("turn");
    }
    return {id,version};
  });
}

async function probe(cli, enabled, chm) {
  return isolated("codex", async ({ dir, home, project, env }) => {
    const codex = join(home, ".codex");
    const memory = join(codex, "memories");
    await mkdir(memory, { recursive: true });
    await mkdir(join(project, ".git"), { recursive: true });
    const summary = "CHM-SUMMARY-" + randomUUID();
    const handbook = "CHM-BOOK-" + randomUUID();
    const files = [[join(memory, "memory_summary.md"), summary], [join(memory, "MEMORY.md"), handbook]];
    for (const [path, value] of files) await writeFile(path, value, { flag: "wx" });
    const submit = chm && await prepareFeedback(chm, {dir, project, env}, memory, "codex");
    const prompt = "Reply with probe-ok. Do not use tools. " + randomUUID();
    let summary_loaded = false;
    let summary_in_developer = false;
    let handbook_loaded = false;
    const session = await codexSession({cli, project, env, enabled, prompt}, ({instructions,input}) => {
      const contains = (role, text) => input.some(item =>
        item.role === role && JSON.stringify(item.content).includes(text));
      if (!contains("user", prompt)) throw new Error("turn");
      const context = JSON.stringify([instructions, input]);
      summary_loaded = context.includes(summary);
      summary_in_developer = contains("developer", summary);
      handbook_loaded = context.includes(handbook);
    });
    let files_unchanged = true;
    for (const [path, value] of files) {
      if (await readFile(path, "utf8") !== value) files_unchanged = false;
    }
    const evidence = { summary_loaded, summary_in_developer, handbook_loaded, files_unchanged };
    if (submit) evidence.feedback = await submit(evidence);
    return { ...session, evidence };
  });
}

if (import.meta.main) try {
  const {positionals, values:{chm}} = parseArgs({options:{chm:{type:"string"}}, allowPositionals:true});
  const cli = positionals[0] ?? defaultCli();
  if (positionals.length > 1 || (positionals.length && !isAbsolute(cli)) || chm === "") throw new Error("path");
  const defaults = await probe(cli);
  const control = await probe(cli, false);
  const enabled = await probe(cli, true, chm);
  const sessions = [defaults, control, enabled];
  const distinct_sessions = new Set(sessions.map(s => s.id)).size === sessions.length;
  // Defaults may change with the installation. Require the explicit on/off contrast.
  const passed = distinct_sessions && enabled.evidence.summary_in_developer
    && !control.evidence.summary_loaded
    && sessions.every(s => s.version === enabled.version && s.evidence.files_unchanged
      && !s.evidence.handbook_loaded);
  console.log(JSON.stringify({
    harness: "codex", version: enabled.version, distinct_sessions,
    defaults: defaults.evidence, control: control.evidence, enabled: enabled.evidence, passed,
  }));
  if (!passed) process.exitCode = 1;
} catch (error) {
  const stages = ["version", "loopback", "startup", "response", "turn", "path"];
  const stage = stages.includes(error.message) ? error.message : "probe";
  console.log(JSON.stringify({ harness: "codex", passed: false, stage }));
  process.exitCode = 1;
}
