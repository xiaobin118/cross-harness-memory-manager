import { useEffect, useMemo, useRef, useState } from "react";
import Markdown from "react-markdown";
import {
  Alert, Button, Empty, Input, Spin, Table, Tag, Tooltip, Typography, type InputRef,
} from "antd";
import {
  ArrowLeft, ArrowUpFromLine, BookOpen, CheckCircle2, ChevronDown, ChevronLeft, ChevronRight,
  CodeXml, FileText, GitPullRequest, LockKeyhole, Search, Undo2,
} from "lucide-react";
import {
  clean, explain, names, same, short, wslLocation, type Client, type Context, type Diagnosis,
  type Endpoint, type Health, type Revision, type Root,
} from "./api";
import { Projection, Review } from "./Actions";

function SourcePath({ path }: { path: string }) {
  const guest = wslLocation(path);
  return guest ? <span title={path}><Tag>WSL · {guest.distro}</Tag>{guest.path}</span> : <>{path}</>;
}

export function RootTable({ roots, health }: { roots: Root[]; health: Health[] }) {
  const rows = roots.map(root => ({ ...root, ...health.find(h => h.root_id === root.id)! }));
  return <div className="page-scroll"><div className="page roots">
    <h1>根目录与扫描状态</h1>
    <p>上次成功时间来自采集记录。磁盘上的后续修改需要重新扫描。</p>
    <Table rowKey="id" dataSource={rows} pagination={false} columns={[
      { title: "来源", render: (_, root) => <span className="source">{names[root.harness]}</span>, width: 92 },
      { title: "登记路径 / 根目录 ID", render: (_, root) => <>
        <div className="break"><SourcePath path={root.path}/></div>
        <Typography.Text type="secondary" code copyable={{ text: root.id }}>{short(root.id)}</Typography.Text>
      </> },
      { title: "状态", render: (_, h) => clean(h) ? <Tag color="success">已扫描</Tag> :
        <Tag color="warning">{!h.scanned ? "未扫描" : h.dirty ? "待重扫" : h.gap ? "采集有缺口" : "待投递"}</Tag>, width: 124 },
      { title: "待投递", dataIndex: "pending", width: 90 },
      { title: "上次成功", render: (_, h) => h.last_success_at ?
        new Date(h.last_success_at * 1000).toLocaleString("zh-CN", { hour12: false }) : "暂无记录", width: 194 },
    ]}/>
  </div></div>;
}

export interface BrowserProps {
  initialMemory?: string;
  project: string;
  call: Client;
  roots: Root[];
  entries: Diagnosis[];
  endpoints: Endpoint[];
  conflictsOnly: boolean;
  busy: boolean;
  finish: (text: string, error?: boolean) => void;
}

export function title(entry: Diagnosis, sources: Endpoint[]) {
  const label = sources.find(e => e.file_name && e.harness === "dsh")?.file_name
    ?? sources.find(e => e.file_name)?.file_name;
  return (!entry.reasons.length && label) || short(entry.memory_id);
}

function reason(entry: Diagnosis) {
  if (entry.reasons.includes("restricted")) return "受限";
  if (entry.reasons.includes("open-conflict")) return "冲突";
  return entry.reasons.length ? "需复核" : "";
}

export function Browser(props: BrowserProps) {
  const { entries, conflictsOnly, project, call, endpoints, busy } = props;
  const input = useRef<InputRef>(null);
  const [text, setText] = useState("");
  const [query, setQuery] = useState("");
  const [id, setId] = useState<string | undefined>(props.initialMemory);
  const [hits, setHits] = useState<Revision[]>();
  const [error, setError] = useState("");

  const last = useRef<HTMLButtonElement | null>(null);
  const byMemory = useMemo(() => {
    const map = new Map<string, Endpoint[]>();
    for (const endpoint of endpoints) {
      const key = endpoint.memory_id;
      if (!map.has(key)) map.set(key, []);
      map.get(key)!.push(endpoint);
    }
    return map;
  }, [endpoints]);
  function back() {
    setId(undefined);
    requestAnimationFrame(() => last.current?.focus({ preventScroll: true }));
  }
  useEffect(() => {
    function focus(e: KeyboardEvent) {
      if (document.querySelector('[role="dialog"]') || e.defaultPrevented) return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k" && input.current && !conflictsOnly) {
        e.preventDefault();
        setId(undefined);
        requestAnimationFrame(() => input.current?.focus({ cursor: "all" }));
      } else if (id && e.key === "Escape") {
        back();
      }
    }
    window.addEventListener("keydown", focus);
    return () => window.removeEventListener("keydown", focus);
  }, [id, conflictsOnly]);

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

  const position = selected ? rows.indexOf(selected) : -1;
  const label = conflictsOnly ? "待处理的记忆" : query ? "搜索结果" : "项目记忆";
  const sourcesFor = (row: Diagnosis) => (byMemory.get(row.memory_id) ?? []).filter(e => same(e, row));
  const titles = new Map<string, number>();
  for (const row of rows) {
    const key = title(row, sourcesFor(row));
    titles.set(key, (titles.get(key) ?? 0) + 1);
  }
  return <>
    <div className="page-scroll" hidden={!!selected}>
      <div className="page library">
        <div className="line page-heading"><h1>{label}</h1>
          <span className="muted">{loading ? "检索中" : rows.length + " 条"}</span>
        </div>
        {!conflictsOnly && <Input className="search" value={text} placeholder="搜索项目记忆"
          ref={input} allowClear disabled={busy} aria-label="搜索项目记忆"
          prefix={<Search size={18}/>} suffix={text
            ? <Button type="text" size="small" onClick={search} aria-label="搜索">搜索</Button>
            : <kbd>Ctrl K</kbd>}
          onChange={e => {
            setText(e.target.value);
            if (!e.target.value && query) { setQuery(""); setId(undefined); }
          }} onPressEnter={search}/>}
        {query && query !== text && <div className="query-note break">当前结果来自「{query}」</div>}
        {error ? <Alert type="error" title="检索失败" description={error}/>
          : <Table<Diagnosis> className="entries" rowKey="memory_id" showHeader={false} loading={loading} dataSource={rows}
            pagination={rows.length > 40 ? { pageSize: 40, showSizeChanger: false, simple: true } : false}
            locale={{ emptyText: <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={
              query ? "没有匹配的记忆" : conflictsOnly ? "没有待审阅的冲突" : "项目为空 · 扫描根目录以导入记忆"
            }/> }}
            columns={[{ render: (_, entry) => {
              const sources = sourcesFor(entry);
              const source = [...new Set(sources.map(e => names[e.harness]))].join(" · ");
              const name = title(entry, sources);
              const flag = reason(entry);
              const Icon = flag === "受限" ? LockKeyhole : flag === "冲突" ? GitPullRequest : FileText;
              return <button type="button" className="entry" title={entry.memory_id}
                onClick={e => { last.current = e.currentTarget; setId(entry.memory_id); }}>
                <Icon size={18}/>
                <span className="entry-name"><bdi>{name}</bdi>
                  {(titles.get(name) ?? 0) > 1 && <code>{entry.memory_id.slice(0, 8)}</code>}
                </span>
                {flag && <span className="flag">{flag}</span>}
                <span className="entry-source">{source || "中央库"}</span>
                <span className="version">v{entry.version}</span>
                <ChevronRight size={15}/>
              </button>;
            } }]}/>}
      </div>
    </div>
    {selected && <div key={selected.memory_id} className="page-scroll reader">
      <div className="page article">
        <div className="row reader-nav">
          <Button type="text" icon={<ArrowLeft/>} onClick={back}>返回{label}</Button>
          <div className="line">
            <small>{position + 1} / {rows.length}</small>
            <Button type="text" disabled={position === 0} aria-label="上一条" icon={<ChevronLeft/>}
              onClick={() => setId(rows[position - 1].memory_id)}/>
            <Button type="text" disabled={position === rows.length - 1} aria-label="下一条" icon={<ChevronRight/>}
              onClick={() => setId(rows[position + 1].memory_id)}/>
          </div>
        </div>
        <Detail key={JSON.stringify([selected.version, selected.reasons])} {...props} entry={selected}/>
      </div>
    </div>}
  </>;
}

function Detail(props: BrowserProps & { entry: Diagnosis }) {
  const { call, entry, project, roots, endpoints, busy } = props;
  const [context, setContext] = useState<Context>();
  const [error, setError] = useState("");
  const [mode, setMode] = useState<"write" | "undo" | "review">();
  const sources = endpoints.filter(endpoint => same(endpoint, entry));
  const conflict = entry.reasons.includes("open-conflict");
  const deferred = entry.reasons.length > 0;
  const item = context?.items.find(i => same(i, entry));
  const targets = roots.filter(root => root.harness === "claude" && !wslLocation(root.path));

  useEffect(() => {
    let active = true;
    if (!deferred) call("context", { project, id: entry.memory_id, version: entry.version })
      .then(pack => { if (active) setContext(pack); })
      .catch(error => { if (active) setError(explain(error)); });
    return () => { active = false; };
  }, [call, deferred, project, entry]);

  const locked = entry.reasons.includes("restricted");
  const [raw, setRaw] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => { heading.current?.focus({ preventScroll: true }); }, []);
  return <>
    <div className="row detail-title">
      <div className="line file-heading">
        <FileText/><h2 tabIndex={-1} ref={heading}><bdi>{title(entry, sources)}</bdi></h2>
        <span className="version">v{entry.version}</span>
      </div>
      <div className="line actions">
        {item && <Tooltip title={raw ? "排版阅读" : "查看原文"}>
          <Button type="text" aria-label={raw ? "排版阅读" : "查看原文"} icon={raw ? <BookOpen/> : <CodeXml/>}
            onClick={() => setRaw(!raw)}/>
        </Tooltip>}
        {conflict ? <Button type="primary" icon={<GitPullRequest/>} disabled={busy}
          onClick={() => setMode("review")}>审阅冲突</Button> : !locked && <>
          <Tooltip title="撤销回写"><Button type="text" aria-label="撤销回写" icon={<Undo2/>}
            disabled={busy || deferred} onClick={() => setMode("undo")}/></Tooltip>
          <Tooltip title={!targets.length ? "请使用 CLI 在当前项目登记独立的 Claude 根目录" : undefined}>
            <Button type="primary" icon={<ArrowUpFromLine/>}
              disabled={busy || !item || !targets.length} onClick={() => setMode("write")}>预览回写</Button>
          </Tooltip>
        </>}
      </div>
    </div>
    <article className="document">
    {deferred ? <Alert showIcon type={conflict ? "warning" : "info"}
      title={entry.reasons.map(explain).join(" · ")} />
      : error ? <Alert type="error" title={error} showIcon/>
      : !context ? <Spin/>
      : item ? <>
        {!!item.capture_warnings?.length && <Alert showIcon type="warning" title={item.capture_warnings.map(explain).join(" · ")}/>}
        <div className="context">
          {raw ? <pre>{item.body || "（空正文）"}</pre> :
            <Markdown skipHtml components={{
              a: ({ children }) => <span>{children}</span>,
              img: ({ alt }) => <span>{alt ? "[图片 · " + alt + "]" : "[图片]"}</span>,
            }}>{item.body || "（空正文）"}</Markdown>}
        </div>
      </> : <Alert type="warning" showIcon title={context.truncated ?
        "正文超出 CLI 预览预算（16 KiB），请使用 CLI 调整 --max-bytes。" :
        context.warnings.flatMap(w => w.reasons).map(explain).join(" · ") || "未返回此版本的正文"}/>}

    </article>
    <section className="sources">
      <div className="row source-heading">
        <h3>来源与加载状态</h3>
        <div className="identity">
          <Typography.Text copyable={{ text: entry.memory_id }}>
            <Tooltip title={entry.memory_id}>记忆 ID <code>{entry.memory_id}</code></Tooltip>
          </Typography.Text>
        </div>
      </div>
      {sources.length === 0 && <p className="muted">暂无可核验的来源记录</p>}
      {sources.map(endpoint =>
        <Source key={endpoint.source_id} endpoint={endpoint} roots={roots}
          origin={item?.source_id === endpoint.source_id}/>)}
    </section>
    {mode === "review" && <Review {...props} sources={sources} close={() => setMode(undefined)}/>}
    {(mode === "write" || mode === "undo") &&
      <Projection {...props} targets={targets} mode={mode} close={() => setMode(undefined)}/>}
  </>;
}

function Source({ endpoint: e, roots, origin }: { endpoint: Endpoint; roots: Root[]; origin: boolean }) {
  const path = roots.find(root => root.id === e.root_id)?.path;
  const states = [
    ["文件发布", e.file_published], ["会话加载", e.session_loaded], ["工具读取", e.tool_read],
  ];
  const known = states.filter(([, status]) => status !== "unknown");
  return <details className="endpoint">
    <summary>
      <span className="source">{names[e.harness]}</span>
      {origin && <small>正文来源</small>}
      <span className="signal">
        {known.length ? known.map(([label, status]) =>
          <span key={label} className="confirmed"><CheckCircle2 size={14}/>{label}{status === "confirmed" ? "已确认" : "已报告"}</span>
        ) : "暂无使用记录"}
      </span>
      <ChevronDown size={16}/>
    </summary>
    <div className="endpoint-info">
      {path && <div className="break root-path"><SourcePath path={path}/></div>}
      <div className="line source-id"><span>来源 ID</span>
        <Typography.Text copyable>{e.source_id}</Typography.Text>
      </div>
      <small>绑定位置 {e.binding_position}　·　{e.recorded_sessions} 个会话　·　{e.authenticated_sessions} 个已认证</small>
      <div className="indicators">
        {states.map(([label, status]) => <span key={label}>{label}　{status === "confirmed" ? "已确认" :
          status === "reported" ? "已报告" : "未知"}</span>)}
      </div>
    </div>
  </details>;
}
