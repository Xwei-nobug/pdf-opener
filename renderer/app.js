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

    $("manageList").innerHTML = apps.length
      ? apps.map((a) => {
          const tint = a.color + "18";
          return (
            '<div class="app-card" style="--c:' + esc(a.color) + ';--tint:' + esc(tint) + ';cursor:default">' +
            '<span class="app-mark">' + esc(a.mark) + "</span>" +
            '<span class="app-meta"><strong>' + esc(a.name) + "</strong><small>" + esc(a.desc) + "</small></span>" +
            (a.custom
              ? '<button class="remove-btn" data-id="' + esc(a.id) + '" title="移除"><svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M6 6l12 12M18 6 6 18"/></svg></button>'
              : '<span class="key">已识别</span>') +
            "</div>"
          );
        }).join("")
      : '<div class="empty">尚未检测到可用程序</div>';

    $("manageList").querySelectorAll(".remove-btn").forEach((btn) => {
      btn.addEventListener("click", async (ev) => {
        ev.stopPropagation();
        try {
          const r = await api("remove_custom_app", { id: btn.dataset.id });
          apps = r.apps || [];
          renderSettings(await api("get_status"));
          toast("已移除");
        } catch (e) {
          toast(errText(e));
        }
      });
    });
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
      '" data-name="' + esc(a.name) + '" data-path="' + esc(a.path) + '"' +
      (sortable ? ' draggable="true"' : "") + ">" +
      (sortable
        ? '<span class="drag-handle" title="拖动调整顺序">⠿</span>'
        : '<span class="drag-handle placeholder"></span>') +
      '<label class="picker-check"><input type="checkbox" data-toggle="' + esc(a.id) + '"' +
      (enabled ? " checked" : "") + " /></label>" +
      '<span class="app-mark" style="--c:' + esc(a.color) + ";--tint:" + esc(tint) + '">' + esc(a.mark) + "</span>" +
      '<span class="app-meta"><strong>' + esc(a.name) + "</strong><small>" + esc(a.desc) + "</small></span>" +
      (sortable ? '<button class="top-btn" data-top="' + esc(a.id) + '" title="移到最前">↑ 置顶</button>' : "") +
      (hasPdf ? '<button class="pick-open" data-open="' + esc(a.path) + '">用它打开</button>' : "") +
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

    // 拖动排序：只对「已识别的程序」生效，系统候选需要先勾选加入。
    const cards = Array.prototype.slice.call(
      $("pickerList").querySelectorAll('.picker-card[data-kind="installed"]')
    );
    let draggingId = null;
    cards.forEach((card) => {
      card.addEventListener("dragstart", (e) => {
        if (e.target && e.target.closest && e.target.closest("input, button")) {
          e.preventDefault();
          return;
        }
        draggingId = card.dataset.id;
        if (e.dataTransfer) {
          e.dataTransfer.effectAllowed = "move";
          e.dataTransfer.setData("text/plain", draggingId);
        }
        card.classList.add("dragging");
      });
      card.addEventListener("dragend", () => {
        draggingId = null;
        cards.forEach((c) => c.classList.remove("dragging", "drag-over"));
      });
      card.addEventListener("dragover", (e) => {
        if (!draggingId || card.dataset.id === draggingId) return;
        e.preventDefault();
        if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
        card.classList.add("drag-over");
      });
      card.addEventListener("dragleave", () => card.classList.remove("drag-over"));
      card.addEventListener("drop", async (e) => {
        e.preventDefault();
        card.classList.remove("drag-over");
        if (!draggingId || draggingId === card.dataset.id) return;
        const visibleIds = cards.map((c) => c.dataset.id);
        const from = visibleIds.indexOf(draggingId);
        const to = visibleIds.indexOf(card.dataset.id);
        if (from < 0 || to < 0) return;
        const moved = draggingId;
        const next = visibleIds.slice();
        next.splice(from, 1);
        next.splice(to, 0, moved);
        draggingId = null;
        await persistOrder(fullOrderAfter(visibleIds, next));
      });
    });
  }

  async function loadPicker() {
    const data = await api("get_picker_data");
    pickerInstalled = data.installed || [];
    pickerSystem = data.system || [];
    renderPicker();
  }

  async function openPicker(from) {
    pickerFrom = from;
    $("chooserView").classList.add("hidden");
    $("settingsView").classList.add("hidden");
    $("pickerView").classList.remove("hidden");
    $("modeTag").textContent = "v1.2.0 · 软件选择";
    $("pickerHint").textContent = hasPdf
      ? "勾选要显示的程序，或点「用它打开」立即打开当前 PDF"
      : "勾选要显示在选择框中的程序";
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
        $("modeTag").textContent = "v1.2.0 · 管理";
        renderSettings(status);
      } else {
        $("chooserView").classList.remove("hidden");
        $("modeTag").textContent = "v1.2.0 · 选择程序";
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
  $("btnOther").addEventListener("click", () => openPicker("chooser"));
  $("btnPicker").addEventListener("click", () => openPicker("settings"));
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

  $("btnAdd").addEventListener("click", openModal);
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
        $("modeTag").textContent = "v1.2.0 · 选择程序";
        renderChooser();
      } else {
        $("modeTag").textContent = "v1.2.0 · 管理";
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
