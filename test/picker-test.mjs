// 用真实 Chromium 渲染 renderer/index.html，mock Tauri IPC 验证软件选择界面。
// 运行：node test/picker-test.mjs
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";
import { existsSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";

const require = createRequire(import.meta.url);
function loadPlaywright() {
  const candidates = [
    "playwright-core",
    process.env.PLAYWRIGHT_CORE,
    "D:/AgentWork/opencode-launcher/desktop/node_modules/playwright-core",
  ].filter(Boolean);
  for (const c of candidates) {
    try {
      return require(c).chromium;
    } catch { /* 继续找 */ }
  }
  throw new Error("找不到 playwright-core，请在项目里安装或设置 PLAYWRIGHT_CORE");
}
function findChrome() {
  if (process.env.CHROME_PATH) return process.env.CHROME_PATH;
  const root = process.env.LOCALAPPDATA && join(process.env.LOCALAPPDATA, "ms-playwright");
  if (root && existsSync(root)) {
    const dirs = readdirSync(root).filter((d) => d.startsWith("chromium-")).sort().reverse();
    for (const d of dirs) {
      for (const sub of ["chrome-win64/chrome.exe", "chrome-win/chrome.exe"]) {
        const p = join(root, d, sub);
        if (existsSync(p)) return p;
      }
    }
  }
  return undefined; // 交给 playwright 自己解析
}

const chromium = loadPlaywright();
const exe = findChrome();
const html = pathToFileURL(resolve("renderer/index.html")).href;

const base = [
  { id: "wps", name: "WPS Office", desc: "PDF 阅读、批注与编辑", path: "C:/wpspdf.exe", mark: "W", color: "#2f6bff", custom: false },
  { id: "zhiyun", name: "知云文献翻译", desc: "划词翻译 · 学术阅读", path: "C:/zhiyun.exe", mark: "知", color: "#0ea5a4", custom: false },
  { id: "zotero", name: "Zotero", desc: "文献管理与 PDF 批注", path: "C:/zotero.exe", mark: "Z", color: "#d8453b", custom: false },
  { id: "edge", name: "Microsoft Edge", desc: "系统自带 PDF 阅读", path: "C:/msedge.exe", mark: "E", color: "#0284c7", custom: false },
];
const system = [
  { id: "custom-chrome", name: "Chrome PDF Document", desc: "C:/chrome.exe", path: "C:/chrome.exe", mark: "C", color: "#e11d48", custom: false },
];

const state = {
  apps: base.slice(),
  system,
  disabled: [],
  order: [],
  custom: [],
  calls: [],
};

function ordered(list) {
  if (!state.order.length) return list.slice();
  const baseN = state.order.length;
  return list
    .map((a, i) => ({ a, k: state.order.indexOf(a.id) >= 0 ? state.order.indexOf(a.id) : baseN + i }))
    .sort((x, y) => x.k - y.k)
    .map((x) => x.a);
}
function allApps() {
  return ordered(state.apps.concat(state.custom));
}
function visibleApps() {
  return allApps().filter((a) => !state.disabled.includes(a.id));
}

const invoke = async (cmd, args = {}) => {
  state.calls.push([cmd, args]);
  switch (cmd) {
    case "get_initial_pdf":
      return "C:/docs/demo.pdf";
    case "get_status":
      return {
        apps: visibleApps(),
        isDefault: false,
        currentProgId: "KWPS.PDF.9",
        githubUrl: "https://github.com/Xwei-nobug/pdf-opener",
      };
    case "get_picker_data":
      return {
        installed: allApps().map((a) => ({ ...a, enabled: !state.disabled.includes(a.id) })),
        system: state.system.filter((s) => !state.custom.some((c) => c.id === s.id)),
      };
    case "set_app_enabled": {
      state.disabled = state.disabled.filter((id) => id !== args.id);
      if (!args.enabled) state.disabled.push(args.id);
      return { ok: true, apps: visibleApps() };
    }
    case "reorder_apps":
      state.order = args.order.slice();
      return { ok: true, apps: visibleApps() };
    case "add_custom_app": {
      const found = state.system.find((s) => s.path === args.path);
      const entry = found
        ? { ...found, custom: true }
        : { id: "custom-" + args.path, name: args.name, desc: args.path, path: args.path, mark: "?", color: "#6b7280", custom: true };
      state.custom.push(entry);
      return { ok: true, apps: visibleApps() };
    }
    case "remove_custom_app": {
      state.custom = state.custom.filter((a) => a.id !== args.id);
      return { ok: true, apps: visibleApps() };
    }
    case "open_github":
    case "open_with":
    case "open_with_path":
    case "quit":
    case "open_default_settings":
    case "install_and_default":
    case "restore_association":
      return { ok: true };
    default:
      throw new Error("mock 未实现的命令：" + cmd);
  }
};

const browser = await chromium.launch({ executablePath: exe, headless: true });
const page = await browser.newPage({ viewport: { width: 620, height: 520 } });
await page.addInitScript((fnSource) => {
  // 把 mock 的 invoke 注入页面；state 通过 window.__mockState 访问。
  window.__TAURI__ = {
    core: { invoke: (cmd, args) => window.__mockInvoke(cmd, args || {}) },
    window: { getCurrentWindow: () => ({ startDragging: () => {} }) },
  };
}, null);
await page.exposeFunction("__mockInvoke", invoke);
await page.goto(html);
await page.waitForSelector("#appList .app-card");

const results = [];
const check = (name, ok, extra = "") => {
  results.push({ name, ok, extra });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${extra ? "  " + extra : ""}`);
};

const names = async (sel) => page.$$eval(sel, (els) => els.map((e) => e.textContent.trim()));
const cardNames = () => page.$$eval("#appList .app-card strong", (els) => els.map((e) => e.textContent.trim()));
const pickerCards = () => page.$$eval('#pickerList .picker-card[data-kind="installed"]', (els) => els.map((e) => ({ id: e.dataset.id, name: e.dataset.name })));

check("初始选择框 4 个程序", (await cardNames()).length === 4, (await cardNames()).join(" / "));
check(
  "左下角是设置、无独立软件选择按钮",
  (await page.locator("#btnSettings").count()) === 1 && (await page.locator("#btnOther").count()) === 0
);

await page.click("#btnSettings");
await page.waitForSelector("#settingsView:not(.hidden)");
check("设置按钮进入设置页", await page.isVisible("#settingsView"));
check("设置页显示返回按钮", await page.isVisible("#btnSettingsBack"));
check("设置页版本标记 v1.0.0", (await page.textContent("#modeTag")).includes("v1.0.0"));
check(
  "软件选择已合并进设置页",
  (await page.locator("#btnPicker").count()) === 1 && (await page.locator("#manageList").count()) === 0
);
check(
  "设置页显示 GitHub 地址",
  (await page.textContent("#githubUrlText")).includes("github.com/Xwei-nobug/pdf-opener")
);
await page.click("#btnGithub");
await page.waitForTimeout(100);
check("GitHub 入口调用系统浏览器而非页面跳转", state.calls.some(([c]) => c === "open_github") && (await page.url()) === html);

await page.click("#btnPicker");
await page.waitForSelector("#pickerView:not(.hidden)");
check("从设置页进入软件选择界面", await page.isVisible("#pickerView"));
check("已识别分组含 4 项", (await pickerCards()).length === 4);
check(
  "已识别程序不显示「用它打开」",
  (await page.locator('#pickerList .picker-card[data-kind="installed"] button[data-open]').count()) === 0
);
check(
  "系统候选保留「用它打开」",
  (await page.locator('#pickerList .picker-card[data-kind="system"] button[data-open]').count()) > 0
);
check("系统候选分组已渲染", (await names("#pickerList .picker-group")).some((t) => t.includes("系统中其他")));
check("拖动排序提示存在", (await page.textContent("#pickerList .picker-group")).includes("拖动"));

// 取消勾选 Zotero
const zoteroBox = page.locator('.picker-card[data-id="zotero"] input[data-toggle]');
await zoteroBox.uncheck();
await page.waitForTimeout(150);
check("取消勾选后计数变 3", (await page.textContent("#pickerCount")).trim() === "3 个已启用", await page.textContent("#pickerCount"));
check("取消勾选写入配置", (await page.evaluate(() => window.__TAURI__.core.invoke("get_status"))).apps.length === 3);

// 一键置顶 Edge
await page.click('.picker-card[data-id="edge"] button[data-top]');
await page.waitForTimeout(200);
check("置顶后 Edge 排第一", (await pickerCards())[0].id === "edge", (await pickerCards()).map((c) => c.id).join(","));

// 用真实鼠标事件拖动 WPS 到 Zotero 之后（与 WebView2 里的实现一致）
const before = (await pickerCards()).map((c) => c.id);
const handle = await page.locator('.picker-card[data-id="wps"] .drag-handle').boundingBox();
const target = await page.locator('.picker-card[data-id="zotero"]').boundingBox();
await page.mouse.move(handle.x + handle.width / 2, handle.y + handle.height / 2);
await page.mouse.down();
await page.mouse.move(target.x + target.width / 2, target.y + target.height - 3, { steps: 14 });
await page.mouse.up();
await page.waitForTimeout(300);
const after = (await pickerCards()).map((c) => c.id);
check("鼠标拖动后顺序发生变化", before.join() !== after.join(), `${before.join(",")} -> ${after.join(",")}`);

// Esc 在软件选择界面里回到设置页，不退出程序
await page.keyboard.press("Escape");
await page.waitForTimeout(200);
check(
  "软件选择 Esc 回到设置页",
  (await page.isVisible("#settingsView")) && !(await page.isVisible("#pickerView"))
);
await page.click("#btnSettingsBack");
await page.waitForTimeout(150);
check("返回按钮回到选择框", await page.isVisible("#chooserView") && !(await page.isVisible("#settingsView")));
const finalCards = await cardNames();
check("选择框按新顺序渲染且隐藏项不出现", !finalCards.includes("Zotero") && finalCards[0] === "Microsoft Edge", finalCards.join(" / "));
check("不再调用系统打开方式对话框", !state.calls.some(([c]) => c === "open_with_system"));

await page.click("#btnSettings");
await page.waitForTimeout(150);
await page.keyboard.press("Escape");
await page.waitForTimeout(150);
check("设置页 Esc 返回选择框而非退出", await page.isVisible("#chooserView"));

await browser.close();
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} 通过`);
if (failed.length) process.exit(1);
