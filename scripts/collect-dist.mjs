// 校验并整理构建产物：dist/pdf-opener.exe 与 dist/pdf-opener-setup-<版本>.exe
import { copyFileSync, existsSync, mkdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const outDir = join(root, "dist");
const release = join(root, "src-tauri", "target", "release");
const version = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).version;

mkdirSync(outDir, { recursive: true });

const exe = join(release, "pdf-opener.exe");
if (!existsSync(exe)) throw new Error(`找不到主程序：${exe}`);
const portable = join(outDir, "pdf-opener.exe");
copyFileSync(exe, portable);

const setup = join(outDir, `pdf-opener-setup-${version}.exe`);
if (!existsSync(setup)) throw new Error(`找不到安装包：${setup}`);

console.log(`portable  : ${portable}  ${(statSync(portable).size / 1048576).toFixed(2)} MB`);
console.log(`installer : ${setup}  ${(statSync(setup).size / 1048576).toFixed(2)} MB`);
