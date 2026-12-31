import { test, expect, type Page, type TestInfo } from "@playwright/test";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, renameSync, writeFileSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { DatabaseSync } from "node:sqlite";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";

const binary = resolve("src-tauri/binaries", readdirSync("src-tauri/binaries").find(file => file.startsWith("chm-sidecar-"))!);
const driver = resolve(process.env.CARGO_TARGET_DIR || "src-tauri/target", "debug/examples",
  process.platform === "win32" ? "test_bridge.exe" : "test_bridge");

function fixture(info: TestInfo) {
  const root = info.outputPath("workspace");
  const state = join(root, "state");
  mkdirSync(state, { recursive: true });
  function cli(...args: string[]) {
    return JSON.parse(execFileSync(binary, ["--state-dir", state, "--json", "memory", ...args], { encoding: "utf8" }));
  }
  function register(project: string, harness: string, folder = harness) {
    const path = join(root, project, folder);
    mkdirSync(path, { recursive: true });
    cli("root", "add", "--project", project, "--harness", harness, "--path", path);
    return path;
  }
  return { state, cli, register };
}

// Replace only the OS directory dialog and IPC transport. The Rust dispatcher
// and its child process are the same ones used in the desktop application.
async function open(page: Page, state: string, action = "选择状态目录") {
  const requests: string[] = [];
  const child = spawn(driver, [state, binary], { stdio: ["pipe", "pipe", "inherit"] });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  page.on("close", () => { child.stdin.end(); });
  await page.exposeFunction("desktopInvoke", async (name: string, args: { dir: string; request: { kind: string } }) => {
    if (name === "select_state") return state;
    expect(name).toBe("run");
    expect(args.dir).toBe(state);
    requests.push(args.request.kind);
    child.stdin.write(JSON.stringify(args.request) + "\n");
    const response = JSON.parse((await lines.next()).value!);
    if (response.Err) return { error: response.Err };
    return response.Ok;
  });
  await page.addInitScript(() => {
    Object.assign(window, {
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args: unknown) => {
          const result = await (window as unknown as { desktopInvoke: (cmd: string, args: unknown) =>
            Promise<{ error?: string }> }).desktopInvoke(cmd, args);
          if (result?.error) throw result.error;
          return result;
        },
      },
    });
  });
  await page.goto("/");
  await page.getByRole("button", { name: action }).click();
  return requests;
}

async function screenshot(page: Page, name: string) {
  if (!process.env.CHM_SCREENSHOTS) return;
  await page.screenshot({
    path: "screenshots/" + name + ".png", animations: "disabled",
  });
}

test("Windows library manages real WSL sources without a guest CHM", async ({ page }, info) => {
  const distro = process.env.CHM_TEST_WSL;
  test.skip(process.platform !== "win32" || !distro, "Set CHM_TEST_WSL to an installed distribution");
  test.setTimeout(180_000);
  // Keep the distro alive until the test ends. Only this temporary tree is
  // used, including during enrollment's second inventory.
  const fixtureProcess = spawn("wsl.exe", ["-d", distro!, "--cd", "/", "--exec", "/usr/bin/python3", "-I", "-c", `
import tempfile, pathlib, sys
with tempfile.TemporaryDirectory(prefix="chm-desktop-", dir="/tmp") as home:
    p = pathlib.Path(home)
    d = p / "果 园/.dsh/memory"
    c = p / ".claude/projects/demo/memory"
    x = p / ".codex/memories"
    for folder in [d, c, x/"rollout_summaries", p/".dsh/memory"]:
        folder.mkdir(parents=True)
    (d/"topic.md").write_text("orchard 第一版")
    (c/"shared.md").write_text("Claude fixture")
    (x/"MEMORY.md").write_text("privatehandbook")
    (x/"rollout_summaries/r.md").write_text("privaterollout")
    (p/".dsh/memory/profile.md").write_text("inventory")
    print(home, flush=True)
    for command in sys.stdin:
        if command.strip() == "edit":
            (d/"tmp").write_text("orchard 第二版")
            (d/"tmp").replace(d/"topic.md")
        elif command.strip() == "link":
            (d/"foreign.md").symlink_to(c/"shared.md")
        elif command.strip() == "rotate":
            d.rename(d.parent/"old")
            d.mkdir()
            (d/"topic.md").write_text("replacement")
        print("done", flush=True)
`], { stdio: ["pipe", "pipe", "inherit"] });
  const lines = createInterface({ input: fixtureProcess.stdout })[Symbol.asyncIterator]();
  const exited = new Promise(resolve => fixtureProcess.once("exit", resolve));
  const edit = async (command: string) => {
    fixtureProcess.stdin.write(command + "\n");
    expect((await lines.next()).value).toBe("done");
  };
  try {
    const home = (await lines.next()).value!;
    expect(home).toMatch(/^\/tmp\/chm-desktop-[a-z0-9_]+$/);
    const { state, cli, register } = fixture(info);
    const project = "Orchard";
    const requests = await open(page, state, "接入 WSL 来源");
    const dialog = page.getByRole("dialog");
    await expect(dialog).toBeVisible();
    await dialog.locator(".ant-select").first().click();
    await page.locator(".ant-select-item-option").filter({ has: page.getByText(distro!, { exact: true }) }).click();
    await dialog.getByText("自定义 Linux 主目录或 Claude 目录").click();
    await dialog.getByPlaceholder("/home/alex").fill(home);
    await dialog.getByPlaceholder(/~\/work/).fill("~/果 园");
    await dialog.getByText("自定义 Linux 主目录或 Claude 目录").click();
    await dialog.getByRole("button", { name: "查找记忆" }).click();
    const candidates = dialog.locator(".wsl-results label");
    await expect(candidates).toHaveCount(4);
    expect(cli("root", "list").roots).toHaveLength(0);
    await expect(candidates.filter({ hasText: "0 可采集" }).getByRole("checkbox")).toBeDisabled();
    await candidates.filter({ hasText: "Codex" }).click();
    await expect(dialog.getByText(/Windows 凭据管理器/)).toBeVisible();
    await candidates.filter({ hasText: "Codex" }).click();
    await candidates.filter({ hasText: "果 园" }).click();
    await candidates.filter({ hasText: "Claude" }).click();
    const confirm = dialog.getByRole("button", { name: "登记并扫描" });
    await expect(confirm).toBeDisabled();
    await dialog.locator(".ant-select input").last().fill(project);
    await screenshot(page, "wsl-sources");
    await confirm.click();
    await expect(dialog).toHaveCount(0);
    expect(requests).not.toContain("initSystemKey");
    expect(requests).toContain("wslEnroll");
    const roots = cli("root", "list").roots;
    expect(roots).toHaveLength(2);
    const status = () => cli("load-status", "--project", project, "--file-names").items
      .find((e: { file_name: string }) => e.file_name === "topic.md");
    const first = status();
    expect(first.version).toBe(1);
    const target = roots.find((r: { harness: string }) => r.harness === "claude");
    expect(() => execFileSync(binary, ["--state-dir", state, "--json", "memory", "projection", "bind",
      first.memory_id, "--root", target.id, "--path", "shared.md"], { stdio: "pipe" })).toThrow(/projection-denied/);
    const topic = page.locator(".entry").filter({ hasText: "topic.md" });
    await expect(topic).toHaveAttribute("title", first.memory_id);
    await topic.click();
    await expect(page.locator(".context")).toContainText("orchard 第一版");
    await expect(page.getByRole("button", { name: "预览回写" })).toBeDisabled();
    await page.keyboard.press("Escape");
    await edit("edit");
    writeFileSync(join(register(project, "dsh"), "windows.md"), "orchard Windows");
    await page.getByRole("button", { name: "刷新", exact: true }).click();
    await expect(page.getByRole("button", { name: "检查根目录" })).toBeVisible();
    await page.getByRole("button", { name: "扫描项目" }).click();
    expect(requests).toContain("scan");
    await expect(page.getByText(/扫描完成，处理了/)).toBeVisible();
    const latest = status();
    expect(latest).toMatchObject({ memory_id: first.memory_id, source_id: first.source_id, version: 2 });
    await info.attach("windows-wsl-versions.json", {
      body: JSON.stringify({ first, latest }, null, 2), contentType: "application/json",
    });
    expect(cli("search", "--project", project, "orchard").memories).toHaveLength(2);
    await expect(topic).toContainText("v2");
    await topic.click();
    await expect(page.locator(".context")).toContainText("orchard 第二版");
    await page.getByRole("menuitem", { name: "根目录" }).click();
    await expect(page.getByText("WSL · " + distro, { exact: true })).toHaveCount(2);
    await page.getByRole("button", { name: "接入 WSL 来源" }).click();
    await expect(dialog).toBeVisible();
    await page.keyboard.press("Escape");

    // Separate library, random pipe key. Never access the real keyring.
    const opts = ["--wsl", distro!, "--wsl-home", home, "--workspace", "~/果 园"];
    const discover = () => cli("discover", ...opts).discovery.candidates as { id: string; harness: string; origin: string }[];
    const all = discover();
    const sealed = all.find(c => c.harness === "codex")!;
    const run = (id: string) => execFileSync(binary, ["--state-dir", info.outputPath("sealed"), "--key-stdin",
      "--json", "memory", "agent", "manage", "--project", project, ...opts, "--accept", id],
      { input: randomBytes(32), encoding: "utf8", stdio: "pipe" });
    const captured = run(sealed.id);
    expect(captured).not.toMatch(/privatehandbook|privaterollout/);
    expect(JSON.parse(captured).management.items.map((item: { next: string }) => item.next))
      .toEqual(["keep-private", "keep-private"]);
    await edit("link");
    expect(discover().some(c => c.origin === "dsh-project")).toBe(false);
    await edit("rotate");
    expect(() => run(all.find(c => c.origin === "dsh-project")!.id)).toThrow(/stale-version/);
  } finally {
    fixtureProcess.stdin.end();
    await exited;
  }
});

test("scoped results, ordinary context, cancel, apply, undo, target drift and review", async ({ page }, info) => {
  const { register, cli, state } = fixture(info);
  const project = "Atlas";
  const dsh = register(project, "dsh");
  const claude = register(project, "claude");
  const other = register("Sandbox", "dsh");
  const topic = join(dsh, "release.md");
  const file = join(claude, "shared.md");
  const baseline = "# 发布检查清单\r\n\r\n- 保留最近一次构建缓存。\r\n";
  const next = "# 发布检查清单\n\n- 检查构建缓存是否过期。\n- 在预发布环境运行回归测试。\n";
  writeFileSync(topic, baseline);
  writeFileSync(join(other, "release.md"), "构建缓存 · 隔离项目");
  const first = cli("scan", "--project", project).items[0];
  const root = cli("root", "list").roots.find((r: { harness: string }) => r.harness === "claude");
  const binding = cli("projection", "bind", first.memory_id, "--root", root.id, "--path", "shared.md").binding;
  cli("apply", cli("projection", "plan", binding.binding_id).plan.plan_id);
  writeFileSync(topic, next);
  writeFileSync(join(dsh, "pipeline.md"), "流水线 · 构建缓存与工作目录分开维护。");
  writeFileSync(join(dsh, "build.md"), "新分支的构建缓存按项目划分。");
  writeFileSync(join(dsh, "readme.md"), "无关条目，不应出现在搜索结果中。");
  cli("scan");
  const results = cli("search", "构建缓存", "--project", project).memories;
  const requests = await open(page, state);
  const search = page.getByPlaceholder(/搜索项目记忆/);
  await expect(page.getByTitle("Sandbox")).toBeVisible();
  await page.getByRole("menuitem", { name: "根目录" }).click();
  await expect(page.getByText("根目录与扫描状态")).toBeVisible();
  await expect(page.getByText("已扫描", { exact: true })).toHaveCount(2);
  await page.getByRole("menuitem", { name: "记忆库" }).click();
  await search.fill("构建缓存");
  await search.press("Enter");
  await expect(page.locator(".entry")).toHaveCount(results.length);
  await expect(page.locator(".entry-name").filter({ hasText: "release.md" })).toHaveCount(1);
  await screenshot(page, "library");
  expect(await page.locator(".entry").evaluateAll(buttons => buttons.map(b => b.getAttribute("title"))))
    .toEqual(results.map((r: { memory_id: string }) => r.memory_id));
  const select = async () => {
    await page.getByTitle(first.memory_id).click();
    await expect(page.locator(".identity")).toContainText(first.memory_id);
  };
  await select();
  await expect(page.locator(".detail-title")).toContainText("v2");
  await expect(page.locator(".context")).toContainText("在预发布环境运行回归测试");
  await expect(page.getByText("正文来源")).toBeVisible();
  await screenshot(page, "search");

  const preview = async () => {
    await page.getByRole("button", { name: "预览回写" }).click();
    await page.locator(".ant-select").click();
    await page.locator(".ant-select-item-option").first().click();
    await page.getByRole("checkbox").check();
    await page.getByRole("button", { name: "生成预览" }).click();
    await expect(page.locator(".diff")).toContainText("发布检查清单");
  };
  await preview();
  await screenshot(page, "projection");
  await page.getByRole("button", { name: /取.*消/ }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(requests).not.toContain("apply");
  expect(requests).toContain("discardPreview");
  expect(readFileSync(file, "utf8")).toBe(baseline);

  await preview();
  await page.getByRole("button", { name: "确认回写" }).click();
  await expect(page.getByText(/回写成功/)).toBeVisible();
  expect(readFileSync(file, "utf8")).toBe(next);
  await select();
  await expect(page.locator(".confirmed")).toContainText("文件发布已确认");
  await expect(page.locator(".context")).toContainText("在预发布环境运行回归测试");
  await screenshot(page, "published");
  await page.getByRole("button", { name: "撤销回写" }).click();
  await page.locator(".ant-select").click();
  await page.locator(".ant-select-item-option").first().click();
  await page.getByRole("button", { name: "生成预览" }).click();
  await expect(page.locator(".diff")).toContainText("发布检查清单");
  await screenshot(page, "undo");
  await page.getByRole("button", { name: "确认撤销" }).click();
  await expect(page.getByText(/撤销成功/)).toBeVisible();
  expect(readFileSync(file, "utf8")).toBe(baseline);

  await select();
  await preview();
  writeFileSync(file, "外部编辑 · 请保留。");
  await page.getByRole("button", { name: "确认回写" }).click();
  await expect(page.getByText(/版本冲突/)).toBeVisible();
  expect(readFileSync(file, "utf8")).toBe("外部编辑 · 请保留。");
  await page.getByRole("menuitem", { name: /冲突审阅/ }).click();
  await select();
  await page.getByRole("button", { name: "审阅冲突" }).click();
  await page.getByText("保留中央版本 v2").click();
  await screenshot(page, "review");
  await page.getByRole("button", { name: "确认裁决" }).click();
  await expect(page.getByText(/已完成审阅/)).toBeVisible();
  expect(cli("conflicts", "list").conflicts).toEqual([]);
  expect(readFileSync(file, "utf8")).toBe("外部编辑 · 请保留。");
});

test("curation preserves routing, requires explicit versions and separates analysis from policy", async ({ page }, info) => {
  const { register, cli, state } = fixture(info);
  const project = "Atlas";
  const dsh = register(project, "dsh");
  const sandbox = register("Sandbox", "dsh");
  const note = "发布前必须运行所有测试。\n有效期至：2020-01-01";
  for (const file of ["release.md", "deploy.md"]) writeFileSync(join(dsh, file), note);
  writeFileSync(join(dsh, "style.md"), "文档用中英文双语编写。");
  writeFileSync(join(dsh, "team.md"), "周五下午发布。");
  writeFileSync(join(sandbox, "foreign.md"), "其他项目");
  cli("scan");
  // Only age this test's synthetic revision. Keep the machine clock untouched.
  const aged = cli("search", "周五", "--project", project).memories[0].memory_id;
  const db = new DatabaseSync(join(state, "memory.sqlite3"));
  try {
    const guard = db.prepare("SELECT sql FROM sqlite_schema WHERE name='events_no_update'").get()!;
    db.exec("BEGIN; DROP TRIGGER events_no_update;");
    db.prepare("UPDATE events SET observed_at=unixepoch()-8*86400 WHERE memory_id=?").run(aged);
    db.exec(String(guard.sql) + "; COMMIT;");
  } finally { db.close(); }
  const friday = () => cli("recall", "--cwd", dsh, "--query", "周五").items;
  const config = join(state, "recall.json");
  const routes = { schema_version: 1, projects: [{ cwd: dsh, project }], global: [] };
  writeFileSync(config, JSON.stringify(routes));
  const baseline = cli("agent", "curate", "--project", project).curation;
  const requests = await open(page, state);
  await page.getByRole("menuitem", { name: "记忆整理" }).click();
  const rows = page.locator(".curate-row:not(.curate-head)");
  await expect(rows).toHaveCount(4);
  for (const row of baseline.items) {
    await expect(page.getByTitle(row.memory_id)).toContainText("v" + row.version);
  }
  expect(requests).not.toContain("analyze");
  expect(requests).not.toContain("context");
  const dialog = page.getByRole("dialog");
  const settings = page.getByRole("button", { name: "自动召回设置" });
  await settings.click();
  await dialog.getByText(/闲置 7 天/).click();
  await dialog.getByRole("button", { name: "保存设置" }).click();
  await expect(settings).toContainText("7 天休眠");
  const latest = () => cli("agent", "curate", "--project", project).curation;
  expect(latest().forget_after_days).toBe(7);
  await page.getByRole("button", { name: /固定此版本 style.md/ }).click();
  await dialog.getByRole("button", { name: "固定此版本" }).click();
  await expect(page.getByRole("button", { name: /取消固定 style.md/ })).toBeVisible();
  expect(latest().items.filter((item: { pinned: boolean }) => item.pinned)).toHaveLength(1);
  await page.getByText("休眠 1", { exact: true }).click();
  await expect(rows).toHaveCount(1);
  expect(friday()).toHaveLength(0);
  await page.getByRole("button", { name: /恢复并固定 team.md/ }).click();
  await dialog.getByRole("button", { name: "恢复并固定" }).click();
  await expect(page.getByText("没有休眠的记忆")).toBeVisible();
  expect(friday()[0].memory_id).toBe(aged);
  await page.getByText("全部 4", { exact: true }).click();
  await page.getByRole("button", { name: /取消固定 team.md/ }).click();
  await dialog.getByRole("button", { name: "取消固定" }).click();
  await expect(page.getByRole("button", { name: /恢复并固定 team.md/ })).toBeVisible();
  expect(friday()).toHaveLength(0);
  await page.getByRole("checkbox", { name: /选择 release.md/ }).check();
  await page.getByRole("checkbox", { name: /选择 deploy.md/ }).check();
  await screenshot(page, "curation");
  const analyze = page.getByRole("button", { name: /分析所选/ });
  await analyze.click();
  await dialog.getByRole("button", { name: /取\s*消/ }).click();
  expect(requests).not.toContain("analyze");
  await analyze.click();
  await dialog.getByRole("button", { name: "确认读取并分析" }).click();
  await expect(dialog).toContainText("正文相同");
  await expect(dialog).toContainText("已过有效期");
  await expect(dialog).not.toContainText("其他项目");
  await dialog.getByRole("button", { name: /完\s*成/ }).click();
  await analyze.click();
  writeFileSync(join(dsh, "release.md"), "另一个版本不可隐式授权");
  cli("scan");
  await dialog.getByRole("button", { name: "确认读取并分析" }).click();
  await expect(dialog).toContainText("版本冲突");
  await expect(dialog).not.toContainText("另一个版本不可隐式授权");
  await dialog.getByRole("button", { name: /取\s*消/ }).click();
  await settings.click();
  await dialog.getByText(/闲置 30 天/).click();
  writeFileSync(config, JSON.stringify(routes));
  await dialog.getByRole("button", { name: "保存设置" }).click();
  await expect(dialog).toContainText("已被其他人修改");
  expect(JSON.parse(readFileSync(config, "utf8"))).toEqual(routes);
  await dialog.getByRole("button", { name: /取\s*消/ }).click();
  await page.getByTitle("Sandbox").click();
  await expect(rows).toHaveCount(1);
  await expect(rows).toContainText("foreign.md");
  await expect(analyze).toBeDisabled();
});

test("curation reviews a bilingual pair with the configured local model", async ({ page }, info) => {
  test.skip(!process.env.CHM_CURATION_MODEL || !process.env.CHM_CURATION_PYTHON, "optional verified MiniLM and Python");
  test.setTimeout(150_000);
  const { register, cli, state } = fixture(info);
  const dsh = register("Atlas", "dsh");
  writeFileSync(join(dsh, "release.md"), "发布前必须运行所有测试。");
  writeFileSync(join(dsh, "deploy.md"), "All tests must be run before deployment.");
  cli("scan");
  await open(page, state);
  await page.getByRole("menuitem", { name: "记忆整理" }).click();
  await page.getByRole("checkbox", { name: /选择 release.md/ }).check();
  await page.getByRole("checkbox", { name: /选择 deploy.md/ }).check();
  await page.getByRole("button", { name: /分析所选/ }).click();
  const dialog = page.getByRole("dialog");
  await dialog.locator(".ant-select").click();
  await page.locator(".ant-select-item-option").filter({ hasText: "语义分析" }).click();
  await dialog.getByRole("button", { name: "确认读取并分析" }).click();
  await expect(dialog).toContainText("1 对相似内容", { timeout: 110_000 });
  await expect(dialog).toContainText("发布前必须运行所有测试。");
  await expect(dialog).toContainText("All tests must be run before deployment.");
  await screenshot(page, "semantic-review");
});

test("empty directory", async ({ page }, info) => {
  await open(page, fixture(info).state);
  await expect(page.getByText(/空库/)).toBeVisible();
});

test("welcome screen keeps the library picker visible", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("button", { name: "选择状态目录" })).toBeInViewport();
  await screenshot(page, "welcome");
});

test("focused reader preserves navigation and leaves Markdown links and media inert", async ({ page }, info) => {
  const { register, state, cli } = fixture(info);
  const dsh = register("Orchard", "dsh");
  const article = "# 交接笔记\n\n- 验证 **回归**\n\n[外部链接](https://example.invalid)\n" +
    "![远程图片](https://example.invalid/pixel.png)\n\n<img src='https://example.invalid/raw.png'>";
  writeFileSync(join(dsh, "交接笔记.md"), article);
  writeFileSync(join(dsh, "清单.md"), "另一个回归条目");
  cli("scan");
  const external: string[] = [];
  await page.route("https://example.invalid/**", route => {
    external.push(route.request().url());
    return route.abort();
  });
  const requests = await open(page, state);
  await page.setViewportSize({ width: 960, height: 600 });
  await expect(page.getByText("交接笔记.md", { exact: true })).toBeVisible();
  expect(requests).not.toContain("context");
  await page.getByRole("button", { name: "收起侧栏" }).click();
  await expect(page.locator("aside")).toBeHidden();
  await page.getByRole("button", { name: "展开侧栏" }).click();
  const search = page.getByPlaceholder(/搜索项目记忆/);
  await search.fill("回归");
  await search.press("Enter");
  await expect(page.getByRole("heading", { name: "搜索结果" })).toBeVisible();
  const target = page.locator(".entry").filter({ hasText: "交接笔记.md" });
  await target.click();
  await expect(search).toBeHidden();
  await expect(page.locator(".context h1")).toHaveText("交接笔记");
  await expect(page.locator(".context li strong")).toHaveText("回归");
  await expect(page.locator(".context a,.context img")).toHaveCount(0);
  await page.getByRole("button", { name: "查看原文" }).click();
  await expect(page.locator(".context pre")).toHaveText(article);
  await page.getByRole("button", { name: "排版阅读" }).click();
  await page.locator(".endpoint summary").click();
  await expect(page.getByText("绑定位置", { exact: false })).toBeVisible();
  await expect(page.locator(".endpoint-info")).toContainText("文件发布");
  await expect(page.getByRole("button", { name: "预览回写" })).toBeInViewport();
  expect(await page.evaluate(() => document.body.scrollWidth <= window.innerWidth &&
    document.querySelector(".reader")!.scrollWidth <= document.querySelector(".reader")!.clientWidth)).toBeTruthy();
  const next = page.getByRole("button", { name: "下一条" });
  await (await next.isEnabled() ? next : page.getByRole("button", { name: "上一条" })).click();
  await expect(page.locator(".context")).toHaveText("另一个回归条目");
  await page.keyboard.press("Escape");
  await expect(search).toHaveValue("回归");
  await expect(target).toBeFocused();
  await target.click();
  await page.keyboard.press("Control+k");
  await expect(search).toBeFocused();
  expect(external).toEqual([]);
});

test("canceling a new target preserves context, a second target and undo", async ({ page }, info) => {
  const { register, state, cli } = fixture(info);
  const source = join(register("Fresh", "dsh"), "rules.md");
  const canceled = join(register("Fresh", "claude", "first-choice"), "shared.md");
  const target = join(register("Fresh", "claude"), "shared.md");
  writeFileSync(source, "首次发布示例。");
  cli("scan");
  const requests = await open(page, state);
  const select = () => page.locator(".entry").click();
  const preview = async (undo = false, destination = target) => {
    await page.getByRole("button", { name: undo ? "撤销回写" : "预览回写" }).click();
    await page.locator(".ant-select").click();
    const options = page.locator(".ant-select-item-option");
    await (undo ? options.first() : options.filter({ hasText: destination })).click();
    if (!undo) await page.getByRole("checkbox").check();
    await page.getByRole("button", { name: "生成预览" }).click();
    await expect(page.locator(".diff")).toContainText("首次发布示例。");
  };
  await select();
  await expect(page.locator(".context")).toHaveText("首次发布示例。");
  await preview(false, canceled);
  await page.getByRole("button", { name: /取.*消/ }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(existsSync(target)).toBe(false);
  await page.getByRole("button", { name: "切换目录" }).click();
  await expect(page.locator(".identity")).toHaveCount(0);
  await select();
  await expect(page.locator(".context")).toHaveText("首次发布示例。");
  expect(requests.filter(kind => kind === "context")).toHaveLength(2);
  await preview();
  await page.getByRole("button", { name: "确认回写" }).click();
  await expect(page.getByText(/回写成功/)).toBeVisible();
  expect(readFileSync(target, "utf8")).toBe("首次发布示例。");
  expect(existsSync(canceled)).toBe(false);
  await select();
  await preview(true);
  await page.getByRole("button", { name: "确认撤销" }).click();
  await expect(page.getByText(/撤销成功/)).toBeVisible();
  expect(existsSync(target)).toBe(false);
  await select();
  await expect(page.locator(".context")).toHaveText("首次发布示例。");
  await preview();
  await page.getByRole("button", { name: /取.*消/ }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(existsSync(target)).toBe(false);
});

test("empty project, scan, no hit, project switch and failed scan", async ({ page }, info) => {
  const { state, register } = fixture(info);
  const root = register("Atlas", "dsh");
  const next = register("Orbit", "dsh");
  writeFileSync(join(root, "demo.md"), "图集");
  await open(page, state);
  await expect(page.getByText(/项目为空/)).toBeVisible();
  await page.getByRole("button", { name: "扫描项目" }).click();
  await page.locator(".entry").click();
  await expect(page.locator(".context")).toHaveText("图集");
  await page.keyboard.press("Control+k");
  const search = page.getByPlaceholder(/搜索项目记忆/);
  await search.fill("--state-dir");
  await search.press("Enter");
  await expect(page.getByText("没有匹配的记忆")).toBeVisible();
  await page.getByTitle("Orbit").click();
  await expect(page.getByText(/项目为空/)).toBeVisible();
  renameSync(next, next + "-offline");
  await page.getByRole("button", { name: "扫描项目" }).click();
  await expect(page.getByText(/扫描失败/)).toBeVisible();
});

test("only metadata is requested for restricted memories", async ({ page }, info) => {
  const { register, state } = fixture(info);
  const root = register("Private", "codex");
  writeFileSync(join(root, "MEMORY.md"), "never-render-this-synthetic-body");
  execFileSync(binary, ["--state-dir", state, "--json", "--key-stdin", "memory", "scan"], {
    input: randomBytes(32),
  });
  const requests = await open(page, state);
  await page.locator(".entry").click();
  await expect(page.getByText(/仅可查看元数据/)).toBeVisible();
  await expect(page.getByText("预览回写")).toHaveCount(0);
  await expect(page.locator("body")).not.toContainText("never-render-this-synthetic-body");
  expect(requests).not.toContain("context");
});

test("sidebar hides clean empty Claude projects but preserves other roots and reappears after scan", async ({ page }, info) => {
  const { register, state, cli } = fixture(info);
  const empty = "claude-E-Learning-empty";
  const blank = "claude-E-Learning-blank";
  const source = register(empty, "claude");
  writeFileSync(join(source, "MEMORY.md"), "inventory only");
  writeFileSync(join(register(blank, "claude"), "shared.md"), " \n\t　");
  register("Mixed", "claude");
  writeFileSync(join(register("Mixed", "dsh"), "topic.md"), "kept");
  cli("scan");
  register("Pending", "claude");
  register("Partial", "claude");
  cli("scan", "--project", "Partial");
  register("Partial", "dsh");
  expect(cli("root", "list")).not.toHaveProperty("empty_projects");
  expect(cli("root", "list", "--empty-projects").empty_projects.sort()).toEqual([blank, empty]);
  const calls = await open(page, state);
  const side = page.locator("aside");
  await expect(side.getByTitle("Mixed")).toBeVisible();
  await expect(side.getByTitle("Pending")).toBeVisible();
  await expect(side.getByTitle("Partial")).toBeVisible();
  await expect(side.getByTitle(empty)).toHaveCount(0);
  await expect(side.getByTitle(blank)).toHaveCount(0);
  await expect(page.locator(".entry")).toHaveCount(1);
  expect(calls.filter(kind => kind === "diagnose")).toHaveLength(1);
  expect(calls).not.toContain("context");
  await side.getByRole("button", { name: "显示空项目 · 2" }).click();
  await side.getByTitle(empty).click();
  await expect(page.getByText(/项目为空/)).toBeVisible();
  writeFileSync(join(source, "shared.md"), "restored");
  await page.getByRole("button", { name: "扫描项目" }).click();
  await side.getByRole("button", { name: "隐藏空项目 · 1" }).click();
  await expect(side.getByTitle(empty)).toBeVisible();
  await expect(side.getByTitle(blank)).toHaveCount(0);
  await page.locator(".entry").click();
  await expect(page.locator(".context")).toHaveText("restored");
  expect(cli("root", "list").roots).toHaveLength(7);
});

test("sidebar recovers when scanning the last visible project finds no memory", async ({ page }, info) => {
  const { register, state } = fixture(info);
  const folder = register("Claude-empty", "claude");
  await open(page, state);
  const side = page.locator("aside");
  await expect(side.getByTitle("Claude-empty")).toBeVisible();
  await page.getByRole("button", { name: "扫描项目" }).click();
  await expect(page.getByText("已扫描的项目暂无记忆")).toBeVisible();
  await expect(side.getByTitle("Claude-empty")).toHaveCount(0);
  await page.getByRole("button", { name: "查看空项目并重新扫描" }).click();
  await expect(side.getByTitle("Claude-empty")).toBeVisible();
  writeFileSync(join(folder, "shared.md"), "new");
  await page.getByRole("button", { name: "扫描项目" }).click();
  await expect(page.locator(".entry")).toHaveCount(1);
  await expect(side.getByText(/空项目/)).toHaveCount(0);
});

test("usage feedback separates current binding reports from adoption and opens only on demand", async ({ page }, info) => {
  const { register, state, cli } = fixture(info);
  const project = "Learning";
  const claude = join(register(project, "claude"), "shared.md");
  writeFileSync(claude, "Claude synthetic content");
  writeFileSync(join(register(project, "dsh"), "topic.md"), "DSH synthetic content");
  cli("scan");
  const calls = await open(page, state);
  const feedback = page.getByRole("menuitem", { name: "使用反馈" });
  await feedback.click();
  const panel = page.getByRole("region", { name: "来源反馈" });
  const signal = (name: string) => panel.getByRole("button", { name, exact: true });
  const rows = panel.locator(".binding-row");
  await expect(rows).toHaveCount(2);
  await expect(panel).toContainText("模型采纳未知");
  await expect(rows.filter({ hasText: "会话加载未知" })).toHaveCount(2);
  await expect(rows.filter({ hasText: "工具读取未知" })).toHaveCount(2);

  // Synthetic observations go through the real evidence API in a separate process.
  const { items } = cli("load-status", "--project", project);
  const observation = (harness: string, kind: string) => {
    const { memory_id, source_id, version, binding_position } =
      items.find((item: { harness: string }) => item.harness === harness);
    return { memory_id, source_id, version, binding_position, kind };
  };
  execFileSync(binary, ["--state-dir", state, "--json", "memory", "evidence", "record", "--project", project], {
    input: JSON.stringify({
      schema_version: 1, producer: "external", session_id: randomBytes(16).toString("hex"),
      observations: [observation("dsh", "session-loaded"), observation("claude", "tool-read")],
    }),
  });
  await page.getByRole("button", { name: "刷新", exact: true }).click();
  await expect(signal("DSH 会话加载")).toHaveText("1");
  await expect(signal("Claude 工具读取")).toHaveText("1");
  await expect(signal("DSH 工具读取")).toHaveText("0");
  await expect(signal("Claude 会话加载")).toHaveText("0");
  await expect(panel).toContainText("模型采纳未知");
  await expect(rows.filter({ hasText: "topic.md" })).toContainText("会话加载已报告");
  const sessions = page.getByRole("region", { name: "会话记录" });
  await expect(sessions).toContainText("会话加载");
  await expect(sessions).toContainText("工具读取");
  await expect(sessions).toContainText("未签名");
  await expect(sessions).toContainText("1 个会话 · 2 条报告");
  await panel.getByRole("heading", { name: "来源反馈" }).hover();
  await expect(page.getByRole("tooltip")).toHaveCount(0);
  await screenshot(page, "feedback");
  await signal("Claude 会话加载").click();
  await expect(rows).toHaveCount(0);
  await expect(panel).toContainText("暂无匹配的绑定记录");
  await signal("Claude 工具读取").click();
  await expect(rows).toHaveCount(1);
  await expect(rows).toContainText("shared.md");
  await expect(rows).toContainText("工具读取已报告");
  await expect(rows).toContainText("会话加载未知");
  expect(calls).not.toContain("context");
  await rows.click();
  await expect(page.locator(".context")).toHaveText("Claude synthetic content");

  // A previous tool report must not carry over to a new version.
  await page.keyboard.press("Escape");
  await feedback.click();
  await expect(signal("Claude 工具读取")).toHaveText("1");
  writeFileSync(claude, "Claude synthetic revision two");
  await page.getByRole("button", { name: "扫描项目" }).click();
  await expect(signal("Claude 工具读取")).toHaveText("0");
  await expect(signal("DSH 会话加载")).toHaveText("1");
  await expect(sessions).toContainText("历史或待刷新");
});

test("task feedback distinguishes source, consumer, output evidence and evaluated outcomes", async ({ page }, info) => {
  const { register, state, cli } = fixture(info);
  const project = "Learning";
  const cwd = info.outputPath("workspace", "project");
  mkdirSync(cwd);
  writeFileSync(join(register(project, "dsh"), "topic.md"), "orchard synthetic marker");
  writeFileSync(join(state, "recall.json"), JSON.stringify({
    schema_version: 1, projects: [{ cwd, project }], global: [],
  }));
  cli("scan");
  const calls = await open(page, state);
  await page.getByRole("menuitem", { name: "使用反馈" }).click();
  const tasks = page.getByRole("region", { name: "任务反馈" });
  await expect(tasks).toContainText("--activity");
  function activity(input: object, ...args: string[]) {
    return JSON.parse(execFileSync(binary, ["--state-dir", state, "--json", "memory", "activity", ...args],
      { encoding: "utf8", input: JSON.stringify(input) }));
  }
  const { memory_id, source_id, version, harness, scope } =
    cli("recall", "--cwd", cwd, "--query", "orchard").items[0];
  const revision = { memory_id, source_id, version };
  const items = [{ ...revision, harness, scope, level: "body" }];
  const { task } = activity({ consumer: "codex", status: "ok", items }, "record", "--cwd", cwd);
  activity({ consumer: "claude", status: "no-match", items: [] }, "record", "--cwd", cwd);
  activity({
    observed: true, adoption: [{ ...revision, verdict: "matched" }], outcome: "accepted", attempts: 2,
  }, "assess", "--project", project, "--task", task.task_id);
  await page.getByRole("button", { name: "刷新", exact: true }).click();
  await expect(tasks).toContainText("已记录 2 个任务");
  await expect(tasks).toContainText("已评估 1 个");
  await expect(tasks).toContainText("100.0%");
  const pending = tasks.locator("summary").filter({ hasText: "Claude" });
  await expect(pending).toContainText("无匹配");
  await expect(pending).toContainText("未核实");
  await expect(pending).toContainText("待评估");
  const codex = tasks.locator("summary").filter({ hasText: "Codex" });
  await expect(codex).toContainText("已上报吻合");
  await expect(codex).toContainText("通过 · 2 次");
  await codex.click();
  await expect(tasks).toContainText(task.task_id);
  await expect(tasks).toContainText("DSH · 项目 · 正文");
  await expect(tasks).toContainText("输出吻合");
  await expect(tasks).not.toContainText("synthetic marker");
  await expect(page.getByRole("region", { name: "会话记录" })).toContainText("暂无回执");
  expect(calls).not.toContain("context");
  await tasks.getByRole("heading").hover();
  await expect(page.getByRole("tooltip")).toHaveCount(0);
  activity({ consumer: "codex", status: "ok", items }, "observe", "--project", project, "--task", task.task_id);

  // A matching output can still fail the task. A current instruction can supersede history.
  for (const [consumer, verdict, outcome] of [
    ["claude", "contradicted", "accepted"], ["dsh", "matched", "mismatch"],
  ]) {
    const { task } = activity({ consumer, status: "ok", items }, "record", "--cwd", cwd);
    activity({
      observed: true, adoption: [{ ...revision, verdict }], outcome, attempts: 1,
    }, "assess", "--project", project, "--task", task.task_id);
  }
  await page.getByRole("button", { name: "刷新", exact: true }).click();
  await expect(tasks).toContainText("66.7%");
  await expect(codex).toContainText("调用端已上报");
  await codex.click();
  await tasks.getByRole("heading").hover();
  await expect(page.getByRole("tooltip")).toHaveCount(0);
  await screenshot(page, "task-feedback");
  await expect(tasks.locator("summary").filter({ hasText: "1 条相悖" })).toContainText("通过 · 1 次");
  await expect(tasks.locator("summary").filter({ hasText: "DSH" })).toContainText("未达要求");
});
