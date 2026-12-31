import { useState } from "react";
import { Button, Pagination } from "antd";
import { ChevronRight } from "lucide-react";
import { names, short, type Endpoint, type Harness, type Root } from "./api";
import "./HarnessActivity.css";

const signals = [
  { key: "file_published", label: "文件发布", value: "confirmed", status: "已确认" },
  { key: "session_loaded", label: "会话加载", value: "reported", status: "已报告" },
  { key: "tool_read", label: "工具读取", value: "reported", status: "已报告" },
] as const;
const columns = [{ key: "all", label: "全部绑定" }, ...signals] as const;
type Column = typeof columns[number];
type Filter = { harness: Harness; column: Column };
const size = 8;

function matches(item: Endpoint, column: Column) {
  return column.key === "all" || item[column.key] === column.value;
}

interface Props {
  roots: Root[];
  endpoints: Endpoint[];
  onOpen: (id: string) => void;
}

// A binding can have independent observations from different sessions.
// Never sum sessions across bindings or infer the client from the source.
export function HarnessActivity({ roots, endpoints, onOpen }: Props) {
  const [filter, setFilter] = useState<Filter>();
  const [page, setPage] = useState(1);
  const harnesses = [...new Set(roots.map(root => root.harness))];
  const rows = filter ? endpoints.filter(e => e.harness === filter.harness && matches(e, filter.column)) : endpoints;
  const current = Math.min(page, Math.max(1, Math.ceil(rows.length / size)));
  function select(next?: Filter) {
    setFilter(next);
    setPage(1);
  }

  return <section className="binding-feedback" aria-label="来源反馈">
    <div className="row">
      <h2>来源反馈</h2>
      <small>模型采纳未知</small>
    </div>
    <p>按记忆绑定的来源分组，实际调用的客户端可能不同。点击数字查看对应的当前版本。</p>
    <table>
      <thead><tr>
        <th scope="col">来源</th>
        {columns.map(column => <th scope="col" key={column.key}>{column.label}</th>)}
      </tr></thead>
      <tbody>{harnesses.map(harness => {
        const items = endpoints.filter(e => e.harness === harness);
        return <tr key={harness}>
          <th scope="row">{names[harness]}</th>
          {columns.map(column => {
            const count = items.filter(e => matches(e, column)).length;
            const active = filter?.harness === harness && filter.column.key === column.key;
            return <td key={column.key}>
              <button aria-label={names[harness] + " " + column.label} aria-pressed={active}
                onClick={() => select(active ? undefined : { harness, column })}>
                {count}
                {column.key !== "all" && <meter aria-hidden="true" max={items.length || 1} value={count}/>}
              </button>
            </td>;
          })}
        </tr>;
      })}</tbody>
    </table>
    <p>各列独立统计有证据的绑定数。文件发布仅确认目标内容，加载和读取依赖会话报告。0 表示暂无对应证据。</p>
    <div className="row binding-heading">
      <h3 aria-live="polite">{filter ? names[filter.harness] + " · " + filter.column.label : "绑定明细"} · {rows.length}</h3>
      {filter && <Button type="text" size="small" onClick={() => select()}>清除筛选</Button>}
    </div>
    {!rows.length && <p>{filter ? "暂无匹配的绑定记录" : "暂无绑定记录，请检查项目扫描状态"}</p>}
    {rows.slice((current - 1) * size, current * size).map(item =>
      <button key={item.source_id} className="binding-row" onClick={() => onOpen(item.memory_id)}>
        <span className="binding-name">
          <bdi title={item.memory_id}>{item.file_name || short(item.memory_id)}</bdi>
          <small>{names[item.harness]} · v{item.version} · 绑定位置 {item.binding_position}</small>
        </span>
        <span className="binding-signals">
          <span className="line">{signals.map(signal => {
            const known = matches(item, signal);
            return <span key={signal.key} className={known ? "confirmed" : "muted"}>
              {signal.label}{known ? signal.status : "未知"}
            </span>;
          })}</span>
          <small>{item.recorded_sessions} 个会话 · {item.authenticated_sessions} 个已认证</small>
        </span>
        <ChevronRight size={16} aria-hidden="true"/>
      </button>)}
    <Pagination align="end" size="small" hideOnSinglePage showSizeChanger={false}
      total={rows.length} pageSize={size} current={current} onChange={setPage}/>
  </section>;
}
