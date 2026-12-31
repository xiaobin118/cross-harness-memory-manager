import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { join, resolve } from "node:path";

// A native build only. Use the artifact path reported by Cargo even when
// the developer has overridden CARGO_TARGET_DIR or configured a target.
const triple = execFileSync("rustc", ["-vV"], { encoding: "utf8" }).match(/^host: (\S+)/m)[1];
const args = ["build", "--locked", "--bin", "chm", "--message-format=json-render-diagnostics"];
if (process.argv.includes("--release")) args.push("--release");
const output = execFileSync("cargo", args, {
  cwd: resolve(".."), stdio: ["ignore", "pipe", "inherit"], encoding: "utf8",
});
const artifact = output.trim().split("\n").map(line => JSON.parse(line))
  .find(row => row.target?.name === "chm" && row.executable);
const dir = "src-tauri/binaries";
mkdirSync(dir, { recursive: true });
copyFileSync(artifact.executable, join(dir, "chm-sidecar-" + triple + (process.platform === "win32" ? ".exe" : "")));
