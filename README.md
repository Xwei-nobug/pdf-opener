# PDF便捷打开工具

点击 PDF 后先弹出一个小选择框，点一下用 WPS、知云文献翻译、小绿鲸、Zotero 等程序打开；选完立即退出，不驻留后台。

- 约 3.3 MB，Tauri + WebView2，启动快
- 自动扫描常见 PDF 软件，无需手工配置路径
- 设置页内集成「软件选择」：勾选要显示的程序、自动发现系统里其他能打开 PDF 的程序、整张卡片拖动或一键置顶调整顺序（顺序持久保存）
- 现代化浅色卡片界面，支持数字键 1–9 快选（顺序与软件选择里的排序一致）、Esc 取消
- 接管后 PDF 图标和「类型」列都沿用安装前的关联（例如 WPS PDF 文档 + WPS 图标）；Windows 默认应用列表里仍显示「PDF便捷打开工具」，方便选回
- 安装目录可选；安装时可选择是否注册为默认 PDF 应用
- 卸载时自动清理注册表与配置

## 下载（点这里）

最新版 **v1.0.0**：https://github.com/Xwei-nobug/pdf-opener/releases/tag/v1.0.0

在 GitHub 页面上的**点击位置**：

```
仓库首页  https://github.com/Xwei-nobug/pdf-opener
│
├─ 右侧栏「Releases」  ← ① 点这里（也可点顶部的 Releases 标签）
│   └─ 最新版「v1.0.0」  ← ② 点这里
│       └─ 页面最底部「Assets」  ← ③ 展开（若已折叠，点左侧小三角）
│           ├─ pdf-opener-setup-1.0.0.exe  ← ④ 点这个下载【安装包，推荐】
│           └─ pdf-opener.exe              ← 或点这个下载【绿色版】
│
└─ 注意：不要点「Source code (zip)」，那是源码不是程序
```

不想一层层找，直接点这两个链接：

- **[下载安装包 `pdf-opener-setup-1.0.0.exe`（1.10 MB）](https://github.com/Xwei-nobug/pdf-opener/releases/download/v1.0.0/pdf-opener-setup-1.0.0.exe)** ← 推荐，安装时可选路径
- **[下载绿色版 `pdf-opener.exe`（3.25 MB）](https://github.com/Xwei-nobug/pdf-opener/releases/download/v1.0.0/pdf-opener.exe)** ← 单个 exe 直接运行，不写注册表

仅支持 Windows（需要 WebView2，Win10/11 一般已自带）。

## 支持的软件

自动识别：WPS Office、知云文献翻译、小绿鲸、Zotero、Adobe Acrobat / Reader、Foxit PDF Reader、SumatraPDF、PDF-XChange、Microsoft Edge。

也可以在「设置 → 软件选择 → 添加程序…」里浏览指定任意 `.exe`。

## 使用

1. 按上面「下载」章节拿到安装包，运行它并选择安装目录。
2. 勾选「设为默认 PDF 应用」并完成安装。
3. Windows 11 如果弹出默认应用设置，请选择「PDF便捷打开工具」一次（系统 UCPD 保护不允许程序静默修改默认关联）。
4. 之后双击任意 PDF，会先出现选择框；点击目标程序即可打开。
5. 点选择框**左下角「设置」**进入设置页（关联、恢复、Windows 默认应用入口都在这里），再点「软件选择」：可勾选显示哪些程序、添加系统里其他 PDF 软件，并**直接拖动卡片**或点「↑ 置顶」排序；排在最前的程序就是选择框第一项，对应数字键 1。已识别程序回选择框点卡片即可打开；系统里尚未加入的候选程序带「用它打开」，可直接用它打开当前 PDF。设置页点「← 返回选择框」或按 Esc 即可回去。

不想接管时，可在设置界面点「恢复原关联」，或在 Windows 默认应用里改回 WPS。设置界面还有「GitHub 项目主页」入口，点一下会用默认浏览器打开仓库。

### 关联状态排查

在别的电脑上如果双击 PDF 已经弹出选择框、设置页却显示「尚未接管」，用命令行看系统实际关联：

```bash
pdf-opener.exe --status        # 输出 isDefault / currentProgId / githubUrl 等
pdf-opener.exe --debug-assoc   # 输出 .pdf 的打开命令、可执行文件、类型名、图标、ProgID
```

程序通过系统 `AssocQueryStringW` 查当前默认打开命令，因此不管 Windows 把默认写成 `PdfOpener.PDF`、`Applications\pdf-opener.exe`，还是 HKLM 级的 `.pdf` 默认值，都能正确识别，不会误报「未接管」。

## 开发

```bash
npm install
npm run dev
```

构建安装包、运行界面测试：

```bash
npm run dist
node test/picker-test.mjs
```

`picker-test.mjs` 用本机 Chromium 渲染真实前端并 mock Tauri 调用，覆盖软件选择、勾选、拖动排序与快捷键顺序。

产物在 `dist/`：

- `pdf-opener-setup-<版本>.exe`：安装包
- `pdf-opener.exe`：绿色版

> 构建需要 Rust 工具链与 Node.js 20+；Windows 上会自动使用 Tauri 缓存的 NSIS。

## 目录

```
renderer/           前端界面（原生 HTML/CSS/JS）
src-tauri/src/       Rust 后端：软件扫描、启动、关联注册
installer/           自定义 NSIS 安装器（安装路径 + 默认关联选项）
scripts/             构建、产物收集与 GitHub Release 发布脚本
test/                前端界面自动化测试
```

## 发布

```bash
npm run dist
node scripts/publish-release.mjs v1.0.0 --notes RELEASE_NOTES.md dist/pdf-opener-setup-1.0.0.exe
```

也可以在 GitHub Actions 页面手动运行 `Release` 工作流（填标签名）由 CI 构建并发布。工作流只在手动触发时运行，避免和上面的本地发布脚本重复产出 Release。

发布脚本从 Git 凭据管理器读取 GitHub token，不会把 token 写进仓库。

## 说明

- 程序只在点击 PDF 时启动，选完程序后立即退出，没有托盘、没有常驻服务。
- 关联注册只写入当前用户（HKCU），不需要管理员权限。
- Windows 11 自 24H2 起对 `.pdf` 等敏感关联启用 UCPD 保护，任何第三方程序都无法静默改写默认应用；安装器会打开系统设置由用户确认一次。
- 首次接管时会把原关联的 ProgID、类型名、图标持久化到 `%APPDATA%\PdfOpener\config.json`，之后每次重新注册都沿用；即使默认应用已经是本程序，也不会把图标和类型名改成本程序自己的。
