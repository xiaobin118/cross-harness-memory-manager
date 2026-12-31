import { useEffect, useMemo, useState } from "react";
import { Alert, Button, Checkbox, Empty, Modal, Radio, Segmented, Select, Spin, Tooltip } from "antd";
import { ChevronDown, ListChecks, Moon, Pin, SlidersHorizontal } from "lucide-react";
import { explain, same, short, type Analysis, type Candidate, type Client, type Context,
  type Curation, type Endpoint, type Engine, type Revision } from "./api";
import { title } from "./Library";
import "./curator.css";

const engines = { basic: "基础检查", lexical: "词面分析", semantic: "语义分析" };
const policy = (view: Curation) => !view.feedback_ranking ? "off" : String(view.forget_after_days ?? "rank");
const describe = (value: string) => value === "off" ? "默认排序" : value === "rank" ? "反馈排序" : value + " 天休眠";
const keyOf = (row: Revision) => row.memory_id + "@" + row.version;

// Basic mode needs only the packaged CLI. Retain excerpts, never full context in component state.
function excerpts(pack: Context, now: number): Analysis {
  const today = new Date(now * 1000).toISOString().slice(0, 10);
  const pairs: Analysis["pairs"] = [];
  const items = pack.items.map(({ memory_id, version, body }, i) => {
    const ref = { memory_id, version };
    const lines = body.split(/\r?\n/).map(line => line.trim()).filter(Boolean);
    const stale_reasons: string[] = [];
    for (const line of lines) {
      const date = /^(?:valid-until|expires|有效期至)\s*[:：]\s*(\d{4}-\d{2}-\d{2})$/i.exec(line)?.[1];
      if (date && date < today && !Number.isNaN(Date.parse(date))
        && new Date(date).toISOString().slice(0, 10) === date) stale_reasons.push("past-validity-date");
      if (/^(?:status|状态)\s*[:：]\s*(?:deprecated|superseded|obsolete|已废弃|已过时)$/i.test(line))
        stale_reasons.push("marked-obsolete");
    }
    const prior = body.trim() ? pack.items.findIndex(item => item.body === body) : -1;
    if (prior >= 0 && prior < i) {
      const first = pack.items[prior];
      pairs.push({ left: { memory_id: first.memory_id, version: first.version }, right: ref, kind: "exact", similarity: 1 });
    }
    const line = lines.find(text => !text.startsWith("#")) ?? lines[0] ?? "";
    return { ...ref, stale_reasons, summary: Array.from(line).slice(0, 96).join("") };
  });
  return { mode: "basic", items, pairs };
}

function Results({ result, label }: { result: Analysis; label: (row: Revision) => string }) {
  return <div className="review-results">
    <p className="muted">{engines[result.mode]} · {result.items.length} 条记忆 · {result.pairs.length} 对相似内容</p>
    {result.pairs.length > 0 && <div className="comparison">
      {result.pairs.map(pair => <div key={keyOf(pair.left) + keyOf(pair.right)}>
        <div className="break"><bdi>{label(pair.left)}</bdi> 与 <bdi>{label(pair.right)}</bdi></div>
        <small>{pair.kind === "exact" ? "正文相同" : "相似度 " + pair.similarity.toFixed(3)}
          {pair.check_numbers && " · 数字不同"}{pair.check_negation && " · 否定词不同"}
          {pair.check_numbers || pair.check_negation ? " · 请核查冲突" : " · 请核对适用范围"}</small>
      </div>)}
    </div>}
    {result.items.map(item => <div key={keyOf(item)} className="excerpt">
      <strong className="break"><bdi>{label(item)}</bdi></strong>
      {!!item.stale_reasons.length && <span className="stale">可能过时 · {item.stale_reasons.includes("past-validity-date") ? "已过有效期" : "已标记废弃"}</span>}
      <p className="break">{item.summary || "没有可显示的文本"}</p>
    </div>)}
    <small>仅供复核。此次分析不会合并、删除、回写或更新使用时间。</small>
  </div>;
}

type Dialog = { kind: "settings" } | { kind: "pin"; row: Candidate } | { kind: "analyze" };
interface Props {
  project: string;
  call: Client;
  endpoints: Endpoint[];
  busy: boolean;
  healthy: boolean;
}

export function Curator({ project, call, endpoints, busy, healthy }: Props) {
  const [view, setView] = useState<Curation>();
  const [generation, setGeneration] = useState(0);
  const [failure, setFailure] = useState("");
  const [success, setSuccess] = useState("");
  const [tab, setTab] = useState("all");
  const [chosen, setChosen] = useState<string[]>([]);
  const [dialog, setDialog] = useState<Dialog>();
  const [edit, setEdit] = useState("");
  const [engine, setEngine] = useState<Engine>("basic");
  const [working, setWorking] = useState(false);
  const [error, setError] = useState("");
  const [result, setResult] = useState<Analysis>();
  useEffect(() => {
    let active = true;
    setFailure("");
    call("curate", { project }).then(({ curation }) => {
      if (!active) return;
      if (!curation.policy_token || !curation.engines) throw "invalid-arguments";
      setView(curation);
    }).catch(e => { if (active) setFailure(explain(e)); });
    return () => { active = false; };
  }, [call, project, generation]);

  const labels = useMemo(() => {
    const sources = new Map<string, Endpoint[]>();
    for (const endpoint of endpoints) {
      const key = keyOf(endpoint);
      if (!sources.has(key)) sources.set(key, []);
      sources.get(key)!.push(endpoint);
    }
    return new Map(view?.items.map(item => [keyOf(item), title({ ...item, reasons: [] }, sources.get(keyOf(item)) ?? [])]));
  }, [view, endpoints]);

  if (failure) return <Alert type="error" title="无法读取整理状态" description={failure} showIcon/>;
  if (!view) return <div className="center"><Spin/></div>;
  const current = view;
  const name = (item: Revision) => labels.get(keyOf(item)) ?? short(item.memory_id);
  const label = (item: Revision) => name(item) + " · v" + item.version + " · " + item.memory_id.slice(0, 8);
  const all = current.items;
  const idle = all.filter(item => item.dormant);
  const pinned = all.filter(item => item.pinned);
  const rows = [...(tab === "idle" ? idle : tab === "pins" ? pinned : all)]
    .sort((a, b) => b.importance - a.importance || name(a).localeCompare(name(b), "zh-CN"));
  const selection = all.filter(row => chosen.includes(keyOf(row)));
  const mode = policy(current);

  function show(next: Dialog) {
    setError(""); setSuccess(""); setResult(undefined); setEdit(mode); setDialog(next);
  }
  async function submit() {
    if (working || !dialog || result) return;
    setWorking(true);
    setError("");
    try {
      if (dialog.kind === "analyze") {
        const reply = await call("analyze", { project, engine,
          items: selection.map(row => ({ id: row.memory_id, version: row.version })) });
        const report = "analysis" in reply ? reply.analysis : excerpts(reply, current.as_of);
        if (report.mode !== engine || report.items.length !== selection.length ||
            report.items.some((row, i) => !same(row, selection[i]))) throw "analysis-incomplete";
        setResult(report);
      } else {
        const change = dialog.kind === "settings" ? edit
          : (dialog.row.pinned ? "unpin:" : "pin:") + keyOf(dialog.row);
        const { saved } = await call("policy", { project, expected: current.policy_token, edit: change });
        if (!saved) throw "cli-protocol";
        setSuccess(dialog.kind === "settings" ? "已保存召回设置" : dialog.row.pinned ? "已取消固定" : "已固定此版本");
        setDialog(undefined); setChosen([]); setView(undefined); setGeneration(n => n + 1);
      }
    } catch (e) { setError(explain(e)); }
    finally { setWorking(false); }
  }
  const pin = dialog?.kind === "pin" ? dialog.row : undefined;
  const pinAction = pin?.pinned ? "取消固定" : pin?.dormant ? "恢复并固定" : "固定此版本";
  const dialogName = result ? "整理建议" : dialog?.kind === "settings" ? "自动召回设置" : pin ? pinAction : "本地分析";
  return <div className="page-scroll"><div className="page curate">
    <div className="row page-heading">
      <h1>记忆整理</h1>
      <Button aria-label="自动召回设置" icon={<SlidersHorizontal/>} onClick={() => show({ kind: "settings" })} disabled={busy}>
        {describe(mode)} <ChevronDown size={14}/>
      </Button>
    </div>
    <p className="muted">根据最近使用和签名读回次数排序。休眠后仍可手动查找，原文与历史会保留。</p>
    {!healthy && <Alert showIcon type="warning" title="请先扫描并处理采集缺口，再分析正文。"/>}
    {success && <div role="status" className="saved">{success}</div>}
    <div className="row curator-toolbar">
      <Segmented value={tab} onChange={setTab} options={[
        { value: "all", label: "全部 " + all.length },
        { value: "idle", label: "休眠 " + idle.length },
        { value: "pins", label: "已固定 " + pinned.length },
      ]}/>
      <div className="line">
        {!!chosen.length && <Button type="text" onClick={() => setChosen([])}>清空</Button>}
        <Button type="primary" disabled={!chosen.length || busy || !healthy} icon={<ListChecks/>}
          onClick={() => show({ kind: "analyze" })}>分析所选{chosen.length ? " · " + chosen.length : ""}</Button>
      </div>
    </div>
    {rows.length === 0 ? <Empty image={Empty.PRESENTED_IMAGE_SIMPLE}
      description={tab === "idle" ? "没有休眠的记忆" : tab === "pins" ? "没有已固定的当前版本" : "暂无可整理的记忆，请检查项目扫描状态"}/>
      : <>
        <div className="curate-row curate-head">
          <span>记忆与版本</span>
          <Tooltip title="当前版本最近 30 天内的有效签名工具读回，按会话去重"><span>工具读回</span></Tooltip>
          <span>闲置时间</span>
          <Tooltip title="根据闲置时间和签名读回计算，固定版本为 100 分"><span>重要性</span></Tooltip>
          <span/>
        </div>
        {rows.map(row => {
          const id = keyOf(row);
          const checked = chosen.includes(id);
          const action = row.pinned ? "取消固定" : row.dormant ? "恢复并固定" : "固定此版本";
          return <div className="curate-row" key={id}>
            <Checkbox aria-label={"选择 " + label(row)} checked={checked} disabled={busy || (!checked && chosen.length >= 64)}
              onChange={e => setChosen(e.target.checked ? [...chosen, id] : chosen.filter(k => k !== id))}>
              <span className="curate-name" title={row.memory_id}>
                <bdi>{name(row)}</bdi><small>v{row.version} · {row.memory_id.slice(0, 8)}</small>
              </span>
            </Checkbox>
            <Tooltip title={row.last_tool_read_at ? "最近读回 " + new Date(row.last_tool_read_at * 1000).toLocaleString("zh-CN") : "暂无有效签名工具读取记录"}>
              <span>{row.tool_sessions ? row.tool_sessions + " 次" : "—"}</span>
            </Tooltip>
            <span className="line">{row.dormant && <Moon aria-label="休眠"/>}{row.inactive_days ? row.inactive_days + " 天" : "不足 1 天"}</span>
            <span className="weight">{row.importance}<meter aria-label="重要性" min={0} max={100} value={row.importance}/></span>
            <Tooltip title={!current.feedback_ranking ? "请先启用反馈排序或休眠" : action}>
              <Button type="text" className={row.pinned ? "fixed" : ""} disabled={!current.feedback_ranking || busy}
                aria-label={action + " " + label(row)} onClick={() => show({ kind: "pin", row })}
                icon={<Pin fill={row.pinned ? "currentColor" : "none"}/>}/>
            </Tooltip>
          </div>;
        })}
      </>}
    <div className="curate-note">仅显示可审阅的当前版本。每次最多选择 64 条，选择后需确认才能读取正文。</div>
    {dialog && <Modal open title={dialogName} width={result ? 660 : 510}
      onCancel={() => { if (!working) { setDialog(undefined); setResult(undefined); } }}
      closable={!working} keyboard={!working} mask={{ closable: !working }} cancelText="取消"
      cancelButtonProps={{ disabled: working }} confirmLoading={working} onOk={submit}
      okText={pin ? pinAction : dialog.kind === "settings" ? "保存设置" : "确认读取并分析"}
      okButtonProps={{ disabled: busy || (dialog.kind === "settings" && edit === mode) }}
      footer={result ? <Button onClick={() => { setDialog(undefined); setResult(undefined); }}>完成</Button> : undefined}>
      <div className="curate-dialog">
        {error && <Alert showIcon type="error" title={error}/>}
        {result ? <Results result={result} label={label}/> : dialog.kind === "settings" ? <>
          <p className="break">仅修改「{project}」的召回策略，保留工作区映射与跨项目授权。</p>
          <Radio.Group value={edit} onChange={e => setEdit(e.target.value)} className="rule-options">
            <Radio value="off">默认排序，不按使用情况休眠</Radio>
            <Radio value="rank">启用反馈排序，保留全部记忆</Radio>
            <Radio value="7">启用反馈排序，闲置 7 天后休眠</Radio>
            <Radio value="30">启用反馈排序，闲置 30 天后休眠</Radio>
            {!["off","rank","7","30"].includes(mode) && <Radio value={mode}>保留现有的 {mode} 天休眠策略</Radio>}
          </Radio.Group>
          <p className="muted">按当前版本入库或最近签名工具读回中较晚的时间起算。扫描和普通召回不会续期。</p>
          {edit === "off" && current.pin_count > 0 && <Alert type="warning" title={"将清除该项目的 " + current.pin_count + " 个固定版本。"}/>}
          {/^\d+$/.test(edit) && <p>预计 {all.filter(i => !i.pinned && i.inactive_days >= Number(edit)).length} 条当前记忆会休眠。</p>}
          {!current.mapped && <Alert type="info" title="尚未配置项目工作目录。保存策略不会自动接入宿主。"/>}
        </> : pin ? <>
          <strong className="break">{label(pin)}</strong>
          <p>{pin.pinned ? "取消后按项目休眠策略重新判断，可能立即退出自动召回。" : "这个版本将保留在自动召回范围内。正文更新后，新版本需重新固定。"}</p>
          <p className="muted">仅更新当前项目的召回设置，不会改变共享权限。</p>
        </> : <>
          <p>允许在本机读取以下 {chosen.length} 条记忆的正文？分析结果只在当前窗口展示。</p>
          <div className="chosen-list">{selection.map(row => <div className="break" key={keyOf(row)}>{label(row)}</div>)}</div>
          <Select aria-label="分析方式" disabled={working} value={engine} onChange={setEngine}
            options={(Object.keys(engines) as Engine[]).map(value => ({
              value, label: engines[value], disabled: value !== "basic" && !current.engines[value],
            }))}/>
          <p className="muted">{engine === "basic" ? "提取原文首段，检查完全相同的正文和过期标记。"
            : engine === "lexical" ? "用本地 Python 提取摘要，比较措辞并检查过期标记。"
            : "用本地 MiniLM 提取摘要，比较跨语言语义并检查过期标记。"}</p>
          {!current.engines.semantic && <details><summary>如何启用语义分析</summary>
            在记忆库所在系统安装整理工具和模型。默认目录为用户主目录下的 .chm-tools/venv 和 .chm-tools/model。安装后刷新项目。
          </details>}
        </>}
      </div>
    </Modal>}
  </div></div>;
}
