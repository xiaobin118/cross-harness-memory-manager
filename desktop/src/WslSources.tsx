import { useEffect, useState } from "react";
import { Alert, AutoComplete, Button, Checkbox, Input, Modal, Select, Tag } from "antd";
import { Search } from "lucide-react";
import {
  compactPath, explain, names, wslLocation, type Client, type Root, type WslInventory, type WslLocation,
} from "./api";

interface Props {
  call: Client;
  dir: string;
  roots: Root[];
  close: () => void;
  reload: () => void;
  finish: (project: string, count: number, gap: boolean) => void;
}

export function WslSources({ call, dir, roots, close, reload, finish }: Props) {
  const [distros, setDistros] = useState<string[]>([]);
  const [location, setLocation] = useState<WslLocation>({ distribution: "", workspace: "", home: "", claude: "" });
  const [inventory, setInventory] = useState<WslInventory>();
  const [project, setProject] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const [configured, setConfigured] = useState(false);
  const [consent, setConsent] = useState(false);
  const [busy, setBusy] = useState<"list" | "search" | "enroll" | "">("list");
  const [error, setError] = useState("");
  const projects = [...new Set(roots.map(r => r.project))];
  const needsKey = !configured && inventory?.candidates.some(c => c.access === "sealed" && selected.includes(c.id));
  const message = (e: unknown) => e === "wsl-unavailable"
    ? "无法访问 WSL。请检查所选发行版能否正常启动。" : explain(e);

  useEffect(() => {
    let active = true;
    call("wslList", {}).then(({ distributions }) => {
      if (!active) return;
      setDistros(distributions);
      if (!distributions.length) setError("此 Windows 账户下没有可用的 WSL 发行版。");
      if (distributions.length === 1) setLocation(old => ({ ...old, distribution: distributions[0] }));
    }).catch(e => { if (active) setError(message(e)); })
      .finally(() => { if (active) setBusy(""); });
    return () => { active = false; };
  }, [call]);

  function change(edit: Partial<WslLocation>) {
    setLocation({ ...location, ...edit });
    setInventory(undefined);
    setSelected([]);
    setConsent(false);
    setError("");
  }

  async function search() {
    change({});
    setBusy("search");
    try {
      const result = await call("wslDiscover", { location });
      setInventory(result.discovery);
      setConfigured(result.configured);
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy("");
    }
  }

  async function enroll() {
    if (busy || !inventory || !project.trim() || !selected.length || (needsKey && !consent)) return;
    setBusy("enroll");
    setError("");
    try {
      if (needsKey) {
        await call("initSystemKey", {});
        setConfigured(true);
      }
      const { management } = await call("wslEnroll", { location, project: project.trim(), accept: selected });
      finish(project.trim(), management.items.length, management.scan.gaps.length > 0);
    } catch (e) {
      // Registration can succeed before a scan fails. Re-read the registry.
      reload();
      change({});
      setError(message(e) + " 请核对根目录，重新查找或扫描项目。");
    } finally {
      setBusy("");
    }
  }

  return <Modal open centered width={610} title="接入 WSL 来源" onCancel={close}
    closable={busy !== "enroll"} keyboard={busy !== "enroll"} mask={{ closable: busy !== "enroll" }}
    footer={<div className="row">
      <small>{inventory ? "已选 " + selected.length + " 个目录" : "查找只读取目录和文件信息"}</small>
      <div className="line">
        <Button disabled={busy === "enroll"} onClick={close}>取消</Button>
        {inventory && <Button type="primary" loading={busy === "enroll"} onClick={enroll}
          disabled={!!busy || !selected.length || !project.trim() || !!(needsKey && !consent)}>登记并扫描</Button>}
      </div>
    </div>}>
    <div className="wsl-form">
      <div className="muted">在 Windows 库中检索和整理记忆。WSL 原文件只读。
        <small className="break" title={dir}>{compactPath(dir, 2)}</small>
      </div>
      <div className="wsl-fields">
        <label>发行版
          <Select aria-label="发行版" placeholder="选择发行版" loading={busy === "list"} disabled={!!busy}
            value={location.distribution || undefined} options={distros.map(value => ({ value }))}
            onChange={distribution => change({ distribution, workspace: "", home: "", claude: "" })}/>
        </label>
        <label>DSH 项目目录
          <Input disabled={!!busy} placeholder="~/work，默认从主目录向下两层" value={location.workspace}
            onChange={e => change({ workspace: e.target.value })}/>
        </label>
        <Button icon={<Search/>} type={inventory ? "default" : "primary"} loading={busy === "search"}
          disabled={!!busy || !location.distribution} onClick={search}>查找记忆</Button>
      </div>
      <details>
        <summary>自定义 Linux 主目录或 Claude 目录</summary>
        <div className="wsl-fields">
          <label>Linux 主目录<Input placeholder="/home/alex" disabled={!!busy} value={location.home}
            onChange={e => change({ home: e.target.value })}/></label>
          <label>额外的 Claude 记忆目录<Input placeholder="~/custom/memory" disabled={!!busy} value={location.claude}
            onChange={e => change({ claude: e.target.value })}/></label>
        </div>
      </details>
      {error && <Alert type="error" showIcon title={error}/>}
      {inventory && <>
        {(inventory.truncated || !!inventory.warnings.length) && <Alert type="warning" showIcon
          title={inventory.truncated ? "已达查找上限，请缩小项目目录范围。" : "部分目录无法检查。"}
          description={[...new Set(inventory.warnings.map(([, code]) => explain(code)))].join(" ")}/>}
        {inventory.candidates.length === 0 ? <p>未发现记忆目录。请检查发行版和项目路径。</p> : <>
          <div className="wsl-results">
            {inventory.candidates.map(c => {
              const existing = roots.find(r => r.path === c.path);
              const checked = selected.includes(c.id);
              const read = c.access !== "inventory-only" && !!c.supported;
              return <Checkbox key={c.id} checked={checked}
                disabled={!!busy || !!existing || !read || (!checked && selected.length >= 64)}
                onChange={() => {
                  setConsent(false);
                  setSelected(checked ? selected.filter(id => id !== c.id) : [...selected, c.id]);
                }}>
                <strong>{names[c.harness]}</strong>
                <Tag bordered={false}>{existing ? "已登记 · " + existing.project : !read ? "仅清点"
                  : c.access === "sealed" ? "加密采集" : "只读"}</Tag>
                <span className="muted">{c.supported} 可采集 · {c.inventory_only} 仅清点</span>
                <small className="break">{wslLocation(c.path)?.path ?? c.path}</small>
              </Checkbox>;
            })}
          </div>
          <label>存入 Windows 项目
            <AutoComplete placeholder="输入新项目名或选择已有项目" value={project} disabled={!!busy}
              onChange={setProject} options={projects.map(value => ({ value }))}/>
          </label>
          <small>仅选择属于同一项目的目录。确认后会扫描该项目的所有已登记来源。</small>
          {needsKey && <Checkbox checked={consent} disabled={!!busy} onChange={e => setConsent(e.target.checked)}>
            为此库在 Windows 凭据管理器中创建密钥。Codex 正文加密保存，仅展示元数据。
          </Checkbox>}
        </>}
      </>}
    </div>
  </Modal>;
}
