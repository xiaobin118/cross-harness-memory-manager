import { useEffect, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";
import { Alert, Button, ConfigProvider, Empty, Menu, Spin, Tree, Tooltip } from "antd";
import zhCN from "antd/locale/zh_CN";
import {
  Activity, BookOpen, ChevronsUpDown, PanelLeft, FolderClosed, FolderOpen, Folders, GitPullRequest,
  HardDrive, RefreshCw, ScanLine, ShieldCheck, Terminal, ListFilter,
} from "lucide-react";
import { clean, client, compactPath, explain, selectState, wslLocation, type Client, type Root } from "./api";
import { RootTable, Browser } from "./Library";
import { Feedback } from "./Feedback";
import { Curator } from "./Curator";
import { WslSources } from "./WslSources";
import mark from "./mark.svg";
import "./style.css";

type Page = "feedback" | "memories" | "curation" | "conflicts" | "roots";
const windows = /Windows/i.test(navigator.userAgent);
const pages = {
  memories: { label: "记忆库", icon: <BookOpen /> },
  feedback: { label: "使用反馈", icon: <Activity /> },
  curation: { label: "记忆整理", icon: <ListFilter /> },
  conflicts: { label: "冲突审阅", icon: <GitPullRequest /> },
  roots: { label: "根目录", icon: <Folders /> },
};

function Brand() {
  return <div className="brand"><img alt="" width={26} height={26} src={mark}/><strong>CHM</strong></div>;
}

interface WorkspaceProps {
  dir: string;
  select: () => void;
  selectionError: string;
  connect: boolean;
}

function Workspace({ dir, select, selectionError, connect }: WorkspaceProps) {
  const call = useMemo(() => client(dir), [dir]);
  const wsl = wslLocation(dir);
  const [connecting, setConnecting] = useState(connect);
  const [compact, setCompact] = useState(false);
  const [roots, setRoots] = useState<Root[]>();
  const [emptyProjects, setEmptyProjects] = useState<Set<string>>(new Set());
  const [showEmpty, setShowEmpty] = useState(false);
  const [selected, setSelected] = useState("");
  const [page, setPage] = useState<Page>("memories");
  const [jump, setJump] = useState<{ project: string; id: string }>();
  const [fatal, setFatal] = useState("");
  const [busy, setBusy] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const [epoch, setEpoch] = useState(0);
  const [notice, setNotice] = useState<{ type: "success" | "warning" | "error"; text: string }>();
  const allProjects = [...new Set(roots?.map(root => root.project))];
  const projects = showEmpty ? allProjects : allProjects.filter(name => !emptyProjects.has(name));
  const project = projects.includes(selected) ? selected : projects[0];
  const local = roots?.filter(root => root.project === project) ?? [];

  useEffect(() => {
    let active = true;
    setFatal("");
    setBusy(true);
    // A separately installed Linux CLI may predate the optional summary.
    call("roots", { summary: true }).catch(error => {
      if (error !== "invalid-arguments") throw error;
      return call("roots", {});
    }).then(result => {
      if (active) {
        setOverview(undefined);
        setRoots(result.roots);
        setEmptyProjects(new Set(result.empty_projects ?? []));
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
    if (project && !fatal) loadProject(call, project).then(data => {
      if (active) setOverview(data);
    }).catch(error => { if (active) setFailure(explain(error)); });
    return () => { active = false; };
  }, [call, project, epoch, fatal]);

  const data = overview?.project === project && !fatal ? overview : undefined;
  const conflicts = data?.entries.filter(entry => entry.reasons.includes("open-conflict")) ?? [];
  const healthy = data?.health.filter(clean).length;
  const reload = () => { setNotice(undefined); setRefresh(n => n + 1); };

  async function scan() {
    setBusy(true);
    setNotice(undefined);
    try {
      const { items, gaps } = await call("scan", { project });
      setRefresh(n => n + 1);
      setNotice(gaps.length
        ? { type: "warning", text: "扫描完成，采集记录存在缺口。请检查根目录状态。" }
        : { type: "success", text: "扫描完成，处理了 " + items.length + " 条记录。" });
    } catch (error) {
      setNotice({ type: "error", text: "扫描失败 · " + explain(error) });
      setOverview(undefined);
      setEpoch(n => n + 1);
      setBusy(false);
    }
  }

  return <div className={compact ? "app compact" : "app"}>
    <aside hidden={compact}>
      <Brand />
      <div className="nav-body">
        <Menu selectedKeys={[page]} onClick={e => { setJump(undefined); setPage(e.key as Page); }}
          items={Object.entries(pages).map(([key, value]) => ({
            key, icon: value.icon, disabled: !project || busy,
            label: key === "conflicts" && conflicts.length ? value.label + " · " + conflicts.length : value.label,
          }))} />
        <div className="eyebrow project-heading">
          <span>项目</span>
          {emptyProjects.size > 0 && <Button type="text" size="small" disabled={busy}
            aria-pressed={showEmpty} onClick={() => {
              setSelected(project && (!showEmpty || !emptyProjects.has(project)) ? project : "");
              setShowEmpty(!showEmpty);
              setNotice(undefined);
            }}>
            {showEmpty ? "隐藏空项目" : "显示空项目"} · {emptyProjects.size}
          </Button>}
        </div>
        {projects.length > 0 && <Tree blockNode showIcon disabled={busy} selectedKeys={project ? [project] : []}
          treeData={projects.map(key => ({
            key, title: <span title={key}>{key}</span>, icon: project === key ? <FolderOpen/> : <FolderClosed/>,
          }))}
          onSelect={keys => {
            if (keys.length && keys[0] !== project) {
              setJump(undefined);
              setSelected(String(keys[0]));
              setNotice(undefined);
            }
          }}/>}
      </div>
      <div className="state">
        {windows && !wsl && <Button className="connect-wsl" type="text" icon={<Terminal/>}
          disabled={busy || !roots || !!fatal} onClick={() => setConnecting(true)}>接入 WSL 来源</Button>}
        <Tooltip title={wsl ? wsl.path : dir} placement="right">
          <button className="state-picker" aria-label="切换目录" disabled={busy} onClick={select}>
            {wsl ? <Terminal/> : <HardDrive/>}
            <span className="state-text">
              <span>{wsl ? "WSL · " + wsl.distro : "本地状态目录"}</span>
              <span className="path">{wsl ? wsl.path : compactPath(dir, 2)}</span>
            </span>
            <ChevronsUpDown/>
          </button>
        </Tooltip>
      </div>
    </aside>
    <main>
      <header>
        <div className="line crumbs">
          <Tooltip title={compact ? "展开侧栏" : "收起侧栏"}>
            <Button type="text" aria-label={compact ? "展开侧栏" : "收起侧栏"} aria-expanded={!compact}
              onClick={() => setCompact(!compact)} icon={<PanelLeft/>}/>
          </Tooltip>
          <strong>{project ?? "本地"}</strong><span className="separator">/</span><span>{pages[page].label}</span>
          {compact && wsl && <span className="host">WSL · {wsl.distro}</span>}
        </div>
        <div className="line tools">
          {data && <Tooltip title={healthy + " / " + local.length + " 个根目录状态正常"}>
            <Button type="text" className="health" disabled={busy} onClick={() => setPage("roots")}>
              <i className={healthy === local.length ? "dot" : "dot warn"}/>
              {healthy === local.length ? "状态正常" : "检查根目录"}
            </Button>
          </Tooltip>}
          <Tooltip title="刷新项目与状态"><Button type="text" aria-label="刷新" disabled={busy} icon={<RefreshCw />} onClick={reload}/></Tooltip>
          <Button disabled={busy || !project || !!fatal} loading={busy} onClick={scan} icon={<ScanLine/>}>扫描项目</Button>
        </div>
      </header>
      <section className="content">
        {selectionError && <Alert type="error" showIcon title={selectionError}/>}
        {notice && <Alert showIcon type={notice.type} title={notice.text}
          closable={{ onClose: () => setNotice(undefined) }}/>}
        {fatal || failure ? <Alert type="error" showIcon title="读取状态目录失败" description={fatal || failure}
          action={<Button onClick={reload}>重试</Button>} />
          : roots && !project && emptyProjects.size > 0 ? <div className="center">
            <Empty description="已扫描的项目暂无记忆">
              <Button disabled={busy} onClick={() => setShowEmpty(true)}>查看空项目并重新扫描</Button>
            </Empty>
          </div>
          : roots && !project ? <div className="center"><Empty description="空库 · 尚未登记根目录">
            {windows && !wsl ? "从侧栏接入 WSL 来源，也可以用 CLI 登记本地根目录。" : "使用 CLI 登记根目录后刷新，或切换到已有的状态目录。"}
          </Empty></div>
          : !data ? <div className="center"><Spin/></div>
          : page === "roots" ? <RootTable roots={local} health={data.health}/>
          : page === "feedback" ? <Feedback key={project + ":" + epoch} call={call}
              project={project} roots={local} endpoints={data.endpoints}
              onOpen={id => { setJump({ project, id }); setPage("memories"); }} />
          : page === "curation" ? <Curator key={project + ":" + epoch} call={call}
              project={project} endpoints={data.endpoints} busy={busy} healthy={healthy === local.length} />
          : <Browser key={project + ":" + page} call={call} roots={local} project={project}
              initialMemory={page === "memories" && jump?.project === project ? jump.id : undefined}
              conflictsOnly={page === "conflicts"} entries={page === "conflicts" ? conflicts : data.entries}
              endpoints={data.endpoints} busy={busy}
              finish={(text, error = false) => {
                setOverview(undefined);
                setNotice({ text, type: error ? "error" : "success" });
                setRefresh(n => n + 1);
              }} />}
      </section>
    </main>
    {connecting && !wsl && roots && <WslSources call={call} roots={roots} dir={dir}
      close={() => setConnecting(false)} reload={reload}
      finish={(name, count, gap) => {
        setConnecting(false);
        setSelected(name);
        setPage("memories");
        setNotice(gap
          ? { type: "warning", text: "已登记 WSL 来源。采集有缺口，请检查根目录状态。" }
          : { type: "success", text: "已接入 WSL 来源，项目中共有 " + count + " 条记忆。" });
        setRefresh(n => n + 1);
      }}/>}
  </div>;
}

async function loadProject(call: Client, project: string) {
  const { items: health } = await call("health", { project });
  const { items: entries } = await call("diagnose", { project });
  // Older Linux sidecars can still open the library with ID-only labels.
  const { items: endpoints } = await call("status", { project, names: true }).catch(error => {
    if (error !== "invalid-arguments") throw error;
    return call("status", { project });
  });
  return { project, health, entries, endpoints };
}

function App() {
  const [dir, setDir] = useState("");
  const [session, setSession] = useState(0);
  const [error, setError] = useState("");
  const [opening, setOpening] = useState(false);
  const [connect, setConnect] = useState(false);
  async function select(sources = false) {
    if (opening) return;
    setOpening(true);
    setError("");
    try {
      const path = await selectState(sources);
      if (path) {
        setConnect(sources);
        setDir(path);
        setSession(n => n + 1);
      }
    } catch (e) {
      setError(explain(e));
    } finally {
      setOpening(false);
    }
  }
  if (dir) return <Workspace dir={dir} key={session} select={() => select()} connect={connect} selectionError={error}/>;
  return <div className="welcome">
    <div className="center">
      <div className="intro">
        <img className="welcome-icon" src={mark} alt="CHM" width={54} height={54}/>
        <h1>打开本地记忆库</h1>
        <p>选择 CHM 状态目录，继续查看和管理项目记忆。</p>
        {error && <Alert type="error" showIcon title={error} />}
        <Button size="large" loading={opening} type="primary" icon={<FolderOpen/>} onClick={() => select()}>选择状态目录</Button>
        <small className="line"><ShieldCheck/>仅在本机处理。旧库会自动升级，请先备份。</small>
        {windows && <div className="wsl-note">
          <Button icon={<Terminal/>} disabled={opening} onClick={() => select(true)}>接入 WSL 来源</Button>
          <div>先选择 Windows 本地状态目录，可用空文件夹。无需安装 Linux 版 CHM。</div>
          <details><summary>单独打开已有 Linux 记忆库</summary>
          需要发行版默认用户的 <code>~/.local/bin/chm</code>。点击「选择状态目录」并输入库路径。
          <code className="wsl-example">\\wsl.localhost\Ubuntu\home\alex\.chm</code>
          </details>
        </div>}
      </div>
    </div>
  </div>;
}

createRoot(document.getElementById("root")!).render(
  <ConfigProvider locale={zhCN} theme={{
    token: {
      colorPrimary: "#202020", colorLink: "#424242", colorText: "#202020", colorTextSecondary: "#676767",
      colorBorder: "#dedede", colorBgTextHover: "#0000000a", colorInfo: "#525252",
      borderRadius: 10, controlHeight: 34,
      fontFamily: '"Segoe UI", "Microsoft YaHei UI", "PingFang SC", "Noto Sans CJK SC", sans-serif',
    },
    components: {
      Menu: { itemBg: "transparent", itemSelectedBg: "#eaeaea", itemSelectedColor: "#171717",
        itemHeight: 37, itemMarginInline: 0, itemMarginBlock: 2, itemBorderRadius: 9 },
      Tree: { colorBgContainer: "transparent", nodeSelectedBg: "#ebebeb", titleHeight: 36 },
      Button: { primaryShadow: "none", defaultShadow: "none", fontWeight: 500, borderRadius: 18 },
      Modal: { borderRadiusLG: 18 },
    },
  }}><App/></ConfigProvider>,
);
