(function () {
  "use strict";

  let invokeFn = null;
  async function api(cmd, args) {
    while (!invokeFn) {
      if (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) {
        invokeFn = window.__TAURI__.core.invoke;
      } else {
        await new Promise((r) => setTimeout(r, 40));
      }
    }
    return invokeFn(cmd, args || {});
  }

  const $ = (id) => document.getElementById(id);
  const esc = (s) =>
    String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({
      "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
    }[c]));

  let pdfPath = "";
  let apps = [];
  let toastTimer = null;
  let pickerInstalled = [];
  let pickerSystem = [];
  let pickerFrom = "chooser";
  let hasPdf = false;

  function toast(msg) {
    const el = $("toast");
    el.textContent = msg;
    el.classList.add("show");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove("show"), 2600);
  }

  function errText(e) {
    if (typeof e === "string") return e;
    return (e && e.message) || String(e);
  }

  /* ------------------------------------------------------------- chooser */

  function cardHtml(app, key) {
    const tint = app.color + "18";
    return (
      '<button class="app-card" data-id="' + esc(app.id) + '" style="--c:' + esc(app.color) +
      ';--tint:' + esc(tint) + ';animation-delay:' + (key - 1) * 45 + 'ms">' +
      '<span class="app-mark">' + esc(app.mark) + "</span>" +
      '<span class="app-meta"><strong>' + esc(app.name) + "</strong><small>" + esc(app.desc) + "</small></span>" +
      (key <= 9 ? '<span class="key">' + key + "</span>" : "") +
      '<svg class="arrow" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14M13 6l6 6-6 6"/></svg>' +
      "</button>"
    );
  }

  function renderChooser() {
    const name = pdfPath.split(/[\\/]/).pop() || pdfPath;
    $("fileName").textContent = name;
    $("fileName").title = name;
    $("filePath").textContent = pdfPath;
    $("filePath").title = pdfPath;

    $("appList").innerHTML = apps.length
      ? apps.map((a, i) => cardHtml(a, i + 1)).join("")
      : '<div class="empty">没有检测到 PDF 软件，可在“添加自定义程序”中配置</div>';

    $("appList").querySelectorAll(".app-card").forEach((btn) => {
      btn.addEventListener("click", () => openApp(btn.dataset.id));
    });
  }

  async function openApp(id) {
    try {
      await api("open_with", { id: id, pdf: pdfPath });
    } catch (e) {
      toast(errText(e));
    }
  }

  /* ------------------------------------------------------------ settings */

  function renderSettings(status) {
    const on = !!status.isDefault;
    $("statusDot").classList.toggle("on", on);
    $("statusTitle").textContent = on ? "已接管 PDF 默认打开方式" : "尚未接管 PDF";
    $("statusDesc").textContent = on
      ? "双击 PDF 会先弹出选择框，点一下即开，随后自动退出"
      : status.currentProgId && status.currentProgId !== "PdfOpener.PDF"
        ? "当前默认：" + status.currentProgId + "（接管后文件图标不变）"
        : "点击下方按钮注册，再到 Windows 默认应用设置里确认一次";

    // 程序清单、显隐与排序已合并到「软件选择」界面，这里只显示概览。
    const hint = $("pickerEntryHint");
    if (hint) {
      hint.textContent =
        (status.apps || []).length + " 个程序已启用 · 勾选显示、拖动排序、添加其他 PDF 软件";
    }
    const gh = $("githubUrlText");
    if (gh && status.githubUrl) {
      gh.textContent = status.githubUrl.replace(/^https?:\/\//, "");
    }
  }

  async function reloadSettings() {
    const status = await api("get_status");
    apps = status.apps || [];
    renderSettings(status);
  }

  /* ---------------------------------------------------------- 软件选择界面 */

  function pickerRow(a, enabled, kind) {
    const tint = a.color + "18";
    const sortable = kind === "installed";
    return (
      '<div class="picker-card' + (sortable ? " sortable" : "") + '" data-kind="' + kind + '" data-id="' + esc(a.id) +
      '" data-name="' + esc(a.name) + '" data-path="' + esc(a.path) + '">' +
      (sortable
        ? '<span class="drag-handle" data-drag="1" title="按住拖动调整顺序">⠿</span>'
        : '<span class="drag-handle placeholder"></span>') +
      '<label class="picker-check"><input type="checkbox" data-toggle="' + esc(a.id) + '"' +
      (enabled ? " checked" : "") + " /></label>" +
      '<span class="app-mark" style="--c:' + esc(a.color) + ";--tint:" + esc(tint) + '">' + esc(a.mark) + "</span>" +
      '<span class="app-meta"><strong>' + esc(a.name) + "</strong><small>" + esc(a.desc) + "</small></span>" +
      (sortable ? '<button class="top-btn" data-top="' + esc(a.id) + '" title="移到最前">↑ 置顶</button>' : "") +
      // 「用它打开」只给系统里尚未加入的候选程序；已识别程序直接回选择框点卡片即可。
      (!sortable && hasPdf ? '<button class="pick-open" data-open="' + esc(a.path) + '">用它打开</button>' : "") +
      "</div>"
    );
  }

  async function persistOrder(ids) {
    try {
      const r = await api("reorder_apps", { order: ids });
      apps = (r && r.apps) || apps;
      await loadPicker();
      toast("顺序已保存");
    } catch (e) {
      toast(errText(e));
    }
  }

  function fullOrderAfter(visibleIds, newVisible) {
    // 搜索状态下只显示部分卡片，把新的可见顺序写回全量列表的对应位置。
    const full = pickerInstalled.map((a) => a.id);
    const slots = [];
    full.forEach((id, i) => {
      if (visibleIds.indexOf(id) >= 0) slots.push(i);
    });
    const result = full.slice();
    slots.forEach((slot, k) => {
      if (newVisible[k]) result[slot] = newVisible[k];
    });
    return result;
  }

  function renderPicker() {
    const q = $("pickerSearch").value.trim().toLowerCase();
    const match = (a) =>
      !q || (a.name + " " + a.desc + " " + a.path).toLowerCase().indexOf(q) >= 0;
    const installed = pickerInstalled.filter(match);
    const system = pickerSystem.filter(match);
    const known = pickerInstalled.map((a) => a.id);

    let html = "";
    if (installed.length) {
      html += '<div class="picker-group">已识别的程序 <span>· ' + installed.length + " 个 · 拖动手柄排序，靠前的在选择框最前</span></div>";
      html += installed.map((a) => pickerRow(a, a.enabled, "installed")).join("");
    }
    if (system.length) {
      html += '<div class="picker-group">系统中其他可打开 PDF 的程序 <span>· ' + system.length + " 个</span></div>";
      html += system.map((a) => pickerRow(a, known.indexOf(a.id) >= 0, "system")).join("");
    }
    if (!html) html = '<div class="empty">没有匹配的程序，可点「添加程序…」浏览 exe</div>';
    $("pickerList").innerHTML = html;
    $("pickerCount").textContent = pickerInstalled.filter((a) => a.enabled).length + " 个已启用";

    $("pickerList").querySelectorAll("input[data-toggle]").forEach((box) => {
      box.addEventListener("change", async () => {
        const card = box.closest(".picker-card");
        const enabled = box.checked;
        const id = card.dataset.id;
        try {
          if (card.dataset.kind === "installed") {
            const r = await api("set_app_enabled", { id: id, enabled: enabled });
            apps = (r && r.apps) || apps;
          } else if (enabled) {
            const r = await api("add_custom_app", { name: card.dataset.name, path: card.dataset.path });
            apps = (r && r.apps) || apps;
          } else {
            const r = await api("remove_custom_app", { id: id });
            apps = (r && r.apps) || apps;
          }
          await loadPicker();
        } catch (e) {
          box.checked = !enabled;
          toast(errText(e));
        }
      });
    });

    $("pickerList").querySelectorAll("button[data-open]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        try {
          await api("open_with_path", { path: btn.dataset.open, pdf: pdfPath });
        } catch (e) {
          toast(errText(e));
        }
      });
    });

    $("pickerList").querySelectorAll("button[data-top]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const ids = pickerInstalled.map((a) => a.id);
        const i = ids.indexOf(btn.dataset.top);
        if (i <= 0) return;
        ids.splice(i, 1);
        ids.unshift(btn.dataset.top);
        await persistOrder(ids);
      });
    });

    // 拖动排序：WebView2 里 HTML5 drag&drop 不触发，改用鼠标事件自己实现。
    // 整张卡片都能起拖（复选框 / 按钮除外），左侧手柄只是视觉提示。
    $("pickerList").querySelectorAll('.picker-card[data-kind="installed"]')
      .forEach((card) => {
        card.addEventListener("mousedown", (e) => {
          if (e.target && e.target.closest && e.target.closest("input, button")) return;
          startPickerDrag(e, card);
        });
      });
  }

  let pickerDragActive = false;
  function startPickerDrag(e, card) {
    if (e.button !== 0 || pickerDragActive || !card) return;
    if (e.target && e.target.closest && e.target.closest("input, button")) return;
    e.preventDefault();
    pickerDragActive = true;
    const list = $("pickerList");
    const getCards = () =>
      Array.prototype.slice.call(list.querySelectorAll('.picker-card[data-kind="installed"]'));
    const originalIds = getCards().map((c) => c.dataset.id);
    card.classList.add("dragging");
    document.body.classList.add("dragging-app");

    const onMove = (ev) => {
      const all = getCards();
      let anchor = null;
      for (const c of all) {
        if (c === card) continue;
        const r = c.getBoundingClientRect();
        if (ev.clientY < r.top + r.height / 2) {
          anchor = c;
          break;
        }
      }
      if (anchor) {
        if (anchor.previousElementSibling !== card) list.insertBefore(card, anchor);
      } else {
        const last = all[all.length - 1];
        if (last && last !== card && last.nextElementSibling !== card) {
          list.insertBefore(card, last.nextSibling);
        }
      }
    };

    const cleanup = () => {
      document.removeEventListener("mousemove", onMove);
      document.removeEventListener("mouseup", onUp);
      window.removeEventListener("blur", onCancel);
      card.classList.remove("dragging");
      document.body.classList.remove("dragging-app");
      pickerDragActive = false;
    };

    const onUp = () => {
      const newIds = getCards().map((c) => c.dataset.id);
      cleanup();
      if (newIds.join() !== originalIds.join()) {
        persistOrder(fullOrderAfter(originalIds, newIds));
      }
    };
    const onCancel = () => {
      cleanup();
      renderPicker(); // 放弃拖动，恢复原来的顺序
    };

    document.addEventListener("mousemove", onMove);
    document.addEventListener("mouseup", onUp);
    window.addEventListener("blur", onCancel);
  }

  async function loadPicker() {
    const data = await api("get_picker_data");
    pickerInstalled = data.installed || [];
    pickerSystem = data.system || [];
    renderPicker();
  }

  let settingsFrom = "menu";

  async function openSettings() {
    settingsFrom = "chooser";
    $("chooserView").classList.add("hidden");
    $("pickerView").classList.add("hidden");
    $("settingsView").classList.remove("hidden");
    $("btnSettingsBack").classList.remove("hidden");
    $("modeTag").textContent = "v1.0.0 · 管理";
    try {
      const status = await api("get_status");
      apps = status.apps || [];
      renderSettings(status);
    } catch (e) {
      toast(errText(e));
    }
  }

  function backToChooser() {
    $("settingsView").classList.add("hidden");
    $("chooserView").classList.remove("hidden");
    $("modeTag").textContent = "v1.0.0 · 选择程序";
    renderChooser();
  }

  async function openPicker(from) {
    pickerFrom = from;
    $("chooserView").classList.add("hidden");
    $("settingsView").classList.add("hidden");
    $("pickerView").classList.remove("hidden");
    $("modeTag").textContent = "v1.0.0 · 软件选择";
    $("pickerHint").textContent = hasPdf
      ? "勾选要显示的程序并拖动排序；下方系统候选可点「用它打开」"
      : "勾选要显示的程序、拖动排序，也能加入系统里其他 PDF 软件";
    $("pickerSearch").value = "";
    try {
      await loadPicker();
    } catch (e) {
      toast(errText(e));
    }
  }

  async function closePicker() {
    $("pickerView").classList.add("hidden");
    try {
      const status = await api("get_status");
      apps = status.apps || [];
      if (pickerFrom === "settings") {
        $("settingsView").classList.remove("hidden");
        $("btnSettingsBack").classList.toggle("hidden", settingsFrom !== "chooser");
        $("modeTag").textContent = "v1.0.0 · 管理";
        renderSettings(status);
      } else {
        $("chooserView").classList.remove("hidden");
        $("modeTag").textContent = "v1.0.0 · 选择程序";
        renderChooser();
      }
    } catch (e) {
      toast(errText(e));
    }
  }

  /* ---------------------------------------------------------------- modal */

  function openModal() {
    $("appName").value = "";
    $("appPath").value = "";
    $("modal").classList.remove("hidden");
    $("appName").focus();
  }
  function closeModal() {
    $("modal").classList.add("hidden");
  }

  /* --------------------------------------------------------------- events */

  $("btnClose").addEventListener("click", () => api("quit"));

  // 无边框窗口需要显式启动拖动；data-tauri-drag-region 在子文字上不稳定。
  document.querySelector(".topbar").addEventListener("mousedown", (e) => {
    if (e.button !== 0 || (e.target.closest && e.target.closest(".icon-btn"))) return;
    const t = window.__TAURI__;
    if (t && t.window && t.window.getCurrentWindow) {
      t.window.getCurrentWindow().startDragging();
    } else if (t && t.core && t.core.invoke) {
      t.core.invoke("plugin:window|start_dragging");
    }
  });

  // 「其他应用」原先调用系统打开方式对话框，容易卡住/无响应；改为内置软件选择界面。
  $("btnSettings").addEventListener("click", openSettings);
  $("btnSettingsBack").addEventListener("click", backToChooser);
  $("btnPicker").addEventListener("click", () => openPicker("settings"));
  $("btnGithub").addEventListener("click", async () => {
    try {
      await api("open_github");
    } catch (e) {
      toast(errText(e));
    }
  });
  $("btnPickerBack").addEventListener("click", closePicker);
  $("btnPickerDone").addEventListener("click", closePicker);
  $("btnPickerAdd").addEventListener("click", openModal);
  $("pickerSearch").addEventListener("input", renderPicker);

  $("btnInstall").addEventListener("click", async () => {
    const btn = $("btnInstall");
    btn.disabled = true;
    btn.textContent = "处理中…";
    try {
      const r = await api("install_and_default");
      toast(
        r && r.isDefault
          ? "已接管 PDF 默认打开方式"
          : "已打开设置，请点“将 PDF便捷打开工具设为默认”"
      );
      await reloadSettings();
    } catch (e) {
      toast(errText(e));
    } finally {
      btn.disabled = false;
      btn.textContent = "一键接管 PDF";
    }
  });

  $("btnWinSettings").addEventListener("click", async () => {
    try {
      await api("open_default_settings");
    } catch (e) {
      toast(errText(e));
    }
  });

  $("btnRestore").addEventListener("click", async () => {
    try {
      await api("restore_association");
      toast("已恢复原 PDF 关联");
      await reloadSettings();
    } catch (e) {
      toast(errText(e));
    }
  });

  $("btnCancel").addEventListener("click", closeModal);
  $("modal").addEventListener("click", (e) => {
    if (e.target === $("modal")) closeModal();
  });

  $("btnBrowse").addEventListener("click", async () => {
    try {
      const p = await api("pick_exe");
      if (!p) return;
      $("appPath").value = p;
      if (!$("appName").value) {
        $("appName").value = p.split(/[\\/]/).pop().replace(/\.exe$/i, "");
      }
    } catch (e) {
      toast(errText(e));
    }
  });

  $("btnSaveApp").addEventListener("click", async () => {
    const name = $("appName").value.trim();
    const path = $("appPath").value.trim();
    if (!name || !path) {
      toast("请填写名称并选择程序");
      return;
    }
    try {
      const r = await api("add_custom_app", { name: name, path: path });
      apps = r.apps || [];
      closeModal();
      if (!$("pickerView").classList.contains("hidden")) {
        await loadPicker();
      } else {
        renderSettings(await api("get_status"));
      }
      toast("已添加 " + name);
    } catch (e) {
      toast(errText(e));
    }
  });

  window.addEventListener("keydown", (e) => {
    if (!$("modal").classList.contains("hidden")) {
      if (e.key === "Escape") closeModal();
      return;
    }
    if (document.activeElement && document.activeElement.tagName === "INPUT") {
      if (e.key === "Escape") document.activeElement.blur();
      return;
    }
    if (e.key === "Escape") {
      if (!$("pickerView").classList.contains("hidden")) closePicker();
      else if (!$("settingsView").classList.contains("hidden") && settingsFrom === "chooser") backToChooser();
      else api("quit");
      return;
    }
    // 数字快捷键只在主选择框界面有效。
    if (/^[1-9]$/.test(e.key) && !$("chooserView").classList.contains("hidden")) {
      const card = $("appList").querySelectorAll(".app-card")[Number(e.key) - 1];
      if (card) card.click();
    }
  });

  /* ----------------------------------------------------------------- init */

  (async function init() {
    try {
      pdfPath = (await api("get_initial_pdf")) || "";
      hasPdf = !!pdfPath && pdfPath.toLowerCase().endsWith(".pdf");
      const status = await api("get_status");
      apps = status.apps || [];

      if (hasPdf) {
        $("modeTag").textContent = "v1.0.0 · 选择程序";
        renderChooser();
      } else {
        $("modeTag").textContent = "v1.0.0 · 管理";
        settingsFrom = "menu";
        $("chooserView").classList.add("hidden");
        $("settingsView").classList.remove("hidden");
        renderSettings(status);
      }
    } catch (e) {
      document.body.innerHTML =
        '<div style="padding:30px;color:#444;font:13px sans-serif">启动出错：' + esc(errText(e)) + "</div>";
    }
  })();
})();
