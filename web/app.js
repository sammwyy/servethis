// servethis web client. Vanilla JavaScript, no build step and no framework.

(function () {
  "use strict";

  const state = {
    meta: null,
    path: "",
    searching: false,
    view: localStorage.getItem("servethis.view") || "grid",
    loadToken: 0,
  };

  // Client-side clipboard: { entry, cut: bool } or null.
  let clipboard = null;

  // Entry the context menu was opened on (null = blank area).
  let ctxEntry = null;

  const $ = (sel) => document.querySelector(sel);
  const enc = (s) => encodeURIComponent(s);

  function el(tag, cls, text) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function kindClass(kind) {
    return "k-" + (kind || "other");
  }

  function fileUrl(rel) {
    return "/api/file?path=" + enc(rel);
  }

  function thumbUrl(rel) {
    return "/api/thumb?path=" + enc(rel);
  }

  function fmtSize(bytes) {
    if (!bytes) return "0 B";
    const units = ["B", "KB", "MB", "GB", "TB"];
    const i = Math.floor(Math.log(bytes) / Math.log(1024));
    const value = bytes / Math.pow(1024, i);
    return (i === 0 ? value : value.toFixed(1)) + " " + units[i];
  }

  function fmtDate(secs) {
    if (!secs) return "";
    const d = new Date(secs * 1000);
    return d.toLocaleDateString(undefined, {
      year: "numeric",
      month: "short",
      day: "numeric",
    });
  }

  async function apiJson(url, options) {
    const res = await fetch(url, options);
    if (res.status === 401) {
      showLogin();
      throw new Error("unauthorized");
    }
    return res;
  }

  // POST helper that sends JSON body and returns the parsed response.
  async function apiPost(path, body) {
    return apiJson(path, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
  }

  function ancestorsOf(path) {
    const set = new Set([""]);
    if (!path) return set;
    const parts = path.split("/").filter(Boolean);
    let acc = "";
    for (const part of parts) {
      acc = acc ? acc + "/" + part : part;
      set.add(acc);
    }
    return set;
  }

  function currentHashPath() {
    const raw = location.hash.replace(/^#/, "");
    try {
      return decodeURI(raw);
    } catch (e) {
      return "";
    }
  }

  function navigate(path) {
    const target = "#" + encodeURI(path);
    if (location.hash === target) {
      load(path);
    } else {
      location.hash = target;
    }
  }

  function renderBreadcrumb(path) {
    const bar = $("#breadcrumb");
    bar.innerHTML = "";

    const root = el("span", "crumb", state.meta.root_name || "root");
    root.onclick = () => navigate("");
    bar.appendChild(root);

    if (!path) {
      root.classList.add("current");
      return;
    }

    const parts = path.split("/").filter(Boolean);
    let acc = "";
    parts.forEach((part, index) => {
      bar.appendChild(el("span", "crumb-sep", "/"));
      acc = acc ? acc + "/" + part : part;
      const crumb = el("span", "crumb", part);
      const here = acc;
      if (index === parts.length - 1) crumb.classList.add("current");
      crumb.onclick = () => navigate(here);
      bar.appendChild(crumb);
    });
  }

  async function getDirs(rel) {
    try {
      const res = await apiJson("/api/list?path=" + enc(rel));
      if (!res.ok) return [];
      const data = await res.json();
      return data.entries.filter((e) => e.is_dir);
    } catch (e) {
      return [];
    }
  }

  async function buildTreeLevel(container, dirRel, openSet, current) {
    const dirs = await getDirs(dirRel);
    container.innerHTML = "";

    for (const dir of dirs) {
      const node = el("div", "tree-node");
      const row = el("div", "tree-row");
      const caret = el("span", "tree-caret");
      const icon = el("span", "tree-icon");
      const label = el("span", "tree-label", dir.name);

      if (dir.rel_path === current) row.classList.add("current");

      const go = (ev) => {
        ev.stopPropagation();
        navigate(dir.rel_path);
      };
      icon.onclick = go;
      label.onclick = go;

      const children = el("div", "tree-node-children");
      children.style.display = "none";

      caret.onclick = async (ev) => {
        ev.stopPropagation();
        const isOpen = row.classList.toggle("open");
        if (isOpen) {
          children.style.display = "";
          if (!children.dataset.loaded) {
            await buildTreeLevel(children, dir.rel_path, new Set(), current);
            children.dataset.loaded = "1";
          }
        } else {
          children.style.display = "none";
        }
      };

      row.appendChild(caret);
      row.appendChild(icon);
      row.appendChild(label);
      node.appendChild(row);
      node.appendChild(children);
      container.appendChild(node);

      if (openSet.has(dir.rel_path)) {
        row.classList.add("open");
        children.style.display = "";
        children.dataset.loaded = "1";
        await buildTreeLevel(children, dir.rel_path, openSet, current);
      }
    }
  }

  async function renderSidebar(path) {
    const sidebar = $("#sidebar");
    const tree = $("#tree");

    if (!path) {
      sidebar.classList.add("hidden");
      sidebar.classList.remove("open");
      return;
    }

    sidebar.classList.remove("hidden");
    await buildTreeLevel(tree, "", ancestorsOf(path), path);
  }

  // ── File tiles and rows ────────────────────────────────────────────────────

  function makeTile(entry) {
    const tile = el("div", "tile");
    const preview = el("div", "tile-preview");

    if (entry.has_thumb) {
      const img = el("img");
      img.loading = "lazy";
      img.src = thumbUrl(entry.rel_path);
      img.alt = entry.name;
      img.onerror = () => {
        preview.innerHTML = "";
        preview.appendChild(el("span", "tile-glyph " + kindClass(entry.kind)));
      };
      preview.appendChild(img);
    } else {
      preview.appendChild(el("span", "tile-glyph " + kindClass(entry.kind)));
    }

    if (!entry.is_dir && entry.kind !== "image" && entry.kind !== "other") {
      preview.appendChild(el("span", "badge", entry.kind));
    }

    const meta = el("div", "tile-meta");
    meta.appendChild(el("span", "row-icon " + kindClass(entry.kind)));
    meta.appendChild(el("span", "tile-name", entry.name));

    tile.appendChild(preview);
    tile.appendChild(meta);

    tile.onclick = () => activate(entry);
    tile.oncontextmenu = (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      showCtxMenu(ev.clientX, ev.clientY, entry);
    };
    return tile;
  }

  function makeRow(entry) {
    const row = el("div", "row");
    const main = el("div", "row-main");

    if (entry.has_thumb) {
      const img = el("img", "row-thumb");
      img.loading = "lazy";
      img.src = thumbUrl(entry.rel_path);
      img.onerror = () => {
        const icon = el("span", "row-icon " + kindClass(entry.kind));
        main.replaceChild(icon, img);
      };
      main.appendChild(img);
    } else {
      main.appendChild(el("span", "row-icon " + kindClass(entry.kind)));
    }

    main.appendChild(el("span", "row-name", entry.name));
    row.appendChild(main);
    row.appendChild(el("span", "row-size", entry.is_dir ? "" : fmtSize(entry.size)));
    row.appendChild(el("span", "row-date", fmtDate(entry.modified)));

    row.onclick = () => activate(entry);
    row.oncontextmenu = (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      showCtxMenu(ev.clientX, ev.clientY, entry);
    };
    return row;
  }

  function renderFiles(entries) {
    const files = $("#files");
    const empty = $("#empty");
    files.innerHTML = "";

    if (!entries.length) {
      files.classList.add("hidden");
      empty.classList.remove("hidden");
      empty.innerHTML = "";
      empty.appendChild(el("div", "empty-glyph"));
      empty.appendChild(
        el("div", "", state.searching ? "No matching files" : "This folder is empty")
      );
      return;
    }

    empty.classList.add("hidden");
    files.classList.remove("hidden");
    files.className = "files " + state.view;

    if (state.view === "list") {
      const head = el("div", "row head");
      head.appendChild(el("span", "row-main", "Name"));
      head.appendChild(el("span", "row-size", "Size"));
      head.appendChild(el("span", "row-date", "Modified"));
      files.appendChild(head);
      entries.forEach((e) => files.appendChild(makeRow(e)));
    } else {
      entries.forEach((e) => files.appendChild(makeTile(e)));
    }
  }

  function activate(entry) {
    if (entry.is_dir) {
      navigate(entry.rel_path);
    } else {
      openPreview(entry);
    }
  }

  // ── Directory load ─────────────────────────────────────────────────────────

  async function load(path) {
    state.path = path;
    state.searching = false;
    clearSearchInput();

    if (!state.meta.allow_index) {
      $("#files").classList.add("hidden");
      const empty = $("#empty");
      empty.classList.remove("hidden");
      empty.innerHTML = "";
      empty.appendChild(el("div", "empty-glyph"));
      empty.appendChild(el("div", "", "Directory listing is disabled on this server"));
      renderBreadcrumb(path);
      $("#sidebar").classList.add("hidden");
      $("#status").textContent = "";
      return;
    }

    const token = ++state.loadToken;
    $("#status").textContent = "Loading";

    try {
      const res = await apiJson("/api/list?path=" + enc(path));
      if (token !== state.loadToken) return;

      if (!res.ok) {
        $("#status").textContent = "";
        renderFiles([]);
        return;
      }

      const data = await res.json();
      renderBreadcrumb(path);
      renderFiles(data.entries);
      renderSidebar(path);

      const dirs = data.entries.filter((e) => e.is_dir).length;
      const filesCount = data.entries.length - dirs;
      $("#status").textContent = dirs + " folders, " + filesCount + " files";
    } catch (e) {
      if (e.message !== "unauthorized") {
        $("#status").textContent = "Failed to load";
      }
    }
  }

  async function runSearch(query) {
    const token = ++state.loadToken;
    state.searching = true;
    $("#status").textContent = "Searching";

    try {
      const res = await apiJson(
        "/api/search?path=" + enc(state.path) + "&q=" + enc(query)
      );
      if (token !== state.loadToken) return;
      if (!res.ok) {
        renderFiles([]);
        return;
      }
      const data = await res.json();
      renderFiles(data.entries);
      $("#status").textContent =
        data.entries.length + ' results for "' + query + '"';
    } catch (e) {
      if (e.message !== "unauthorized") {
        $("#status").textContent = "Search failed";
      }
    }
  }

  // ── File preview modal ─────────────────────────────────────────────────────

  async function openPreview(entry) {
    const modal = $("#modal");
    const body = $("#modal-body");
    const title = $("#modal-title");
    const download = $("#modal-download");

    body.innerHTML = "";
    body.removeAttribute("data-mt");
    title.textContent = entry.name;
    download.href = fileUrl(entry.rel_path);
    download.setAttribute("download", entry.name);

    const url = fileUrl(entry.rel_path);

    if (entry.kind === "image") {
      const img = el("img");
      img.src = url;
      img.alt = entry.name;
      body.appendChild(img);
    } else if (entry.kind === "video") {
      const video = el("video");
      video.src = url;
      video.controls = true;
      video.autoplay = true;
      body.appendChild(video);
    } else if (entry.kind === "audio") {
      body.dataset.mt = "audio";
      const audio = el("audio");
      audio.src = url;
      audio.controls = true;
      audio.autoplay = true;
      body.appendChild(audio);
    } else if (entry.kind === "pdf") {
      body.dataset.mt = "text";
      const frame = el("iframe");
      frame.src = url;
      body.appendChild(frame);
    } else if (entry.kind === "text" || entry.kind === "code") {
      body.dataset.mt = "text";
      await renderTextPreview(entry, url, body);
    } else {
      body.dataset.mt = "fallback";
      const fb = el("div", "modal-fallback");
      fb.appendChild(el("div", "", "No inline preview for this file type."));
      body.appendChild(fb);
    }

    modal.classList.remove("hidden");
  }

  async function renderTextPreview(entry, url, body) {
    try {
      const res = await fetch(url);
      const blob = await res.blob();
      if (blob.size > 2 * 1024 * 1024) {
        const fb = el("div", "modal-fallback");
        fb.appendChild(el("div", "", "File is too large to preview inline."));
        body.appendChild(fb);
        return;
      }
      const text = await blob.text();
      const pre = el("pre");
      pre.textContent = text;
      body.appendChild(pre);
    } catch (e) {
      const fb = el("div", "modal-fallback");
      fb.appendChild(el("div", "", "Could not load file."));
      body.appendChild(fb);
    }
  }

  function closeModal() {
    const modal = $("#modal");
    modal.classList.add("hidden");
    const body = $("#modal-body");
    body.innerHTML = "";
    body.removeAttribute("data-mt");
  }

  // ── Context menu ───────────────────────────────────────────────────────────

  function showCtxMenu(x, y, entry) {
    ctxEntry = entry;
    const menu = $("#ctx-menu");
    const forEntry = $("#ctx-for-entry");
    const forBlank = $("#ctx-for-blank");
    const canWrite = state.meta && state.meta.allow_upload;

    if (entry) {
      forEntry.classList.remove("hidden");
      forBlank.classList.add("hidden");

      // Write-only items visibility
      menu.querySelectorAll(".ctx-write").forEach((n) => {
        n.classList.toggle("hidden", !canWrite);
      });

      // Paste: disabled when clipboard empty
      const pasteBtn = $("#ctx-paste-entry");
      pasteBtn.classList.toggle("ctx-dim", !clipboard);
      pasteBtn.disabled = !clipboard;
    } else {
      forEntry.classList.add("hidden");
      forBlank.classList.remove("hidden");

      menu.querySelectorAll(".ctx-write").forEach((n) => {
        n.classList.toggle("hidden", !canWrite);
      });

      const pasteBlank = $("#ctx-paste-blank");
      pasteBlank.classList.toggle("ctx-dim", !clipboard);
      pasteBlank.disabled = !clipboard;
    }

    // Position: show at cursor, then flip if near edge
    menu.style.left = x + "px";
    menu.style.top = y + "px";
    menu.classList.remove("hidden");
    menu.focus();

    const rect = menu.getBoundingClientRect();
    if (rect.right > window.innerWidth - 8) {
      menu.style.left = Math.max(8, x - rect.width) + "px";
    }
    if (rect.bottom > window.innerHeight - 8) {
      menu.style.top = Math.max(8, y - rect.height) + "px";
    }
  }

  function hideCtxMenu() {
    $("#ctx-menu").classList.add("hidden");
  }

  // ── Generic dialog ─────────────────────────────────────────────────────────

  function openDialog(title, buildBody) {
    $("#dialog-title").textContent = title;
    const body = $("#dialog-body");
    body.innerHTML = "";
    buildBody(body);
    $("#dialog").classList.remove("hidden");
  }

  function closeDialog() {
    $("#dialog").classList.add("hidden");
    $("#dialog-body").innerHTML = "";
  }

  // Show a text-input dialog and call onSubmit(value) when confirmed.
  function inputDialog(title, placeholder, defaultValue, onSubmit) {
    openDialog(title, (body) => {
      const input = el("input", "dialog-input");
      input.type = "text";
      input.placeholder = placeholder;
      input.value = defaultValue || "";

      const actions = el("div", "dialog-actions");
      const cancelBtn = el("button", "text-btn", "Cancel");
      const okBtn = el("button", "primary-btn", "OK");
      okBtn.style.width = "auto";
      okBtn.style.height = "36px";
      okBtn.style.padding = "0 18px";

      const submit = () => {
        const value = input.value.trim();
        if (!value) return;
        closeDialog();
        onSubmit(value);
      };

      cancelBtn.onclick = closeDialog;
      okBtn.onclick = submit;
      input.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter") submit();
        if (ev.key === "Escape") closeDialog();
      });

      actions.appendChild(cancelBtn);
      actions.appendChild(okBtn);
      body.appendChild(input);
      body.appendChild(actions);

      requestAnimationFrame(() => {
        input.focus();
        input.select();
      });
    });
  }

  // Show a yes/no confirmation dialog.
  function confirmDialog(title, message, okLabel, okClass, onOk) {
    openDialog(title, (body) => {
      const msg = el("p", "dialog-msg", message);

      const actions = el("div", "dialog-actions");
      const cancelBtn = el("button", "text-btn", "Cancel");
      const okBtn = el("button", "primary-btn " + (okClass || ""), okLabel);
      okBtn.style.width = "auto";
      okBtn.style.height = "36px";
      okBtn.style.padding = "0 18px";

      cancelBtn.onclick = closeDialog;
      okBtn.onclick = () => {
        closeDialog();
        onOk();
      };

      actions.appendChild(cancelBtn);
      actions.appendChild(okBtn);
      body.appendChild(msg);
      body.appendChild(actions);
    });
  }

  // ── File operations ────────────────────────────────────────────────────────

  async function doRename(entry) {
    inputDialog("Rename", "New name", entry.name, async (newName) => {
      try {
        const res = await apiPost("/api/rename", {
          path: entry.rel_path,
          name: newName,
        });
        if (!res.ok) {
          const d = await res.json().catch(() => ({}));
          alert("Rename failed: " + (d.error || res.status));
        }
      } catch (e) { /* unauthorized handled in apiJson */ }
      load(state.path);
    });
  }

  async function doDelete(entry) {
    const label = entry.is_dir ? "folder" : "file";
    confirmDialog(
      "Delete " + label,
      'Delete "' + entry.name + '"? This cannot be undone.',
      "Delete",
      "primary-btn--danger",
      async () => {
        try {
          const res = await apiPost("/api/delete", { path: entry.rel_path });
          if (!res.ok) {
            const d = await res.json().catch(() => ({}));
            alert("Delete failed: " + (d.error || res.status));
          }
        } catch (e) {}
        load(state.path);
      }
    );
  }

  async function doMkdir() {
    inputDialog("New folder", "Folder name", "", async (name) => {
      try {
        const res = await apiPost("/api/mkdir", { path: state.path, name });
        if (!res.ok) {
          const d = await res.json().catch(() => ({}));
          alert("Create folder failed: " + (d.error || res.status));
        }
      } catch (e) {}
      load(state.path);
    });
  }

  async function doTouch() {
    inputDialog("New file", "File name", "", async (name) => {
      try {
        const res = await apiPost("/api/touch", { path: state.path, name });
        if (!res.ok) {
          const d = await res.json().catch(() => ({}));
          alert("Create file failed: " + (d.error || res.status));
        }
      } catch (e) {}
      load(state.path);
    });
  }

  async function doPaste(targetPath) {
    if (!clipboard) return;
    const { entry, cut } = clipboard;
    const endpoint = cut ? "/api/move" : "/api/copy";
    try {
      const res = await apiPost(endpoint, { src: entry.rel_path, dst: targetPath });
      if (!res.ok) {
        const d = await res.json().catch(() => ({}));
        alert((cut ? "Move" : "Copy") + " failed: " + (d.error || res.status));
      } else if (cut) {
        clipboard = null;
      }
    } catch (e) {}
    load(state.path);
  }

  // Move-to dialog: shows a tree of directories to pick a destination.
  async function doMove(entry) {
    let moveTarget = null;
    let moveBtn;

    openDialog("Move to…", (body) => {
      const treeWrap = el("div", "move-tree");
      treeWrap.id = "move-tree-inner";

      const actions = el("div", "dialog-actions");
      const cancelBtn = el("button", "text-btn", "Cancel");
      moveBtn = el("button", "primary-btn", "Move here");
      moveBtn.style.width = "auto";
      moveBtn.style.height = "36px";
      moveBtn.style.padding = "0 18px";
      moveBtn.disabled = true;
      moveBtn.style.opacity = "0.5";

      cancelBtn.onclick = closeDialog;
      moveBtn.onclick = async () => {
        if (!moveTarget) return;
        closeDialog();
        try {
          const res = await apiPost("/api/move", {
            src: entry.rel_path,
            dst: moveTarget,
          });
          if (!res.ok) {
            const d = await res.json().catch(() => ({}));
            alert("Move failed: " + (d.error || res.status));
          }
        } catch (e) {}
        load(state.path);
      };

      actions.appendChild(cancelBtn);
      actions.appendChild(moveBtn);
      body.appendChild(treeWrap);
      body.appendChild(actions);

      // Build tree after DOM is in place
      buildMoveTree(treeWrap, "", entry.rel_path);
    });
  }

  async function buildMoveTree(container, dirPath, excludePath) {
    const dirs = await getDirs(dirPath);
    for (const dir of dirs) {
      if (dir.rel_path === excludePath) continue;

      const wrap = el("div");
      const row = el("div", "move-tree-row");
      const caret = el("span", "tree-caret");
      const icon = el("span", "tree-icon");
      const label = el("span", "tree-label", dir.name || state.meta.root_name || "root");

      row.appendChild(caret);
      row.appendChild(icon);
      row.appendChild(label);

      row.onclick = (ev) => {
        ev.stopPropagation();
        container
          .closest(".dialog-body")
          .querySelectorAll(".move-tree-row.selected")
          .forEach((r) => r.classList.remove("selected"));
        row.classList.add("selected");
        const moveBtn = container.closest(".dialog-body").querySelector(".primary-btn");
        if (moveBtn) {
          moveBtn.disabled = false;
          moveBtn.style.opacity = "";
        }
        // Store target in a closure-accessible variable by traversing up
        row.dataset.target = dir.rel_path;
        // Update the top-level moveTarget via the button's data
        const dlgBody = container.closest(".dialog-body");
        dlgBody.dataset.moveTarget = dir.rel_path;
      };

      const children = el("div", "move-tree-children");
      children.style.display = "none";

      caret.onclick = async (ev) => {
        ev.stopPropagation();
        const open = row.classList.toggle("open");
        children.style.display = open ? "" : "none";
        if (open && !children.dataset.loaded) {
          await buildMoveTree(children, dir.rel_path, excludePath);
          children.dataset.loaded = "1";
        }
      };

      wrap.appendChild(row);
      wrap.appendChild(children);
      container.appendChild(wrap);
    }
  }

  // Fix: wire move button to read the data attribute at click time
  function patchMoveButton() {
    const dlg = $("#dialog");
    dlg.addEventListener("click", (ev) => {
      const btn = ev.target.closest(".primary-btn");
      if (!btn) return;
      const body = dlg.querySelector("#dialog-body");
      if (body && body.dataset.moveTarget) {
        btn.dataset.pendingMove = body.dataset.moveTarget;
      }
    });
  }

  // Properties dialog
  function doProps(entry) {
    openDialog("Properties", (body) => {
      const table = document.createElement("table");
      table.className = "props-table";

      const rows = [
        ["Name", entry.name],
        ["Type", entry.is_dir ? "Folder" : (entry.kind || "file")],
        ["Path", "/" + entry.rel_path],
        ["Size", entry.is_dir ? "—" : fmtSize(entry.size)],
        ["Modified", fmtDate(entry.modified)],
      ];

      for (const [k, v] of rows) {
        const tr = document.createElement("tr");
        const tdKey = el("td", "prop-key", k);
        const tdVal = el("td", "prop-val", v);
        tr.appendChild(tdKey);
        tr.appendChild(tdVal);
        table.appendChild(tr);
      }

      body.appendChild(table);
    });
  }

  // ── Upload ─────────────────────────────────────────────────────────────────

  async function uploadFiles(fileList) {
    if (!state.meta.allow_upload || !fileList.length) return;

    const form = new FormData();
    for (const file of fileList) {
      form.append("file", file, file.name);
    }

    $("#status").textContent = "Uploading";
    try {
      const res = await apiJson("/api/upload?path=" + enc(state.path), {
        method: "POST",
        body: form,
      });
      if (res.ok) {
        load(state.path);
      } else {
        $("#status").textContent = "Upload failed";
      }
    } catch (e) {
      if (e.message !== "unauthorized") {
        $("#status").textContent = "Upload failed";
      }
    }
  }

  // ── View / theme ───────────────────────────────────────────────────────────

  function setView(view) {
    state.view = view;
    localStorage.setItem("servethis.view", view);
    document.body.dataset.view = view;
    const files = $("#files");
    if (!files.classList.contains("hidden")) {
      files.className = "files " + view;
      if (state.searching) {
        runSearch($("#search").value.trim());
      } else {
        load(state.path);
      }
    }
  }

  function setTheme(theme) {
    document.documentElement.dataset.theme = theme;
    localStorage.setItem("servethis.theme", theme);
  }

  function clearSearchInput() {
    $("#search").value = "";
    $("#search-clear").classList.add("hidden");
  }

  // ── Login ──────────────────────────────────────────────────────────────────

  function showLogin() {
    $("#login").classList.remove("hidden");
    $("#login-password").focus();
  }

  async function submitLogin() {
    const password = $("#login-password").value;
    const error = $("#login-error");
    error.classList.add("hidden");

    try {
      const res = await fetch("/api/login", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ password }),
      });
      if (res.ok) {
        $("#login").classList.add("hidden");
        await boot();
      } else {
        error.classList.remove("hidden");
      }
    } catch (e) {
      error.classList.remove("hidden");
    }
  }

  // ── Event binding ──────────────────────────────────────────────────────────

  function bindEvents() {
    window.addEventListener("hashchange", () => load(currentHashPath()));

    $("#view-toggle").onclick = () =>
      setView(state.view === "grid" ? "list" : "grid");

    $("#theme-toggle").onclick = () =>
      setTheme(
        document.documentElement.dataset.theme === "dark" ? "light" : "dark"
      );

    $("#modal-close").onclick = closeModal;
    $(".modal-backdrop").onclick = closeModal;
    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape") {
        closeModal();
        closeDialog();
        hideCtxMenu();
      }
    });

    let timer = null;
    const input = $("#search");
    input.addEventListener("input", () => {
      const value = input.value.trim();
      $("#search-clear").classList.toggle("hidden", value.length === 0);
      clearTimeout(timer);
      timer = setTimeout(() => {
        if (value) runSearch(value);
        else load(state.path);
      }, 250);
    });
    $("#search-clear").onclick = () => {
      clearSearchInput();
      load(state.path);
    };

    $("#sidebar-toggle").onclick = () => $("#sidebar").classList.toggle("open");

    $("#upload-btn").onclick = () => $("#file-input").click();
    $("#file-input").onchange = (ev) => {
      uploadFiles(ev.target.files);
      ev.target.value = "";
    };

    $("#login-submit").onclick = submitLogin;
    $("#login-password").addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") submitLogin();
    });

    // Dialog close button
    $("#dialog-close").onclick = closeDialog;
    $("#dialog-backdrop").onclick = closeDialog;

    // Context menu: close on click outside
    document.addEventListener("mousedown", (ev) => {
      const menu = $("#ctx-menu");
      if (!menu.classList.contains("hidden") && !menu.contains(ev.target)) {
        hideCtxMenu();
      }
    });

    // Context menu: blank area right-click
    $("#content").addEventListener("contextmenu", (ev) => {
      if (ev.target.closest(".tile, .row:not(.head)")) return;
      ev.preventDefault();
      showCtxMenu(ev.clientX, ev.clientY, null);
    });

    // Context menu actions
    $("#ctx-open").onclick = () => {
      const e = ctxEntry;
      hideCtxMenu();
      if (e) activate(e);
    };

    $("#ctx-open-tab").onclick = () => {
      const e = ctxEntry;
      hideCtxMenu();
      if (!e) return;
      if (e.is_dir) {
        window.open(location.origin + "/#" + encodeURI(e.rel_path), "_blank");
      } else {
        window.open(fileUrl(e.rel_path), "_blank");
      }
    };

    $("#ctx-rename").onclick = () => {
      const e = ctxEntry;
      hideCtxMenu();
      if (e) doRename(e);
    };

    $("#ctx-delete").onclick = () => {
      const e = ctxEntry;
      hideCtxMenu();
      if (e) doDelete(e);
    };

    $("#ctx-copy-entry").onclick = () => {
      const e = ctxEntry;
      hideCtxMenu();
      if (e) clipboard = { entry: e, cut: false };
    };

    $("#ctx-cut-entry").onclick = () => {
      const e = ctxEntry;
      hideCtxMenu();
      if (e) clipboard = { entry: e, cut: true };
    };

    $("#ctx-paste-entry").onclick = () => {
      hideCtxMenu();
      doPaste(state.path);
    };

    $("#ctx-paste-blank").onclick = () => {
      hideCtxMenu();
      doPaste(state.path);
    };

    $("#ctx-move").onclick = () => {
      const e = ctxEntry;
      hideCtxMenu();
      if (e) doMove(e);
    };

    // Move dialog: capture selected target when Move button is clicked
    $("#dialog").addEventListener("click", (ev) => {
      if (!ev.target.closest(".primary-btn")) return;
      const body = $("#dialog-body");
      const target = body && body.dataset.moveTarget;
      if (target) {
        ev.target.dataset.resolvedTarget = target;
      }
    });

    $("#ctx-props").onclick = () => {
      const e = ctxEntry;
      hideCtxMenu();
      if (e) doProps(e);
    };

    $("#ctx-mkdir").onclick = () => {
      hideCtxMenu();
      doMkdir();
    };

    $("#ctx-touch").onclick = () => {
      hideCtxMenu();
      doTouch();
    };

    bindDragAndDrop();
    patchMoveButton();
  }

  function bindDragAndDrop() {
    const hint = $("#drop-hint");
    let depth = 0;

    window.addEventListener("dragenter", (ev) => {
      if (!state.meta || !state.meta.allow_upload) return;
      ev.preventDefault();
      depth++;
      hint.classList.remove("hidden");
    });
    window.addEventListener("dragover", (ev) => {
      if (!state.meta || !state.meta.allow_upload) return;
      ev.preventDefault();
    });
    window.addEventListener("dragleave", () => {
      depth = Math.max(0, depth - 1);
      if (depth === 0) hint.classList.add("hidden");
    });
    window.addEventListener("drop", (ev) => {
      if (!state.meta || !state.meta.allow_upload) return;
      ev.preventDefault();
      depth = 0;
      hint.classList.add("hidden");
      if (ev.dataTransfer && ev.dataTransfer.files.length) {
        uploadFiles(ev.dataTransfer.files);
      }
    });
  }

  // ── Boot ───────────────────────────────────────────────────────────────────

  async function boot() {
    const res = await fetch("/api/meta");
    state.meta = await res.json();

    if (state.meta.auth_required && !state.meta.authed) {
      showLogin();
      return;
    }

    $("#upload-btn").classList.toggle("hidden", !state.meta.allow_upload);
    load(currentHashPath());
  }

  function init() {
    setTheme(localStorage.getItem("servethis.theme") || "light");
    document.body.dataset.view = state.view;
    bindEvents();
    boot();
  }

  init();
})();
