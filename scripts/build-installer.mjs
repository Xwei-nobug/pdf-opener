// 用本地 NSIS 编译安装包，避免 Tauri bundler 联网下载插件。
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const candidates = [
  process.env.NSIS_PATH && join(process.env.NSIS_PATH, "makensis.exe"),
  join(process.env.LOCALAPPDATA || "", "tauri", "NSIS", "makensis.exe"),
  join(process.env.ProgramFiles || "", "NSIS", "makensis.exe"),
  "makensis.exe",
].filter(Boolean);

const makensis = candidates.find((p) => p === "makensis.exe" || existsSync(p));
if (!makensis) {
  throw new Error("找不到 makensis.exe，请安装 NSIS 或设置 NSIS_PATH 环境变量");
}

mkdirSync(join(root, "dist"), { recursive: true });
console.log("makensis:", makensis);
const r = spawnSync(makensis, ["installer/pdf-opener.nsi"], {
  cwd: root,
  stdio: "inherit",
});
if (r.status !== 0) process.exit(r.status || 1);
console.log("installer done");
