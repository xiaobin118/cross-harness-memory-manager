import { useEffect, useMemo, useRef, useState } from "react";
import {
  Alert, Button, Empty, Input, Spin, Table, Tag, Tooltip, Typography, type InputRef,
} from "antd";
import {
  ArrowUpFromLine, CheckCircle2, FileText, GitPullRequest, LockKeyhole,
  PanelRightOpen, Search, Undo2,
} from "lucide-react";
import {
  clean, compactPath, explain, names, same, short, type Client, type Context, type Diagnosis,
  type Endpoint, type Health, type Revision, type Root,
} from "./api";
import { Projection, Review } from "./Actions";

export function RootTable({ roots, health }: { roots: Root[]; health: Health[] }) {
  const rows = roots.map(root => ({ ...root, ...health.find(h => h.root_id === root.id)! }));
  return <div className="panel roots">
    <h2>根目录与扫描状态</h2>
    <p>上次成功时间来自采集记录。磁盘上的后续修改需要重新扫描。</p>
    <Table rowKey="id" dataSource={rows} pagination={false} columns={[
      { title: "来源", render: (_, root) => <span className="source">{names[root.harness]}</span>, width: 92 },
      { title: "登记路径 / 根目录 ID", render: (_, root) => <>
        <div className="break">{root.path}</div>
        <Typography.Text type="secondary" code copyable={{ text: root.id }}>{short(root.id)}</Typography.Text>
      </> },
      { title: "状态", render: (_, h) => clean(h) ? <Tag color="success">已扫描</Tag> :
        <Tag color="warning">{!h.scanned ? "未扫描" : h.dirty ? "待重扫" : h.gap ? "采集有缺口" : "待投递"}</Tag>, width: 124 },
      { title: "待投递", dataIndex: "pending", width: 90 },
      { title: "上次成功", render: (_, h) => h.last_success_at ?
        new Date(h.last_success_at * 1000).toLocaleString("zh-CN", { hour12: false }) : "暂无记录", width: 194 },
    ]}/>
  </div>;
}

export interface BrowserProps {
  project: string;
  call: Client;
  roots: Root[];
  entries: Diagnosis[];
  endpoints: Endpoint[];
  conflictsOnly: boolean;
  busy: boolean;
  finish: (text: string, error?: boolean) => void;
}

function Badge({ reasons }: Diagnosis) {
  if (reasons.includes("restricted")) return <Tag icon={<LockKeyhole size={12}/>}>受限</Tag>;
  if (reasons.includes("open-conflict")) return <Tag color="warning">冲突</Tag>;
  return reasons.length ? <Tag>需复核</Tag> : <Tag color="success">可预览</Tag>;
}

export function Browser(props: BrowserProps) {
  const { entries, conflictsOnly, project, call, endpoints, busy } = props;
  const input = useRef<InputRef>(null);
  const [text, setText] = useState("");
  const [query, setQuery] = useState("");
  const [id, setId] = useState<string>();
  const [hits, setHits] = useState<Revision[]>();
  const [error, setError] = useState("");

  useEffect(() => {
    function focus(e: KeyboardEvent) {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k" && input.current) {
        e.preventDefault();
        input.current.focus({ cursor: "all" });
      }
    }
    window.addEventListener("keydown", focus);
    return () => window.removeEventListener("keydown", focus);
  }, []);

  useEffect(() => {
    let active = true;
    setHits(undefined);
    setError("");
    if (query) call("search", { project, query }).then(({ memories }) => {
      if (active) setHits(memories);
    }).catch(error => { if (active) setError(explain(error)); });
    return () => { active = false; };
  }, [project, query, call, entries]);

  const index = useMemo(() => new Map(entries.map(entry => [entry.memory_id, entry])), [entries]);
  const rows = query ? hits?.map(hit => {
    const entry = index.get(hit.memory_id);
    return entry && same(entry, hit) ? entry : { ...hit, reasons: ["stale-version"] };
  }) ?? [] : entries;
  const selected = rows.find(row => row.memory_id === id);
  const loading = !!query && !hits && !error;
  function search() {
    setId(undefined);
    setQuery(text.trim() ? text : "");
  }

  return <div className="browser">
    <div className="panel results">
      <div className="search-panel">
        <div className="row"><h2>{conflictsOnly ? "待处理的记忆" : "项目记忆"}</h2>
          <span className="muted">{loading ? "检索中" : rows.length + " 条"}</span></div>
        {!conflictsOnly && <Input.Search value={text} placeholder="搜索项目记忆  ·  Ctrl K"
          ref={input} allowClear disabled={busy} aria-label="搜索项目记忆"
          enterButton={<Search aria-label="搜索"/>}
          onChange={e => {
            setText(e.target.value);
            if (!e.target.value && query) { setQuery(""); setId(undefined); }
          }} onSearch={search}/>}
        {query && <small className="break">检索词「{query}」</small>}
      </div>
      {error ? <Alert type="error" title="检索失败" description={error}/>
        : <Table<Diagnosis> size="small" rowKey="memory_id" loading={loading} dataSource={rows}
          pagination={rows.length > 40 ? { pageSize: 40, showSizeChanger: false, simple: true } : false}
          rowClassName={entry => entry.memory_id === id ? "chosen" : ""}
          onRow={entry => ({ onClick: () => setId(entry.memory_id) })}
          locale={{ emptyText: <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={
            query ? "没有匹配的记忆" : conflictsOnly ? "没有待审阅的冲突" : "项目为空 · 扫描根目录以导入记忆"
          }/> }}
          columns={[
            { title: "记忆 ID", render: (_, entry) => {
              const sources = new Set(endpoints.filter(e => same(e, entry)).map(e => names[e.harness]));
              return <button type="button" className="entry" title={entry.memory_id}
                aria-pressed={entry.memory_id === id} onClick={() => setId(entry.memory_id)}>
                <code>{short(entry.memory_id)}</code>
                <span className="line"><span>{[...sources].join(" · ") || "中央库"}</span><Badge {...entry}/></span>
              </button>;
            } },
            { title: "版本", width: 68, render: (_, entry) => <code>v{entry.version}</code> },
          ]}/>}
    </div>
    <div className="panel detail">
      {selected ? <Detail key={selected.memory_id + selected.version + selected.reasons.join()} {...props} entry={selected}/>
        : <div className="center"><Empty image={<PanelRightOpen size={52} strokeWidth={1.3}/>}
          imageStyle={{ height: 52, color: "#8caca7" }} description={conflictsOnly ?
            "选择左侧记忆，审阅来源分歧" : "选择左侧记忆，查看来源和上下文"}/></div>}
    </div>
  </div>;
}

function Detail(props: BrowserProps & { entry: Diagnosis }) {
  const { call, entry, project, roots, endpoints, busy } = props;
  const [context, setContext] = useState<Context>();
  const [error, setError] = useState("");
  const [mode, setMode] = useState<"write" | "undo" | "review">();
  const sources = endpoints.filter(endpoint => same(endpoint, entry));
  const conflict = entry.reasons.includes("open-conflict");
  const deferred = entry.reasons.length > 0;
  // An owned target may be absent after a canceled first preview or undo.
  // Keep context blocked. Only the CLI can admit a new projection for it.
  const missing = entry.reasons.length === 1 && entry.reasons[0] === "missing";
  const item = context?.items.find(i => same(i, entry));
  const targets = roots.filter(root => root.harness === "claude");

  useEffect(() => {
    let active = true;
    if (!deferred) call("context", { project, id: entry.memory_id, version: entry.version })
      .then(pack => { if (active) setContext(pack); })
      .catch(error => { if (active) setError(explain(error)); });
    return () => { active = false; };
  }, [call, deferred, project, entry]);

  const locked = entry.reasons.includes("restricted");
  return <>
    <div className="row detail-title">
      <div className="line"><h2>记忆详情</h2><Tag>v{entry.version}</Tag></div>
      <div className="line">
        {conflict ? <Button type="primary" icon={<GitPullRequest/>} disabled={busy}
          onClick={() => setMode("review")}>审阅冲突</Button> : !locked && <>
          <Button icon={<Undo2/>} disabled={busy || (deferred && !missing)} onClick={() => setMode("undo")}>撤销回写</Button>
          <Tooltip title={!targets.length ? "请使用 CLI 在当前项目登记独立的 Claude 根目录" : undefined}>
            <Button type="primary" icon={<ArrowUpFromLine/>}
              disabled={busy || (!item && !missing) || !targets.length} onClick={() => setMode("write")}>预览回写</Button>
          </Tooltip>
        </>}
      </div>
    </div>
    <div className="identity"><span>记忆 ID</span><Typography.Text copyable>{entry.memory_id}</Typography.Text></div>
    <div className="section-title line"><FileText/>上下文预览</div>
    {deferred ? <Alert showIcon type={conflict ? "warning" : "info"}
      title={entry.reasons.map(explain).join(" · ")} />
      : error ? <Alert type="error" title={error} showIcon/>
      : !context ? <Spin/>
      : item ? <>
        {!!item.capture_warnings?.length && <Alert showIcon type="warning" title={item.capture_warnings.map(explain).join(" · ")}/>}
        <pre className="context">{item.body || "（空正文）"}</pre>
      </> : <Alert type="warning" showIcon title={context.truncated ?
        "正文超出 CLI 预览预算（16 KiB），请使用 CLI 调整 --max-bytes。" :
        context.warnings.flatMap(w => w.reasons).map(explain).join(" · ") || "未返回此版本的正文"}/>}

    <div className="row section-title">来源与加载状态<span className="hint">仅显示当前版本的记录</span></div>
    {sources.length === 0 && <Alert type="info" title="暂无可核验的来源记录"/>}
    {sources.map(endpoint =>
      <Source key={endpoint.source_id} endpoint={endpoint} roots={roots}
        origin={item?.source_id === endpoint.source_id}/>)}
    {mode === "review" && <Review {...props} sources={sources} close={() => setMode(undefined)}/>}
    {(mode === "write" || mode === "undo") &&
      <Projection {...props} targets={targets} mode={mode} close={() => setMode(undefined)}/>}
  </>;
}

function Source({ endpoint: e, roots, origin }: { endpoint: Endpoint; roots: Root[]; origin: boolean }) {
  const path = roots.find(root => root.id === e.root_id)?.path;
  return <section className="endpoint">
    <div className="row">
      <div className="line">
        <span className="source">{names[e.harness]}</span>
        {origin && <Tag color="cyan">正文来源</Tag>}
      </div>
      <small>{e.recorded_sessions} 个会话 · {e.authenticated_sessions} 个已认证</small>
    </div>
    {path && <Tooltip title={path}><div className="break root-path">{compactPath(path)}</div></Tooltip>}
    <div className="line source-id"><span>来源 ID</span>
      <Tooltip title={e.source_id}><Typography.Text copyable={{ text: e.source_id }}>{short(e.source_id)}</Typography.Text></Tooltip>
      <small>绑定位置 {e.binding_position}</small>
    </div>
    <div className="indicators">
      <Status label="文件发布" value={e.file_published}/>
      <Status label="会话加载" value={e.session_loaded}/>
      <Status label="工具读取" value={e.tool_read}/>
    </div>
  </section>;
}

function Status({ label, value }: { label: string; value: string }) {
  const known = value === "reported" || value === "confirmed";
  return <span className={known ? "confirmed" : ""}>
    {known && <CheckCircle2 size={14}/>}{label}
    <strong>{known ? value === "confirmed" ? "已确认" : "已报告" : "未知"}</strong>
  </span>;
}
