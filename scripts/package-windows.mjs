// Windows 快速打包：sidecar -> (desktop release + 前端并行) -> Tauri NSIS。
// 与普通 desktop:build 的区别：
//   1. 使用 .cargo/config.toml 的 release 增量编译 + strip，workspace crate opt-level 2；
//   2. desktop 的 cargo 编译与前端 tsc/vite 并行；
//   3. 前端已单独构建，跳过 Tauri 的 beforeBuildCommand，避免重复构建；
//   4. 只产出 NSIS 安装包，不生成需要签名私钥的 updater 增量文件。
// 用法：node scripts/package-windows.mjs   （或 npm run desktop:build:fast）
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const frontend = join(root, "frontend");
const installer = join(root, "target", "release", "bundle", "nsis", "MailX_0.9.2_x64-setup.exe");
const isWindows = process.platform === "win32";

function ensureCargoOnPath() {
  const probe = spawnSync(isWindows ? "where" : "which", ["cargo"], { encoding: "utf8" });
  if (probe.status === 0 && probe.stdout.trim()) return;

  const toolchains = join(homedir(), ".rustup", "toolchains");
  if (!existsSync(toolchains)) return;
  const bins = readdirSync(toolchains)
    .filter((name) => name.includes(isWindows ? "windows-msvc" : "windows-gnu"))
    .map((name) => join(toolchains, name, "bin"))
    .filter((dir) => existsSync(join(dir, isWindows ? "cargo.exe" : "cargo")))
    .sort();
  if (bins.length) {
    const separator = isWindows ? ";" : ":";
    process.env.PATH = `${bins.at(-1)}${separator}${process.env.PATH ?? ""}`;
  }
}

function run(label, command, args, options = {}) {
  return new Promise((resolveRun, rejectRun) => {
    const started = Date.now();
    const child = spawn(command, args, { cwd: root, stdio: "inherit", shell: false, ...options });
    child.on("error", rejectRun);
    child.on("close", (code) => {
      const seconds = ((Date.now() - started) / 1000).toFixed(1);
      if (code === 0) {
        console.log(`[${label}] 完成（${seconds}s）`);
        resolveRun();
      } else {
        rejectRun(new Error(`${label} 失败，退出码 ${code}`));
      }
    });
  });
}

async function buildFrontend() {
  await run("tsc", process.execPath, ["node_modules/typescript/bin/tsc", "-b", "--pretty", "false"], { cwd: frontend });
  await run("vite", process.execPath, ["node_modules/vite/bin/vite.js", "build"], { cwd: frontend });
}

async function main() {
  ensureCargoOnPath();
  const started = Date.now();

  await run("sidecar", process.execPath, ["scripts/mcp-sidecar.mjs", "--release"]);

  // cargo 与前端构建互不冲突：前者只写 target，后者只写 frontend/dist。
  await Promise.all([
    run("cargo", "cargo", ["build", "--release", "-p", "mailx-desktop"]),
    buildFrontend(),
  ]);

  const tauriConfig = JSON.stringify({
    build: { beforeBuildCommand: "" },
    bundle: { createUpdaterArtifacts: false },
  });
  await run("tauri", process.execPath, [
    "scripts/tauri.mjs",
    "build",
    "--bundles",
    "nsis",
    "--config",
    tauriConfig,
  ]);

  if (!existsSync(installer)) throw new Error(`安装包未生成：${installer}`);
  const hash = createHash("sha256").update(readFileSync(installer)).digest("hex");
  const size = statSync(installer).size;
  console.log(`安装包：${installer}`);
  console.log(`大小：${size} 字节（${(size / 1024 / 1024).toFixed(2)} MiB）`);
  console.log(`SHA-256：${hash}`);
  console.log(`总计：${((Date.now() - started) / 1000).toFixed(1)}s`);
}

main().catch((error) => {
  console.error(error instanceof Error ? error.message : error);
  process.exitCode = 1;
});
