import { lazy, Suspense, useEffect, useState } from "react";
import { Alert, Checkbox, Modal, Radio, Select, Spin, Tag, Tooltip } from "antd";
import type { BrowserProps } from "./Library";
import {
  compactPath, explain, names, same, short, type Conflict, type Diagnosis, type Diff,
  type Endpoint, type Publication, type Root,
} from "./api";

const DiffViewer = lazy(() => import("react-diff-viewer-continued"));
type ActionProps = BrowserProps & { entry: Diagnosis; close: () => void };
const actions = { create: "创建", replace: "替换", remove: "移除", unchanged: "无变化" };

function targetPath(root: Root) {
  return root.path + (root.path.includes("\\") ? "\\" : "/") + "shared.md";
}

export function Projection({
  call, entry, mode, targets, close, finish,
}: ActionProps & { targets: Root[]; mode: "write" | "undo" }) {
  const undo = mode === "undo";
  const [history, setHistory] = useState<Publication[]>();
  const [id, setId] = useState<string>();
  const [authorized, setAuthorized] = useState(false);
  const [diff, setDiff] = useState<Diff>();
  const [running, setRunning] = useState(false);
  const [error, setError] = useState("");
  const target = targets.find(root => root.id === diff?.plan.root_id);
  const label = undo ? "撤销" : "回写";

  useEffect(() => {
    let active = true;
    if (undo) call("audit", {}).then(({ events }) => {
      if (active) setHistory(events.filter(e => e.memory_id === entry.memory_id &&
        e.kind === "projection_observed" && e.changed && e.operation_id).reverse());
    }).catch(error => { if (active) setError(explain(error)); });
    return () => { active = false; };
  }, [call, undo, entry.memory_id]);

  async function prepare() {
    if (!id) return;
    setError("");
    setRunning(true);
    try {
      const { plan } = undo ? await call("undo", { id }) :
        await call("plan", { id: (await call("bind", { id: entry.memory_id, root: id })).binding.binding_id });
      if (!same(plan, entry) || plan.path !== "shared.md" ||
        !targets.some(root => root.id === plan.root_id) ||
        (undo ? plan.undo_of !== id : plan.root_id !== id || plan.undo_of !== null)) {
        throw "stale-version";
      }
      const { diff } = await call("diff", { id: plan.plan_id });
      if (!same(diff.plan, plan) || diff.plan.root_id !== plan.root_id ||
        diff.plan.plan_id !== plan.plan_id || diff.plan.action !== plan.action) {
        await call("discardPreview", { id: plan.plan_id });
        throw "stale-version";
      }
      setDiff(diff);
    } catch (e) {
      setError(explain(e));
    } finally {
      setRunning(false);
    }
  }

  async function cancel() {
    if (running) return;
    if (!diff) return close();
    setRunning(true);
    try {
      await call("discardPreview", { id: diff.plan.plan_id });
      close();
    } catch (e) {
      setError(explain(e));
    } finally {
      setRunning(false);
    }
  }

  async function apply() {
    if (!diff) return;
    setRunning(true);
    try {
      const { receipt } = await call("apply", { id: diff.plan.plan_id });
      close();
      finish((receipt.changed ? label + "成功" : "已确认，无需更改文件") + " · " + short(receipt.operation_id));
    } catch (e) {
      close();
      finish(label + "失败 · " + explain(e), true);
    } finally {
      setRunning(false);
    }
  }

  return <Modal open title={diff ? label + "差异预览" : undo ? "选择要撤销的回写" : "选择回写目标"}
    width={diff ? "min(930px, 92vw)" : 580} centered mask={{ closable: !running }} keyboard={!running}
    onCancel={cancel} closable={!running} cancelButtonProps={{ disabled: running }} cancelText="取消"
    onOk={diff ? apply : prepare} confirmLoading={running}
    okButtonProps={{ disabled: !diff && (!id || (!undo && !authorized)) }}
    okText={diff ? "确认" + label : "生成预览"}>
    <div className="modal-content">
      <div className="line metadata"><Tag>v{entry.version}</Tag>记忆 ID <code>{entry.memory_id}</code></div>
      {diff && target ? <>
        <div className="line target"><Tag>{actions[diff.plan.action]}</Tag>
          <Tooltip title={targetPath(target)}><span className="break">{compactPath(targetPath(target), 4)}</span></Tooltip></div>
        <div className="diff">
          <div className="diff-header">
            <span>{diff.before === null ? "当前 · 文件不存在" : "当前文件"}</span>
            <span>{diff.after === null ? "执行后 · 移除文件" : "执行后"}</span>
          </div>
          <Suspense fallback={<Spin/>}>
            <DiffViewer disableWorker hideSummary showDiffOnly={false}
              oldValue={diff.before ?? ""} newValue={diff.after ?? ""}/>
          </Suspense>
        </div>
        <div className="row"><small>执行前将再次核对目标及版本。</small>
          <Tooltip title={diff.plan.plan_id}><small>计划 ID　<code>{short(diff.plan.plan_id)}</code></small></Tooltip>
        </div>
      </> : undo ? <>
        {!history && !error && <Spin/>}
        {history && (history.length ? <>
          <Select aria-label="选择历史回写" placeholder="选择操作，最新记录在前" value={id}
            options={history.map(e => ({
              value: e.operation_id,
              label: "#" + e.position + "　v" + e.version + "　" + e.operation_id,
            }))} disabled={running} onChange={setId}/>
          <p>列出实际修改过文件的操作。CHM 会检查操作是否仍可撤销，预览不会改动文件。</p>
        </> : <Alert showIcon type="info" title="没有可撤销的回写记录"/>)}
      </> : <>
        <Select aria-label="Claude 目标" placeholder="选择当前项目的 Claude 根目录"
          value={id} onChange={value => { setId(value); setAuthorized(false); }}
          disabled={running} options={targets.map(root => ({ value: root.id, label: targetPath(root) }))}/>
        <Alert type="warning" showIcon title="仅限管理器独占的 shared.md"
          description="生成预览时会登记绑定并保存计划。取消预览不会修改目标文件，绑定会保留。"/>
        <Checkbox disabled={!id || running} checked={authorized} onChange={e => setAuthorized(e.target.checked)}>
          我确认此文件由 CHM 独占，允许登记绑定
        </Checkbox>
      </>}
      {error && <Alert type="error" showIcon title={error}/>}
    </div>
  </Modal>;
}

export function Review({ call, entry, close, finish, sources }: ActionProps & { sources: Endpoint[] }) {
  const [conflict, setConflict] = useState<Conflict>();
  const [choice, setChoice] = useState<string>();
  const [error, setError] = useState("");
  const [running, setRunning] = useState(false);

  useEffect(() => {
    let active = true;
    async function read() {
      const { conflicts } = await call("conflicts", {});
      const id = conflicts.find(item => same(item, entry))?.conflict_id;
      if (!id) throw "stale-version";
      const { conflict } = await call("review", { id });
      if (!same(conflict, entry)) throw "stale-version";
      if (active) setConflict(conflict);
    }
    read().catch(error => { if (active) setError(explain(error)); });
    return () => { active = false; };
  }, [call, entry]);

  async function resolve() {
    if (!conflict || !choice) return;
    setRunning(true);
    try {
      const { receipt } = await call("resolve", {
        id: conflict.conflict_id, token: conflict.token, source: choice === "central" ? null : choice,
      });
      close();
      finish("已完成审阅 · 中央记忆 v" + receipt.version + "，尚未回写文件。");
    } catch (e) {
      close();
      finish("审阅失败 · " + explain(e), true);
    } finally {
      setRunning(false);
    }
  }

  return <Modal open centered title="审阅冲突" width={610} onCancel={close}
    closable={!running} keyboard={!running} mask={{ closable: !running }}
    okText="确认裁决" onOk={resolve} confirmLoading={running}
    cancelButtonProps={{ disabled: running }} okButtonProps={{ disabled: !choice }}>
    <div className="modal-content">
      {error ? <Alert type="error" title={error}/> : !conflict ? <Spin/> : <>
        <div className="line metadata">记忆 ID <code>{conflict.memory_id}</code></div>
        <Alert type="warning" showIcon title="本次决定将关闭该记忆的全部开放分支"
          description="仅依据已扫描的来源记录裁决，CLI 不提供冲突正文。采纳来源会更新中央记忆，回写文件需另行确认。"/>
        <Radio.Group disabled={running} value={choice} onChange={e => setChoice(e.target.value)}>
          <Radio value="central">保留中央版本 v{conflict.version}</Radio>
          {conflict.source_ids.map(id => {
            const source = sources.find(item => item.source_id === id);
            return <Radio key={id} value={id}>采纳{source && " " + names[source.harness]} 来源
              <div className="break"><code>{id}</code></div>
            </Radio>;
          })}
        </Radio.Group>
      </>}
    </div>
  </Modal>;
}
