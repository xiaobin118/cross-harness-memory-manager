import { useEffect, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";
import { Alert, Button, ConfigProvider, Empty, Menu, Spin, Tree, Tooltip } from "antd";
import zhCN from "antd/locale/zh_CN";
import {
  BookOpen, ChevronRight, Database, FolderClosed, FolderOpen, Folders, GitPullRequest,
  HardDrive, RefreshCw, ScanLine, ShieldCheck, Terminal,
} from "lucide-react";
import { clean, client, compactPath, explain, selectState, wslLocation, type Client, type Root } from "./api";
import { RootTable, Browser } from "./Library";
import mark from "./mark.svg";
import "./style.css";

type Page = "memories" | "conflicts" | "roots";
const pages = {
  memories: { label: "记忆库", icon: <BookOpen /> },
  conflicts: { label: "冲突审阅", icon: <GitPullRequest /> },
  roots: { label: "根目录", icon: <Folders /> },
};

function Brand() {
  return <div className="brand"><img alt="" width={36} src={mark}/><strong>CHM</strong><span>记忆管理器</span></div>;
}

interface WorkspaceProps {
  dir: string;
  select: () => void;
  selectionError: string;
}

function Workspace({ dir, select, selectionError }: WorkspaceProps) {
  const call = useMemo(() => client(dir), [dir]);
  const wsl = wslLocation(dir);
  const [roots, setRoots] = useState<Root[]>();
  const [selected, setSelected] = useState("");
  const [page, setPage] = useState<Page>("memories");
  const [fatal, setFatal] = useState("");
  const [busy, setBusy] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const [epoch, setEpoch] = useState(0);
  const [notice, setNotice] = useState<{ type: "success" | "warning" | "error"; text: string }>();
  const projects = [...new Set(roots?.map(root => root.project))];
  const project = projects.includes(selected) ? selected : projects[0];
  const local = roots?.filter(root => root.project === project) ?? [];

  useEffect(() => {
    let active = true;
    setFatal("");
    setBusy(true);
    call("roots", {}).then(result => {
      if (active) {
        setOverview(undefined);
        setRoots(result.roots);
        setEpoch(n => n + 1);
      }
    }).catch(error => {
      if (active) setFatal(explain(error));
    }).finally(() => { if (active) setBusy(false); });
    return () => { active = false; };
  }, [call, refresh]);

  const [overview, setOverview] = useState<Awaited<ReturnType<typeof loadProject>>>();
  const [failure, setFailure] = useState("");
  useEffect(() => {
    let active = true;
    setFailure("");
    if (project) loadProject(call, project).then(data => {
      if (active) setOverview(data);
    }).catch(error => { if (active) setFailure(explain(error)); });
    return () => { active = false; };
  }, [call, project, epoch]);

  const data = overview?.project === project && !fatal ? overview : undefined;
  const conflicts = data?.entries.filter(entry => entry.reasons.includes("open-conflict")) ?? [];
  const healthy = data?.health.filter(clean).length;
  const reload = () => { setNotice(undefined); setRefresh(n => n + 1); };

  async function scan() {
    setBusy(true);
    setNotice(undefined);
    try {
      const { items, gaps } = await call("scan", { project });
      setNotice(gaps.length
        ? { type: "warning", text: "扫描完成，采集记录存在缺口。请检查根目录状态。" }
        : { type: "success", text: "扫描完成，处理了 " + items.length + " 条记录。" });
    } catch (error) {
      setNotice({ type: "error", text: "扫描失败 · " + explain(error) });
    } finally {
      setOverview(undefined);
      setEpoch(n => n + 1);
      setBusy(false);
    }
  }

  return <div className="app">
    <aside>
      <Brand />
      <div className="nav-body">
        <div className="eyebrow">工作区</div>
        <Menu selectedKeys={[page]} onClick={e => setPage(e.key as Page)}
          items={Object.entries(pages).map(([key, value]) => ({
            key, icon: value.icon, disabled: !project || busy,
            label: key === "conflicts" && conflicts.length ? value.label + " · " + conflicts.length : value.label,
          }))} />
        <div className="eyebrow row">项目<span className="count">{projects.length}</span></div>
        <Tree blockNode showIcon disabled={busy} selectedKeys={project ? [project] : []}
          treeData={projects.map(key => ({
            key, title: <span title={key}>{key}</span>, icon: project === key ? <FolderOpen/> : <FolderClosed/>,
          }))}
          onSelect={keys => {
            if (keys.length && keys[0] !== project) {
              setSelected(String(keys[0]));
              setNotice(undefined);
            }
          }}/>
      </div>
      <div className="state">
        {wsl ? <>
          <div className="line source"><Terminal/><span className="break">WSL · {wsl.distro}</span></div>
          <Tooltip title={wsl.path}><code className="path linux-path">{wsl.path}</code></Tooltip>
        </> : <>
          <div className="line"><HardDrive/>本地状态目录</div>
          <Tooltip title={dir}><div className="path">{compactPath(dir, 2)}</div></Tooltip>
        </>}
        <Button block disabled={busy} icon={<FolderOpen />} onClick={select}>切换目录</Button>
      </div>
    </aside>
    <main>
      <header>
        <div className="line crumbs"><FolderOpen/><span>{project ?? "本地"}</span><ChevronRight/><strong>{pages[page].label}</strong></div>
        <div className="line">
          {data && <Button type="text" disabled={busy} onClick={() => setPage("roots")}>
            <i className={healthy === local.length ? "dot" : "dot warn"}/>
            {healthy} / {local.length} 个根目录状态正常
          </Button>}
          <Tooltip title="刷新项目与状态"><Button aria-label="刷新" disabled={busy} icon={<RefreshCw />} onClick={reload}/></Tooltip>
          <Button type="primary" disabled={!project || !!fatal} loading={busy} onClick={scan} icon={<ScanLine/>}>扫描项目</Button>
        </div>
      </header>
      <section className="content">
        {selectionError && <Alert type="error" showIcon title={selectionError}/>}
        {notice && <Alert showIcon type={notice.type} title={notice.text}
          closable={{ onClose: () => setNotice(undefined) }}/>}
        {fatal || failure ? <Alert type="error" showIcon title="读取状态目录失败" description={fatal || failure}
          action={<Button onClick={reload}>重试</Button>} />
          : roots && !project ? <div className="center"><Empty description="空库 · 尚未登记根目录">
            使用 CLI 登记根目录后刷新，或切换到已有的状态目录。
          </Empty></div>
          : !data ? <div className="center"><Spin/></div>
          : page === "roots" ? <RootTable roots={local} health={data.health}/>
          : <Browser key={project + ":" + page} call={call} roots={local} project={project}
              conflictsOnly={page === "conflicts"} entries={page === "conflicts" ? conflicts : data.entries}
              endpoints={data.endpoints} busy={busy}
              finish={(text, error = false) => {
                setOverview(undefined);
                setNotice({ text, type: error ? "error" : "success" });
                setEpoch(n => n + 1);
              }} />}
      </section>
    </main>
  </div>;
}

async function loadProject(call: Client, project: string) {
  const { items: health } = await call("health", { project });
  const { items: entries } = await call("diagnose", { project });
  const { items: endpoints } = await call("status", { project });
  return { project, health, entries, endpoints };
}

function App() {
  const [dir, setDir] = useState("");
  const [session, setSession] = useState(0);
  const [error, setError] = useState("");
  const [opening, setOpening] = useState(false);
  async function select() {
    if (opening) return;
    setOpening(true);
    setError("");
    try {
      const path = await selectState();
      if (path) {
        setDir(path);
        setSession(n => n + 1);
      }
    } catch (e) {
      setError(explain(e));
    } finally {
      setOpening(false);
    }
  }
  if (dir) return <Workspace dir={dir} key={session} select={select} selectionError={error}/>;
  return <div className="welcome">
    <Brand/>
    <div className="center">
      <div className="intro">
        <div className="welcome-icon"><Database size={38}/></div>
        <h1>打开本地记忆库</h1>
        <p>选择 CLI 使用的 CHM 状态目录，在同一处检索项目记忆、审阅冲突和预览回写。</p>
        {error && <Alert type="error" showIcon title={error} />}
        <Button size="large" loading={opening} type="primary" icon={<FolderOpen/>} onClick={select}>选择状态目录</Button>
        <small className="line"><ShieldCheck/>仅在本机处理 · 打开旧库前请先备份，CLI 会自动升级</small>
        {/Windows/i.test(navigator.userAgent) && <div className="wsl-note">
          <strong className="line"><Terminal/>打开 WSL 记忆库</strong>
          在目标发行版中，将 Linux 版 CHM 安装到默认用户的 <code>~/.local/bin/chm</code>。然后在目录选择器中输入状态目录的 UNC 路径，例如
          <code className="wsl-example">\\wsl.localhost\Ubuntu\home\alex\.chm</code>
        </div>}
      </div>
    </div>
  </div>;
}

createRoot(document.getElementById("root")!).render(
  <ConfigProvider locale={zhCN} theme={{
    token: {
      colorPrimary: "#0d7067", colorText: "#182c31", colorTextSecondary: "#586b71", colorBorder: "#d7e1df",
      borderRadius: 7, controlHeight: 36,
      fontFamily: '"Segoe UI", "Microsoft YaHei UI", "PingFang SC", "Noto Sans CJK SC", sans-serif',
    },
    components: {
      Menu: { itemBg: "transparent", itemSelectedBg: "#dceee9", itemMarginInline: 0, itemHeight: 40 },
      Tree: { colorBgContainer: "transparent", nodeSelectedBg: "#dceee9", titleHeight: 36 },
      Button: { primaryShadow: "none", defaultShadow: "none" },
    },
  }}><App/></ConfigProvider>,
);
