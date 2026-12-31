import { useEffect, useState } from "react";
import { Alert, Pagination, Spin, Tag } from "antd";
import { explain, names, short, type Client, type Endpoint, type Observation, type Root } from "./api";
import { TaskHistory } from "./TaskHistory";
import { HarnessActivity } from "./HarnessActivity";

interface Props {
  project: string;
  call: Client;
  roots: Root[];
  endpoints: Endpoint[];
  onOpen: (id: string) => void;
}

const size = 5;

// The parent remounts on project change or refresh. Status and history are
// separate reads, so never attach a report to a different binding watermark.
function Sessions({ call, project, endpoints }: Props) {
  const [rows, setRows] = useState<Observation[]>();
  const [error, setError] = useState("");
  const [page, setPage] = useState(1);
  useEffect(() => {
    let active = true;
    call("evidence", { project }).then(({ items }) => {
      if (active) setRows(items);
    }).catch(reason => { if (active) setError(explain(reason)); });
    return () => { active = false; };
  }, [call, project]);

  return <section aria-label="会话记录" className="feedback-history">
    <div className="row">
      <h2>会话记录</h2>
      {rows && <small>{new Set(rows.map(row => row.session)).size} 个会话 · {rows.length} 条报告</small>}
    </div>
    {error ? <Alert type="warning" showIcon title="无法读取会话记录" description={error}/> :
      !rows ? <Spin/> : !rows.length ?
        <p>暂无回执。任务记录与会话回执分开保存。观察到加载或读取的报告方提交回执后，刷新可查看新记录。</p> :
        <>
          {rows.slice((page - 1) * size, page * size).map((row, index) => {
            const source = endpoints.find(e => e.source_id === row.source_id &&
              e.memory_id === row.memory_id && e.version === row.version && e.binding_position === row.binding_position);
            const current = row.current && source;
            return <div className="row observation" key={index}>
              <small>{new Date(row.recorded_at * 1000).toLocaleString("zh-CN", { hour12: false })}</small>
              <span>会话 {row.session}</span>
              <strong>{row.kind === "tool-read" ? "工具读取" : "会话加载"}</strong>
              <span className="observed-source">{current ? names[current.harness] + " · " +
                (current.file_name || short(row.memory_id)) : short(row.memory_id)} · v{row.version}</span>
              {!current && <Tag>历史或待刷新</Tag>}
              <small>{row.signed ? "已签名" : "未签名"}</small>
            </div>;
          })}
          <Pagination align="end" size="small" hideOnSinglePage showSizeChanger={false}
            total={rows.length} pageSize={size} current={page} onChange={setPage}/>
          <small>按本机接收时间排序，含历史版本。会话编号仅用于本次查看。</small>
        </>}
  </section>;
}

export function Feedback(props: Props) {
  return <div className="page-scroll"><div className="page feedback-page">
    <h1>使用反馈</h1>
    <TaskHistory call={props.call} project={props.project}/>
    <Sessions {...props}/>
    <HarnessActivity {...props}/>
  </div></div>;
}
