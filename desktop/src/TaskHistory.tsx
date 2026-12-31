import { useEffect, useState } from "react";
import { Alert, Pagination, Spin, Typography } from "antd";
import { ChevronDown } from "lucide-react";
import { explain, names, same, short, type Client, type TaskActivity } from "./api";
import "./TaskHistory.css";

const pageSize = 5;
const levels = { hint: "提示", body: "正文", checklist: "清单" };
const verdicts = { matched: "输出吻合", contradicted: "输出相悖", unknown: "暂无判定" };
const outcomes = { accepted: "通过", mismatch: "未达要求", failed: "执行失败" };
const reasons: Record<string, string> = {
  "no-match": "无匹配", "budget-exceeded": "超出预算", "capture-not-clean": "需重扫",
  "unmapped": "未映射", "ambiguous": "映射不明", "invalid-config": "配置无效",
  "restricted": "受限", "stale-version": "版本失效", "unavailable": "不可用",
};

function TaskRow({ task }: { task: TaskActivity }) {
  const { assessment, items } = task;
  const findings = assessment?.observed ? assessment.adoption : [];
  const matches = findings.filter(a => a.verdict === "matched").length;
  const conflicts = findings.filter(a => a.verdict === "contradicted").length;
  const signal = [matches && matches + " 条吻合", conflicts && conflicts + " 条相悖"].filter(Boolean).join(" · ");
  const recall = task.status === "ok" ? items.length + " 条" : reasons[task.status] ?? task.status;
  return <details className="task-record">
    <summary>
      <span>{names[task.consumer]} <small>{new Date(task.recorded_at * 1000)
        .toLocaleString("zh-CN", { hour12: false })}</small></span>
      <span>{recall}</span>
      <span>{task.request_observed ? "调用端已上报" : assessment?.observed ? "已上报吻合" : "未核实"}</span>
      <span>{items.length ? signal || "未知" : "无召回项"}</span>
      <strong data-outcome={assessment?.outcome}>
        {assessment ? outcomes[assessment.outcome] + " · " + assessment.attempts + " 次" : "待评估"}
      </strong>
      <ChevronDown size={15} aria-hidden="true"/>
    </summary>
    <div className="task-detail">
      <div>任务 ID　<Typography.Text code copyable>{task.task_id}</Typography.Text></div>
      {items.map(item => {
        const evidence = assessment?.observed && assessment.adoption.find(a =>
          a.source_id === item.source_id && same(a, item));
        return <div key={item.source_id} className="row">
          <span>{names[item.harness]} · {item.scope === "project" ? "项目" : "全局"} · {levels[item.level]}</span>
          <span title={item.memory_id}>{short(item.memory_id)} · v{item.version}</span>
          <span>{evidence ? verdicts[evidence.verdict] : verdicts.unknown}</span>
        </div>;
      })}
      {!assessment && <small>等待宿主提交请求核对结果和交付物验收结果。</small>}
    </div>
  </details>;
}

function TaskList({ tasks }: { tasks: TaskActivity[] }) {
  const [page, setPage] = useState(1);
  const assessed = tasks.filter(task => task.assessment);
  const passed = assessed.filter(task => task.assessment?.outcome === "accepted").length;
  return <>
    <div className="task-summary">
      <span>已记录 <strong>{tasks.length}</strong> 个任务</span>
      <span>已评估 <strong>{assessed.length}</strong> 个</span>
      <span>已评估任务通过率 <strong>{assessed.length ? (passed * 100 / assessed.length).toFixed(1) + "%" : "—"}</strong>
        {assessed.length > 0 && <small>（{passed} / {assessed.length}）</small>}</span>
    </div>
    <div className="task-columns">
      <span>调用端配置 · 记录时间</span><span>召回</span><span>模型请求</span><span>输出与记忆</span><span>任务验收</span>
    </div>
    {tasks.slice((page - 1) * pageSize, page * pageSize).map(task => <TaskRow key={task.task_id} task={task}/>)}
    <Pagination align="end" size="small" hideOnSinglePage showSizeChanger={false}
      total={tasks.length} pageSize={pageSize} current={page} onChange={setPage}/>
    <p>请求核对和验收由宿主上报。输出吻合无法证明模型采纳。当前指令优先，输出与旧记忆相悖也可通过验收。</p>
  </>;
}

export function TaskHistory({ call, project }: { call: Client; project: string }) {
  const [tasks, setTasks] = useState<TaskActivity[]>();
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    call("activity", { project }).then(({ items }) => {
      if (active) setTasks(items);
    }).catch(reason => { if (active) setError(explain(reason)); });
    return () => { active = false; };
  }, [call, project]);

  return <section aria-label="任务反馈" className="task-history">
    <h2>任务反馈</h2>
    {error ? <Alert type="warning" showIcon title="无法读取任务记录" description={error}/> :
      !tasks ? <Spin/> : tasks.length ? <TaskList tasks={tasks}/> :
      <p>暂无任务记录。Claude 和 Codex 生成 Hook 配置时添加 <code>--activity</code>，
        DSH 插件配置中启用 <code>activity</code>。执行任务后刷新查看。</p>}
  </section>;
}
