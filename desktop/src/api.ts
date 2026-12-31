import { invoke } from "@tauri-apps/api/core";

export type Harness = "dsh" | "claude" | "codex";
export interface Root {
  id: string;
  harness: Harness;
  path: string;
  project: string;
}
export interface Health {
  root_id: string;
  scanned: boolean;
  dirty: boolean;
  gap: boolean;
  pending: number;
  last_success_at: number | null;
}
export interface Revision {
  memory_id: string;
  version: number;
}
export interface Diagnosis extends Revision {
  reasons: string[];
}
export interface Endpoint extends Revision {
  file_name?: string;
  source_id: string;
  root_id: string;
  harness: Harness;
  binding_position: number;
  file_published: "confirmed" | "unknown";
  session_loaded: "reported" | "unknown";
  tool_read: "reported" | "unknown";
  recorded_sessions: number;
  authenticated_sessions: number;
}
export interface Observation extends Revision {
  source_id: string;
  binding_position: number;
  kind: "session-loaded" | "tool-read";
  recorded_at: number;
  session: number;
  signed: boolean;
  current: boolean;
}
interface TaskSource extends Revision {
  source_id: string;
}
export interface TaskActivity {
  request_observed: boolean;
  task_id: string;
  recorded_at: number;
  consumer: Harness;
  status: string;
  items: (TaskSource & {
    harness: Harness;
    scope: "project" | "global";
    level: "hint" | "body" | "checklist";
  })[];
  assessment: {
    observed: boolean;
    adoption: (TaskSource & { verdict: "matched" | "contradicted" | "unknown" })[];
    outcome: "accepted" | "mismatch" | "failed";
    attempts: 1 | 2;
  } | null;
}
export interface Context {
  items: (Revision & { body: string; source_id: string; capture_warnings?: string[] })[];
  warnings: Diagnosis[];
  truncated: boolean;
}
export interface Candidate extends Revision {
  dormant: boolean;
  pinned: boolean;
  importance: number;
  inactive_days: number;
  tool_sessions: number;
  last_tool_read_at: number | null;
}
export interface Curation {
  items: Candidate[];
  as_of: number;
  feedback_ranking: boolean;
  forget_after_days: number | null;
  policy_token: string;
  mapped: boolean;
  pin_count: number;
  engines: { lexical: boolean; semantic: boolean };
}
export type Engine = "basic" | "lexical" | "semantic";
export interface Analysis {
  mode: Engine;
  items: (Revision & { summary: string; stale_reasons: string[] })[];
  pairs: {
    left: Revision; right: Revision; kind: Engine | "exact";
    similarity: number; check_numbers?: boolean; check_negation?: boolean;
  }[];
}
export interface Conflict extends Revision {
  conflict_id: string;
  source_ids: string[];
  token: string;
}
export interface Plan extends Revision {
  plan_id: string;
  path: string;
  root_id: string;
  action: "create" | "replace" | "unchanged" | "remove";
  undo_of: string | null;
}
export interface Diff {
  plan: Plan;
  before: string | null;
  after: string | null;
}
export interface Publication extends Revision {
  kind: string;
  position: number;
  operation_id?: string;
  changed?: boolean;
}
type Scoped = { project: string };
type Id = { id: string };
export interface WslLocation {
  distribution: string;
  workspace: string;
  home: string;
  claude: string;
}
export interface WslInventory {
  candidates: (Omit<Root, "project"> & {
    access: "read-only" | "inventory-only" | "sealed";
    supported: number;
    inventory_only: number;
  })[];
  warnings: [string, string][];
  truncated: boolean;
}

// Each entry describes the arguments and JSON payload of one Rust request.
interface Commands {
  roots: [{ summary?: boolean }, { roots: Root[]; empty_projects?: string[] }];
  wslList: [object, { distributions: string[] }];
  wslDiscover: [{ location: WslLocation }, { discovery: WslInventory; configured: boolean }];
  initSystemKey: [object, { initialized: boolean }];
  wslEnroll: [Scoped & { location: WslLocation; accept: string[] },
    { management: { scan: { gaps: unknown[] }; items: Diagnosis[] } }];
  health: [Scoped, { items: Health[] }];
  search: [Scoped & { query: string }, { memories: Revision[] }];
  status: [Scoped & { names?: boolean }, { items: Endpoint[] }];
  activity: [Scoped, { items: TaskActivity[] }];
  evidence: [Scoped, { items: Observation[] }];
  diagnose: [Scoped, { items: Diagnosis[] }];
  curate: [Scoped, { curation: Curation }];
  policy: [Scoped & { expected: string; edit: string }, { saved: boolean }];
  analyze: [Scoped & { items: (Id & { version: number })[]; engine: Engine }, Context | { analysis: Analysis }];
  scan: [Scoped, { items: Revision[]; gaps: string[] }];
  context: [Scoped & Id & { version: number }, Context];
  conflicts: [object, { conflicts: Conflict[] }];
  review: [Id, { conflict: Conflict }];
  resolve: [Id & { token: string; source: string | null }, { receipt: { version: number } }];
  bind: [Id & { root: string }, { binding: { binding_id: string } }];
  plan: [Id, { plan: Plan }];
  diff: [Id, { diff: Diff }];
  discardPreview: [Id, null];
  apply: [Id, { receipt: { changed: boolean; operation_id: string } }];
  undo: [Id, { plan: Plan }];
  audit: [object, { events: Publication[] }];
}

export function client(dir: string) {
  return <K extends keyof Commands>(kind: K, args: Commands[K][0]) =>
    invoke<Commands[K][1]>("run", { dir, request: { kind, ...args } });
}

export type Client = ReturnType<typeof client>;
export const selectState = (windowsSource = false) => invoke<string | null>("select_state", { windowsSource });

// Display only. The native session owns routing and receives the picker path unchanged.
export function wslLocation(dir: string) {
  const match = /^\\\\(?:\?\\UNC\\)?(?:wsl\.localhost|wsl\$)\\([^\\]+)\\(.*)$/i.exec(dir.replaceAll("/", "\\"));
  return match && { distro: match[1], path: "/" + match[2].replaceAll("\\", "/") };
}

export const names = { dsh: "DSH", claude: "Claude", codex: "Codex" };
const noFallback = "不会改用 Windows 版 CHM。";
const messages: Record<string, string> = {
  "windows-library-required": "接入 WSL 来源时，请选择 Windows 本地的 CHM 状态目录，可使用空文件夹。",
  "invalid-arguments": "当前 CHM 不支持此命令，请升级对应环境的 CLI。",
  "policy-changed": "召回设置已被其他人修改。请刷新后再次核对。",
  "capture-not-clean": "请先扫描并处理采集缺口，再分析正文。",
  "analysis-incomplete": "所选记忆无法完整读取，请检查来源或缩小选择范围。",
  "analysis-unavailable": "本地分析未完成。请检查 Python 环境、模型文件和记忆版本，或减少选择的条数。",
  "wsl-unavailable": "无法启动 WSL，请检查 WSL 和所选发行版是否可用。" + noFallback,
  "wsl-cli-unavailable": "无法运行 Linux 版 CHM。请检查该发行版默认用户的 ~/.local/bin/chm 是否存在并具有执行权限。" + noFallback,
  "wsl-invalid-path": "WSL 路径无效，请在目录选择器中输入完整的 WSL 共享路径。" + noFallback,
  "wsl-state-unavailable": "无法打开 WSL 状态目录，请检查目录是否存在以及默认用户的访问权限。" + noFallback,
  "cli-unavailable": "找不到随应用安装的 CHM，请重新构建或安装桌面端。",
  "cli-protocol": "无法识别命令行返回的数据，请检查 CHM 版本。",
  "library-changed": "状态目录不可用，请重新打开。",
  "preview-required": "预览已失效，请重新生成计划。",
  "invalid-input": "请检查状态目录、项目或输入内容。",
  "scope-mismatch": "目标已由其他记忆占用，或来源与项目不匹配。",
  "stale-version": "版本冲突，记忆或目标已变化。请重新扫描并审阅冲突。",
  "stale-binding": "来源已变化，请刷新后重新选择。",
  "projection-denied": "策略禁止此次回写。",
  "database-incompatible": "数据库版本不兼容，请核对备份和 CHM 版本。",
  "database": "数据库操作失败，请检查目录权限及其他进程。",
  "key-unavailable": "密钥不可用。使用管道密钥的库请通过 CLI 操作。",
  "key-locked": "请先解锁系统凭据库。",
  "root-unavailable": "根目录不可用，请检查目录和访问权限。",
  "item-missing": "条目已不存在，请刷新项目。",
  "unsafe-path": "检测到不安全或不受支持的文件路径。",
  "io": "文件读写失败，请检查文件占用和访问权限。",
  "open-conflict": "存在待审阅的冲突",
  "restricted": "受限内容，仅可查看元数据",
  "unverified-source": "无法验证直接来源",
  "missing": "来源文件缺失",
  "unreadable": "来源无法解析",
  "review": "来源待复核",
  "pending-input": "仍有待投递记录",
  "prepared": "存在未完成的写入，请检查 CLI 恢复状态",
  "capture-unscanned": "根目录尚未扫描",
  "capture-gap": "采集有缺口",
  "capture-dirty": "来源需要重新扫描",
  "capture-pending": "仍有待投递记录",
};
export const explain = (error: unknown) => messages[String(error)] ?? String(error);
export const short = (id: string) => id.length > 21 ? id.slice(0, 11) + "…" + id.slice(-7) : id;
export function compactPath(path: string, count = 3) {
  if (path.length <= 64) return path;
  const separator = path.includes("\\") ? "\\" : "/";
  const segments = path.split(separator);
  return segments.length <= count ? path : ["…", ...segments.slice(-count)].join(separator);
}
export const same = (a: Revision, b: Revision) => a.memory_id === b.memory_id && a.version === b.version;
export const clean = (h: Health) => h.scanned && !h.dirty && !h.gap && !h.pending;
