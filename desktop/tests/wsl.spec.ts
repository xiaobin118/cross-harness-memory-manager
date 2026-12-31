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
