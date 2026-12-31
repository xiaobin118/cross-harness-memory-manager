import { test, expect } from "@playwright/test";

test.use({
  userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/132.0.0.0 Safari/537.36",
  viewport: { width: 960, height: 600 },
});

// Model a Windows picker and its per-directory session. These paths never reach the filesystem.
test("WSL libraries show the Linux location and switch without carrying over context", async ({ page }) => {
  await page.addInitScript(() => {
    const ubuntu = "\\\\wsl.localhost\\Ubuntu-24.04\\home\\alex\\项目 1\\.chm";
    const debian = "\\\\wsl$\\Debian\\home\\dev\\.chm";
    const local = "C:\\Lab\\.chm";
    const picks = [ubuntu, null, debian, local];
    let active = "";
    const entry = { memory_id: "shared-id", version: 1 };
    Object.assign(window, { __TAURI_INTERNALS__: {
      invoke: async (cmd: string, args: { dir: string; request: { kind: string } }) => {
        if (cmd === "select_state") {
          const dir = picks.shift();
          if (dir) active = dir;
          return dir;
        }
        if (cmd !== "run" || args.dir !== active) throw "library-changed";
        const name = active === ubuntu ? "Ubuntu" : active === debian ? "Debian" : "Windows";
        switch (args.request.kind) {
          case "roots": return { roots: [{ id: "r", harness: "dsh", path: "/demo", project: "Demo" }] };
          case "health": case "status": return { items: [] };
          case "diagnose": return { items: [{ ...entry, reasons: [] }] };
          case "context": return { items: [{ ...entry, body: name + " fixture" }], warnings: [] };
          default: throw "invalid-input";
        }
      },
    } });
  });
  await page.goto("/");
  await page.getByText("单独打开已有 Linux 记忆库").click();
  await expect(page.getByText("~/.local/bin/chm")).toBeInViewport();
  await expect(page.getByText("\\\\wsl.localhost\\Ubuntu\\home\\alex\\.chm")).toBeInViewport();
  await page.getByRole("button", { name: "选择状态目录" }).click();
  const state = page.locator(".state");
  const change = state.getByRole("button", { name: "切换目录" });
  const body = page.locator(".context");
  await expect(state).toContainText("WSL · Ubuntu-24.04");
  await expect(state.locator(".path")).toHaveText("/home/alex/项目 1/.chm");
  await page.locator(".entry").click();
  await expect(body).toHaveText("Ubuntu fixture");
  await change.click(); // Cancel keeps the active session.
  await expect(body).toHaveText("Ubuntu fixture");
  await change.click();
  await expect(state).toContainText("WSL · Debian");
  await expect(state.locator(".path")).toHaveText("/home/dev/.chm");
  await expect(body).toHaveCount(0);
  await page.locator(".entry").click();
  await expect(body).toHaveText("Debian fixture");
  await change.click();
  await expect(state).toContainText("本地状态目录");
  await expect(state.locator(".path")).toHaveText("C:\\Lab\\.chm");
  await expect(body).toHaveCount(0);
  await page.locator(".entry").click();
  await expect(body).toHaveText("Windows fixture");
});

test("WSL failures explain recovery without falling back to Windows", async ({ page }) => {
  await page.addInitScript(() => {
    const errors = ["wsl-unavailable", "wsl-cli-unavailable", "wsl-state-unavailable"];
    let first = true;
    Object.assign(window, { __TAURI_INTERNALS__: {
      invoke: async (cmd: string) => {
        if (cmd === "select_state") {
          if (first) {
            first = false;
            throw "wsl-invalid-path";
          }
          return "\\\\wsl$\\Ubuntu\\home\\alex\\.chm";
        }
        throw errors.shift() ?? "invalid-input";
      },
    } });
  });
  await page.goto("/");
  const open = page.getByRole("button", { name: "选择状态目录" });
  await open.click();
  await expect(page.getByText(/WSL 路径无效.*不会改用 Windows/)).toBeVisible();
  await open.click();
  await expect(page.getByText(/无法启动 WSL.*不会改用 Windows/)).toBeVisible();
  const retry = page.getByRole("button", { name: /重\s*试/ });
  await retry.click();
  await expect(page.getByText(/~\/\.local\/bin\/chm.*不会改用 Windows/)).toBeVisible();
  await retry.click();
  await expect(page.getByText(/无法打开 WSL 状态目录.*不会改用 Windows/)).toBeVisible();
  await expect(page.locator(".state")).toContainText("WSL · Ubuntu");
});

test("changing the selected distro clears previous candidates and key consent", async ({ page }) => {
  const calls: string[] = [];
  await page.exposeFunction("recordCall", (kind: string) => { calls.push(kind); });
  await page.addInitScript(() => {
    Object.assign(window, { __TAURI_INTERNALS__: {
      invoke: async (cmd: string, args: { request: { kind: string; location: { distribution: string } } }) => {
        if (cmd === "select_state") return "C:\\Lab\\.chm";
        const { kind, location } = args.request;
        await (window as unknown as { recordCall: (kind: string) => Promise<void> }).recordCall(kind);
        switch (kind) {
          case "roots": return { roots: [] };
          case "wslList": return { distributions: ["Ubuntu", "Debian"] };
          case "wslDiscover": return { configured: false, discovery: {
            warnings: [], truncated: false, candidates: [{
              harness: "codex", access: "sealed", supported: 1, inventory_only: 0,
              id: location.distribution, path: "/home/" + location.distribution + "/.codex/memories",
            }],
          } };
          default: throw "unexpected-command";
        }
      },
    } });
  });
  await page.goto("/");
  await page.getByRole("button", { name: "接入 WSL 来源" }).click();
  const dialog = page.getByRole("dialog");
  const find = dialog.getByRole("button", { name: "查找记忆" });
  await expect(find).toBeDisabled();
  for (const distribution of ["Ubuntu", "Debian"]) {
    await dialog.locator(".ant-select").first().click();
    await page.locator(".ant-select-item-option").filter({ hasText: distribution }).click();
    await expect(dialog.getByText(/memories/)).toHaveCount(0);
    await find.click();
    const source = dialog.locator(".wsl-results label");
    await expect(source).toContainText(distribution);
    await expect(source.getByRole("checkbox")).not.toBeChecked();
    await source.click();
    await dialog.locator(".ant-select input").last().fill("Demo");
    const enroll = dialog.getByRole("button", { name: "登记并扫描" });
    await expect(enroll).toBeDisabled();
    await dialog.getByText(/Windows 凭据管理器/).click();
    await expect(enroll).toBeEnabled();
  }
  await dialog.getByRole("button", { name: /取\s*消/ }).click();
  await expect(dialog).toHaveCount(0);
  expect(calls).toEqual(["roots", "wslList", "wslDiscover", "wslDiscover"]);
});
