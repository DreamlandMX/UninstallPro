<script lang="ts">
  import { onMount } from "svelte";
  import { revealInFolder, type DiskRow, type Program, type SegmentKey, type TypeRow } from "./api";
  import AppIcon from "./AppIcon.svelte";
  import Icon from "./Icon.svelte";
  import Rec from "./Rec.svelte";
  import SpaceClean from "./SpaceClean.svelte";
  import { mainAction } from "./actions";
  import { batchActive } from "./batch.svelte";
  import { flow, start } from "./flow.svelte";
  import { partLabel } from "./footprint";
  import { formatSize } from "./format";
  import { store } from "./inventory.svelte";
  import { loadItems, needsLoad, space } from "./spacescan.svelte";
  import {
    cancel, disk, enter, loadDrives, loadView, recycle, refreshOverview, rowKey, scan, scanned, setDrive, setView, toggle,
    type DiskView,
  } from "./disk.svelte";

  const nf = new Intl.NumberFormat("zh-CN");
  const PROG_TOP = 40;

  onMount(async () => {
    await loadDrives();
    if (!disk.overview) await refreshOverview();
    const sys = disk.drives.find((d) => d.system)?.drive;
    if (!scanned() && !disk.scanning && !disk.autoScanned && sys && disk.drive === sys) {
      disk.autoScanned = true;
      void scan(sys);
    } else void loadView();
  });

  // 占用算完后才算清理列表（后端要用算好的占用）
  $effect(() => {
    if (needsLoad()) void loadItems();
  });
  // 程序占用或清理列表变了：概况里的「程序」「可以清理」跟着变
  let seenKey = "";
  $effect(() => {
    const k = `${store.footprintRun}/${store.scanning}/${space.loadedRun}`;
    if (k !== seenKey) {
      seenKey = k;
      if (scanned()) void refreshOverview();
    }
  });

  // ---------- 盘 ----------

  const info = $derived(disk.drives.find((d) => d.drive === disk.drive) ?? null);
  const ov = $derived(scanned() ? disk.overview : null);
  const total = $derived(ov?.total ?? info?.total ?? 0);
  const used = $derived(ov?.used ?? (info ? info.total - info.free : 0));
  const pct = (b: number) => (total > 0 ? (b / total) * 100 : 0);
  const pctText = (b: number) => {
    const p = pct(b);
    return `${p < 10 ? p.toFixed(1) : Math.round(p)}%`;
  };
  const onThisDrive = (path: string) => {
    const d = disk.drive.toLowerCase();
    return !!d && path.toLowerCase().startsWith(d + "\\");
  };

  const SEG_COLOR: Record<SegmentKey, string> = {
    program: "var(--accent)",
    user: "var(--b2)",
    system: "var(--sys)",
    other: "var(--other)",
    cleanable: "var(--green)",
  };

  function fmtTime(ms: number) {
    const d = new Date(ms);
    return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  }
  function fmtDate(ms: number) {
    if (!ms) return "—";
    const d = new Date(ms);
    const md = `${d.getMonth() + 1}/${d.getDate()}`;
    return d.getFullYear() === new Date().getFullYear() ? md : `${d.getFullYear()}/${md}`;
  }

  const meta = $derived.by(() => {
    if (disk.scanning) return disk.scanning === disk.drive ? "正在扫描…" : `正在扫描 ${disk.scanning}…`;
    if (!ov) return "";
    let s = `扫描于 ${fmtTime(ov.finishedAt)} · 用时 ${(ov.elapsedMs / 1000).toFixed(1)} 秒 · ${nf.format(ov.files)} 个文件`;
    if (ov.unreadable > 0) s += ` · ${nf.format(ov.unreadable)} 个文件夹读不了`;
    return s;
  });

  // ---------- 可以清理 ----------

  const sum = (xs: { bytes: number | null }[]) => xs.reduce((a, x) => a + (x.bytes ?? 0), 0);
  const fresh = $derived(space.loadedRun === store.footprintRun && !space.loading);
  const here = $derived(space.items.filter((x) => onThisDrive(x.target)));
  const cacheHere = $derived(here.filter((x) => x.group === "cache"));
  const orphanHere = $derived(here.filter((x) => x.group === "orphan"));
  const cleanBytes = $derived(sum(here));

  function openList(ids?: number[]) {
    if (ids) space.selected = ids;
    space.view = "list";
  }

  // ---------- 按程序 ----------

  type ProgRow = {
    key: string; p: Program | null; name: string; size: number;
    install: number; data: number; cache: number;
    parts: { label: string; path: string; bytes: number; color: string }[];
  };

  const progRows = $derived.by(() => {
    const rows: ProgRow[] = [];
    for (const p of store.programs) {
      const f = store.footprints[p.id];
      if (!f) continue;
      const r: ProgRow = { key: `p:${p.id}`, p, name: p.name, size: 0, install: 0, data: 0, cache: 0, parts: [] };
      for (const part of f.parts) {
        if (!onThisDrive(part.path) || part.bytes <= 0) continue;
        r.size += part.bytes;
        r.cache += part.cacheBytes;
        if (part.kind === "install") r.install += part.bytes - part.cacheBytes;
        else r.data += part.bytes - part.cacheBytes;
        r.parts.push({
          label: partLabel(part) + (part.shared ? "（与其他程序共用）" : ""),
          path: part.path, bytes: part.bytes, color: part.kind === "install" ? "var(--accent)" : "var(--b2)",
        });
      }
      if (r.size > 0) rows.push(r);
    }
    const orphanBytes = sum(orphanHere);
    if (fresh && orphanBytes > 0)
      rows.push({ key: "orphans", p: null, name: "已卸载软件的残留", size: orphanBytes, install: 0, data: 0, cache: orphanBytes, parts: [] });
    rows.sort((a, b) => b.size - a.size);
    const top = rows.slice(0, PROG_TOP);
    const rest = rows.slice(PROG_TOP);
    return { top, rest: rest.length, restBytes: rest.reduce((a, r) => a + r.size, 0), max: Math.max(1, top[0]?.size ?? 1) };
  });

  // ---------- 按文件夹 ----------

  type FoldLine = { r: DiskRow; depth: number; parent: number };
  const foldLines = $derived.by(() => {
    const out: FoldLine[] = [];
    const walk = (id: number, parentSize: number, depth: number) => {
      for (const r of disk.kids[id] ?? []) {
        out.push({ r, depth, parent: parentSize });
        if (r.id != null && disk.open.includes(r.id)) walk(r.id, r.size, depth + 1);
      }
    };
    walk(disk.cur, disk.me?.size ?? 0, 0);
    return out;
  });

  // ---------- 按类型 / 最大的文件 ----------

  const types = $derived(disk.types?.exts ?? []);
  const typeMax = $derived(Math.max(1, ...types.filter((t) => t.ext !== "*").map((t) => t.bytes)));
  const extOf = (name: string) => {
    const i = name.lastIndexOf(".");
    return i > 0 ? name.slice(i).toLowerCase() : "";
  };
  const bigRows = $derived((disk.top ?? []).filter((r) => disk.topExt == null || extOf(r.name) === disk.topExt));
  const dirOf = (path: string) => {
    const i = path.lastIndexOf("\\");
    return i <= 2 ? path.slice(0, 3) : path.slice(0, i);
  };

  // ---------- 选中 ----------

  type Sel =
    | { kind: "prog"; row: ProgRow }
    | { kind: "type"; row: TypeRow }
    | { kind: "path"; row: DiskRow }
    | null;

  const selected = $derived.by((): Sel => {
    const k = disk.sel;
    if (disk.view === "prog") {
      const r = progRows.top.find((x) => x.key === k) ?? progRows.top[0];
      return r ? { kind: "prog", row: r } : null;
    }
    if (disk.view === "type") {
      const list = types.filter((t) => t.ext !== "*");
      const r = list.find((t) => `t:${t.ext}` === k) ?? list[0];
      return r ? { kind: "type", row: r } : null;
    }
    const list = disk.view === "fold" ? foldLines.map((l) => l.r) : bigRows;
    const usable = list.filter((r) => !r.rest);
    const r = usable.find((x) => rowKey(x) === k) ?? usable[0];
    return r ? { kind: "path", row: r } : null;
  });
  const selKey = $derived(
    !selected ? null : selected.kind === "prog" ? selected.row.key : selected.kind === "type" ? `t:${selected.row.ext}` : rowKey(selected.row),
  );

  function pick(key: string) {
    disk.sel = key;
    confirmDel = null;
    copied = false;
    notice = null;
  }

  // ---------- 动作 ----------

  let confirmDel = $state<string | null>(null);
  let copied = $state(false);
  let notice = $state<string | null>(null);

  async function copyPath(path: string) {
    try {
      await navigator.clipboard.writeText(path);
      copied = true;
      setTimeout(() => (copied = false), 1500);
    } catch {
      notice = "复制失败";
    }
  }

  async function doRecycle(r: DiskRow) {
    confirmDel = null;
    notice = null;
    const ok = await recycle(r);
    if (ok) {
      notice = `已把「${r.name}」放进回收站（${formatSize(r.size)}），可以在回收站或「卸载历史」里还原。`;
      // 清理列表里的项可能已经没了：重新算
      space.loadedRun = -1;
    }
  }

  function enterRow(r: DiskRow) {
    if (r.id == null || r.isFile || r.rest) return;
    disk.sel = null;
    void enter(r.id).catch((e) => (disk.error = String(e)));
  }

  function onFoldKey(e: KeyboardEvent, r: DiskRow) {
    if (r.id == null || r.isFile) return;
    const isOpen = disk.open.includes(r.id);
    if (e.key === "ArrowRight" && !isOpen) {
      e.preventDefault();
      void toggle(r.id);
    } else if (e.key === "ArrowLeft" && isOpen) {
      e.preventDefault();
      void toggle(r.id);
    } else if (e.key === "Enter") {
      e.preventDefault();
      enterRow(r);
    }
  }

  function onlyExt(ext: string) {
    disk.topExt = ext;
    setView("big");
  }

  const busyOther = $derived(flow.phase !== "idle" || batchActive());
  const VIEWS: [DiskView, string][] = [
    ["prog", "按程序"],
    ["fold", "按文件夹"],
    ["type", "按文件类型"],
    ["big", "最大的文件"],
  ];
  const needScan = $derived(disk.view !== "prog" && !scanned());
</script>

{#if space.journal || space.view === "list"}
  <SpaceClean />
{:else}
  <section class="main">
    <header class="head">
      <h1>空间</h1>
      {#if disk.drives.length > 0}
        <div class="seg" role="tablist" aria-label="选择磁盘">
          {#each disk.drives as d (d.drive)}
            <button role="tab" aria-selected={d.drive === disk.drive} onclick={() => { setDrive(d.drive); void loadView(); }}>
              {d.drive}{d.label ? ` ${d.label}` : ""}<span class="cap num">{formatSize(d.total - d.free)} / {formatSize(d.total)}</span>
            </button>
          {/each}
        </div>
      {/if}
      <span class="sp"></span>
      <span class="meta num" title={meta}>{meta}</span>
      {#if disk.scanning}
        <button class="btn" onclick={cancel}>停止扫描</button>
      {:else}
        <button class="btn" disabled={!disk.drive} onclick={() => scan()}><Icon name="refresh" />{scanned() ? "重新扫描" : `扫描 ${disk.drive}`}</button>
      {/if}
    </header>

    <section class="overview" aria-label="磁盘总览">
      <div class="ovl">
        <div class="ov-num">
          <b class="num">{formatSize(used)}</b>
          <span class="num">已用，共 {formatSize(total)}，剩余 {formatSize(total - used)}</span>
        </div>
        {#if ov}
          <div class="stack" role="img" aria-label={ov.segments.map((s) => `${s.label} ${formatSize(s.bytes)}`).join("，")}>
            {#each ov.segments as s (s.key)}{#if s.bytes > 0}<i style="width:{pct(s.bytes)}%;background:{SEG_COLOR[s.key]}"></i>{/if}{/each}
          </div>
          <div class="legend">
            {#each ov.segments as s (s.key)}
              <span title={s.key === "program" && ov.programsEstimated ? "各个程序的占用还没算完，先按 Program Files 和 ProgramData 估算" : null}>
                <em style="background:{SEG_COLOR[s.key]}"></em>{s.label}{s.key === "program" && ov.programsEstimated ? "（估算）" : ""}
                <b class="num">{formatSize(s.bytes)}</b>
              </span>
            {/each}
            <span><em class="free"></em>可用 <b class="num">{formatSize(ov.free)}</b></span>
          </div>
        {:else}
          <div class="stack" aria-hidden="true"><i style="width:{pct(used)}%;background:var(--other)"></i></div>
          <div class="legend">
            {#if disk.scanning === disk.drive && disk.progress}
              <span class="num prog-txt">已找到 {nf.format(disk.progress.files)} 个文件，{formatSize(disk.progress.bytes)}<span class="cur" title={disk.progress.current}>{disk.progress.current}</span></span>
            {:else if disk.scanning === disk.drive}
              <span>正在扫描…</span>
            {:else}
              <span>扫描这个盘后，能看到空间都被什么占了。只读，不会改动任何文件。</span>
            {/if}
          </div>
        {/if}
      </div>
      <div class="clean">
        <div class="t"><span class="dimtxt">可以清理</span><b class="num">{fresh ? formatSize(cleanBytes) : "…"}</b></div>
        <p>
          {#if !fresh}
            {store.scanning ? `正在计算各个程序的占用 ${Object.keys(store.footprints).length} / ${store.programs.length}…` : "正在查找可清理的缓存和残留…"}
          {:else if here.length === 0}
            {disk.drive} 上没有找到软件缓存或已卸载软件的残留。
          {:else}
            软件缓存 {formatSize(sum(cacheHere))}{#if orphanHere.length > 0}，已卸载软件的残留 {formatSize(sum(orphanHere))}{/if}。下一步逐项列出，由你勾选。
          {/if}
        </p>
        <button class="btn p block" disabled={!fresh || space.items.length === 0} onclick={() => openList()}>选择要清理的项</button>
      </div>
    </section>

    <div class="tabsbar">
      <div class="seg" role="tablist" aria-label="查看方式">
        {#each VIEWS as [v, label] (v)}
          <button role="tab" aria-selected={disk.view === v} onclick={() => { setView(v); confirmDel = null; notice = null; }}>{label}</button>
        {/each}
      </div>
      <span class="sp"></span>
      {#if disk.view === "prog"}
        <span class="legend inline">
          <span><em style="background:var(--accent)"></em>程序本体</span>
          <span><em style="background:var(--b2)"></em>数据与设置</span>
          <span><em style="background:var(--green)"></em>可清理的缓存</span>
        </span>
      {:else if disk.view === "fold" && scanned()}
        <nav class="crumb" aria-label="当前位置">
          {#each disk.crumbs as [id, name], i (id)}
            {#if i === disk.crumbs.length - 1}
              <span class="cur">{name}</span>
            {:else}
              <button onclick={() => { disk.sel = null; void enter(id); }}>{name}</button><span class="sep" aria-hidden="true">›</span>
            {/if}
          {/each}
          {#if disk.me}<span class="meta num">{formatSize(disk.me.size)} · {nf.format(disk.me.files)} 个文件</span>{/if}
        </nav>
      {:else if disk.view === "type"}
        <span class="meta">{disk.drive} 上每种文件一共占多少</span>
      {:else if disk.view === "big"}
        {#if disk.topExt != null}
          <span class="meta">最大的 500 个文件里的 {disk.topExt || "无扩展名文件"}</span>
          <button class="btn sm" onclick={() => (disk.topExt = null)}>看全部</button>
        {:else}
          <span class="meta">{disk.drive} 上最大的文件</span>
        {/if}
      {/if}
    </div>

    <div class="work">
      <section class="list">
        {#if needScan}
          <div class="state">
            {#if disk.scanning === disk.drive}
              <p class="dimtxt">正在扫描 {disk.drive}，扫完后显示。{#if disk.progress}已找到 {nf.format(disk.progress.files)} 个文件。{/if}</p>
            {:else}
              <h2>{disk.drive} 还没有扫描</h2>
              <p class="dimtxt">扫描只读取文件夹大小，不会改动任何文件。{disk.overview && disk.overview.drive !== disk.drive ? `只保留最近一次扫描的结果（现在是 ${disk.overview.drive}）。` : ""}</p>
              <button class="btn p" onclick={() => scan()}>扫描 {disk.drive}</button>
            {/if}
          </div>
        {:else if disk.view === "prog"}
          <div class="thead g prog"><span>程序</span><span>组成</span><span class="r">大小</span><span class="r">占盘</span></div>
          <div class="rows" role="listbox" aria-label="按程序的占用">
            {#if !store.loaded}
              <p class="state dimtxt">{store.error ?? "正在读取程序列表…"}</p>
            {:else if progRows.top.length === 0}
              <p class="state dimtxt">{store.scanning ? "正在计算各个程序的占用…" : `${disk.drive} 上没有算出程序的占用。`}</p>
            {/if}
            {#each progRows.top as r (r.key)}
              <button class="row g prog" role="option" aria-selected={r.key === selKey} onclick={() => pick(r.key)}>
                <span class="nm">
                  {#if r.p}
                    <AppIcon name={r.name} src={store.icons[r.p.id]} size={24} />
                  {:else}
                    <span class="ico ghost" aria-hidden="true"><Icon name="sweep" /></span>
                  {/if}
                  <span class="t" class:dimtxt={!r.p} title={r.name}>{r.name}</span>
                  {#if !r.p}<Rec level="ok" />{/if}
                </span>
                <span class="bar" style="width:{Math.max(1, (r.size / progRows.max) * 100)}%" aria-hidden="true">
                  {#each [[r.install, "var(--accent)"], [r.data, "var(--b2)"], [r.cache, "var(--green)"]] as [v, c]}
                    {#if Number(v) > 0}<i style="flex:{v};background:{c}"></i>{/if}
                  {/each}
                </span>
                <span class="r num">{formatSize(r.size)}</span>
                <span class="r num pctc">{pctText(r.size)}</span>
              </button>
            {/each}
            {#if progRows.rest > 0}
              <div class="row g prog static">
                <span class="nm"><span class="ico ghost" aria-hidden="true">…</span><span class="t dimtxt">其余 {progRows.rest} 个程序</span></span>
                <span></span>
                <span class="r num dimtxt">{formatSize(progRows.restBytes)}</span>
                <span class="r num pctc">{pctText(progRows.restBytes)}</span>
              </div>
            {/if}
          </div>
        {:else if disk.view === "fold"}
          <div class="thead g fold"><span>名称</span><span>占上一级</span><span class="r">大小</span><span class="r">修改</span><span>这是什么</span></div>
          <div class="rows" role="tree" aria-label="按文件夹的占用">
            {#each foldLines as { r, depth, parent } (rowKey(r) + "@" + depth)}
              {@const isDir = r.id != null && !r.isFile && !r.rest}
              {@const open = isDir && disk.open.includes(r.id!)}
              {@const share = parent > 0 ? (r.size / parent) * 100 : 0}
              <button
                class="row g fold" class:static={r.rest > 0} role="treeitem"
                aria-selected={rowKey(r) === selKey} aria-expanded={isDir && r.dirs + r.files > 0 ? open : undefined}
                onclick={() => !r.rest && pick(rowKey(r))} ondblclick={() => enterRow(r)} onkeydown={(e) => onFoldKey(e, r)}
              >
                <span class="nm" style="padding-left:{depth * 20}px">
                  {#if isDir}
                    <span class="tw" class:open role="presentation" onclick={(e) => { e.stopPropagation(); void toggle(r.id!); }}><Icon name="chev" /></span>
                  {:else}
                    <span class="tw none"></span>
                  {/if}
                  <span class="fic" class:folder={!r.isFile && !r.rest}><Icon name={r.isFile ? "file" : "folder"} /></span>
                  <span class="t" class:dimtxt={r.rest > 0} title={r.path || r.name}>{r.name}</span>
                </span>
                <span class="pbar"><span class="tr"><i style="width:{Math.min(100, share)}%"></i></span><span class="num">{share.toFixed(share < 10 ? 1 : 0)}%</span></span>
                <span class="r num">{formatSize(r.size)}</span>
                <span class="r num dimtxt">{r.rest ? "—" : fmtDate(r.modified)}</span>
                <span class="note">
                  {#if r.rec}<Rec level={r.rec} />{/if}
                  <span class="tx" title={r.denied ? "没有权限读取，大小偏小" : (r.note ?? "")}>{r.denied ? "没有权限读取" : (r.note ?? "")}</span>
                </span>
              </button>
            {/each}
            {#if foldLines.length === 0 && !disk.loading}<p class="state dimtxt">这个文件夹是空的。</p>{/if}
          </div>
        {:else if disk.view === "type"}
          <div class="thead g type"><span>扩展名</span><span>是什么</span><span></span><span class="r">大小</span><span class="r">文件数</span></div>
          <div class="rows" role="listbox" aria-label="按文件类型的占用">
            {#each types as t (t.ext)}
              {#if t.ext === "*"}
                <div class="row g type static">
                  <span class="dimtxt">其他</span><span class="dimtxt">{t.label}</span><span></span>
                  <span class="r num dimtxt">{formatSize(t.bytes)}</span><span class="r num dimtxt">{nf.format(t.files)}</span>
                </div>
              {:else}
                <button class="row g type" role="option" aria-selected={`t:${t.ext}` === selKey} onclick={() => pick(`t:${t.ext}`)}>
                  <span class="num ext">{t.ext || "无扩展名"}</span>
                  <span class="dimtxt one">{t.label}</span>
                  <span class="pbar"><span class="tr"><i style="width:{(t.bytes / typeMax) * 100}%"></i></span></span>
                  <span class="r num">{formatSize(t.bytes)}</span>
                  <span class="r num dimtxt">{nf.format(t.files)}</span>
                </button>
              {/if}
            {/each}
          </div>
        {:else}
          <div class="thead g big"><span>文件</span><span>这是什么</span><span class="r">大小</span></div>
          <div class="rows" role="listbox" aria-label="最大的文件">
            {#each bigRows as r (r.path)}
              <button class="row tall g big" role="option" aria-selected={rowKey(r) === selKey} onclick={() => pick(rowKey(r))}>
                <span class="nm">
                  <span class="fic"><Icon name="file" /></span>
                  <span class="two"><span class="a" title={r.name}>{r.name}</span><span class="b" title={r.path}>{dirOf(r.path)}</span></span>
                </span>
                <span class="note">{#if r.rec}<Rec level={r.rec} />{/if}<span class="tx" title={r.note ?? ""}>{r.note ?? ""}</span></span>
                <span class="r num">{formatSize(r.size)}</span>
              </button>
            {/each}
            {#if disk.top && bigRows.length === 0}<p class="state dimtxt">没有这种文件。</p>{/if}
          </div>
        {/if}
        {#if disk.error}<p class="err">{disk.error}</p>{/if}
      </section>

      <aside class="detail" aria-label="详情">
        <div class="dscroll">
          {#if needScan || !selected}
            <p class="dimtxt">选一行查看详情。</p>
          {:else if selected.kind === "prog" && !selected.row.p}
            {@const r = selected.row}
            <div class="dh">
              <span class="ico ghost big" aria-hidden="true"><Icon name="sweep" /></span>
              <div><h2>已卸载软件的残留</h2><div class="sub">{disk.drive} 上 {orphanHere.length} 个文件夹</div></div>
            </div>
            <div class="dbig num">{formatSize(r.size)}</div>
            <div class="dsmall">占这个盘的 {pctText(r.size)}</div>
            <div class="dsec">
              <h3>这是什么</h3>
              <p class="explain"><Rec level="ok" /> 软件卸载后留下的文件夹，主人已经不在了，留着只占地方。下一步按把握大小分三组列出来，你勾选后再删。</p>
            </div>
          {:else if selected.kind === "prog" && selected.row.p}
            {@const r = selected.row}
            {@const p = selected.row.p}
            <div class="dh">
              <AppIcon name={p.name} src={store.icons[p.id]} size={40} />
              <div><h2>{p.name}</h2><div class="sub">{[p.publisher, p.version].filter(Boolean).join(" · ")}</div></div>
            </div>
            <div class="dbig num">{formatSize(r.size)}</div>
            <div class="dsmall">占这个盘的 {pctText(r.size)}</div>
            <div class="dsec">
              <h3>由哪些部分组成</h3>
              {#each r.parts as part (part.path)}
                <div class="part">
                  <em style="background:{part.color}"></em><span>{part.label}</span><span class="num">{formatSize(part.bytes)}</span>
                  <span class="p" title={part.path}>{part.path}</span>
                </div>
              {/each}
              {#if r.cache > 0}
                <div class="part">
                  <em style="background:var(--green)"></em><span>其中可清理的缓存</span><span class="num">{formatSize(r.cache)}</span>
                  <span class="p">缓存文件夹，删了程序会自己重新生成</span>
                </div>
              {/if}
            </div>
          {:else if selected.kind === "type"}
            {@const t = selected.row}
            <div class="dh"><div><h2>{t.ext || "无扩展名"} 文件</h2><div class="sub">{t.label}</div></div></div>
            <div class="dbig num">{formatSize(t.bytes)}</div>
            <div class="dsmall num">{nf.format(t.files)} 个文件，占这个盘的 {pctText(t.bytes)}</div>
          {:else if selected.kind === "path"}
            {@const r = selected.row}
            <div class="dh">
              <span class="fic huge" class:folder={!r.isFile}><Icon name={r.isFile ? "file" : "folder"} /></span>
              <div><h2>{r.name}</h2><div class="sub">{r.isFile ? "文件" : "文件夹"}</div></div>
            </div>
            <div class="dbig num">{formatSize(r.size)}</div>
            <div class="dsmall">占这个盘的 {pctText(r.size)}</div>
            <div class="dsec">
              <h3>这是什么</h3>
              <p class="explain">{#if r.rec}<Rec level={r.rec} /> {/if}{r.note ?? "没有认出来，看名字和里面的文件判断。"}</p>
              {#if r.denied}<p class="why">有些子文件夹没有权限读取，实际可能更大。</p>{/if}
            </div>
            <div class="dsec"><h3>位置</h3><div class="pathbox">{r.path}</div></div>
            {#if !r.isFile}
              <div class="dsec">
                <dl class="kv">
                  <dt>文件数</dt><dd class="num">{nf.format(r.files)}</dd>
                  <dt>子文件夹</dt><dd class="num">{nf.format(r.dirs)}</dd>
                  <dt>最近修改</dt><dd class="num">{fmtDate(r.modified)}</dd>
                </dl>
              </div>
            {:else}
              <div class="dsec"><dl class="kv"><dt>修改时间</dt><dd class="num">{fmtDate(r.modified)}</dd></dl></div>
            {/if}
          {/if}
          {#if notice}<p class="notice" role="status">{notice}</p>{/if}
        </div>

        {#if !needScan && selected}
          <div class="dact">
            {#if selected.kind === "prog" && !selected.row.p}
              <button class="btn p" onclick={() => openList()}>选择要清理的项</button>
            {:else if selected.kind === "prog" && selected.row.p}
              {@const p = selected.row.p}
              {@const caches = space.items.filter((x) => x.group === "cache" && x.programId === p.id && !x.blocked)}
              {@const act = mainAction(p, busyOther)}
              <button class="btn p" disabled={!fresh || caches.length === 0} title={caches.length === 0 ? "没有找到这个程序可以清理的缓存" : null}
                onclick={() => openList(caches.map((x) => x.id))}>
                清理缓存{caches.length > 0 ? ` ${formatSize(sum(caches))}` : ""}
              </button>
              <div class="rowb">
                <button class="btn" disabled={!p.installLocation} onclick={() => p.installLocation && revealInFolder(p.installLocation)}>打开安装位置</button>
                <button class="btn danger" disabled={act.disabled} title={act.title || null} onclick={() => start(p, act.force)}>{act.force ? "强制删除…" : "卸载…"}</button>
              </div>
            {:else if selected.kind === "type"}
              {@const t = selected.row}
              <button class="btn" onclick={() => onlyExt(t.ext)}>在「最大的文件」里只看 {t.ext || "无扩展名文件"}</button>
            {:else if selected.kind === "path"}
              {@const r = selected.row}
              <div class="rowb">
                <button class="btn" onclick={() => revealInFolder(r.path)}>打开所在位置</button>
                <button class="btn" onclick={() => copyPath(r.path)}>{copied ? "已复制" : "复制路径"}</button>
              </div>
              {#if r.cleanableId != null}
                <button class="btn" onclick={() => openList([r.cleanableId!])}>在清理列表里勾选它</button>
              {/if}
              {#if confirmDel === r.path}
                <div class="confirm" role="alertdialog" aria-label="确认删除">
                  <p>把「{r.name}」（{formatSize(r.size)}）放进回收站？可以从回收站还原。</p>
                  <div class="rowb">
                    <button class="btn" onclick={() => (confirmDel = null)}>取消</button>
                    <button class="btn p" disabled={!!disk.recycling} onclick={() => doRecycle(r)}>{disk.recycling ? "正在删除…" : "放进回收站"}</button>
                  </div>
                </div>
              {:else}
                <button class="btn danger" disabled={!!r.block || !!disk.recycling || !!disk.scanning}
                  onclick={() => { confirmDel = r.path; notice = null; }}>删除…</button>
                {#if r.block}<p class="why">{r.block}</p>{:else if disk.scanning}<p class="why">扫描进行中，扫完再删。</p>{/if}
              {/if}
            {/if}
          </div>
        {/if}
      </aside>
    </div>
  </section>
{/if}

<style>
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--white); }
  .head { height: 56px; display: flex; align-items: center; gap: 16px; padding: 0 24px; border-bottom: 1px solid var(--line); flex-shrink: 0; }
  .head h1 { font-size: 15px; font-weight: 600; white-space: nowrap; }
  .sp { flex: 1; }
  .meta { color: var(--faint); font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .num { font-variant-numeric: tabular-nums; }
  .dimtxt { color: var(--dim); }
  .err { color: var(--red); font-size: 13px; padding: 8px 24px; }

  .seg { display: flex; gap: 2px; background: var(--hover); border-radius: 8px; padding: 2px; flex-shrink: 0; }
  .seg button {
    border: 0; background: transparent; color: var(--dim); height: 28px; padding: 0 12px; border-radius: 6px; cursor: pointer;
    display: flex; align-items: center; gap: 8px; white-space: nowrap; transition: background-color 140ms, color 140ms;
  }
  .seg button:hover { color: var(--text); }
  .seg button[aria-selected="true"] { background: var(--white); font-weight: 500; color: var(--text); box-shadow: 0 0 0 1px var(--line), 0 1px 2px rgba(0, 0, 0, .04); }
  .seg .cap { font-size: 13px; color: var(--faint); font-weight: 400; }

  .head .btn { flex-shrink: 0; white-space: nowrap; }
  .btn.block { width: 100%; justify-content: center; }
  .btn.sm { height: 26px; padding: 0 10px; }
  .btn.danger { color: var(--red); }
  .btn:active:not(:disabled) { transform: translateY(1px); }

  .overview { display: grid; grid-template-columns: 1fr auto; gap: 24px; align-items: center; padding: 20px 24px; border-bottom: 1px solid var(--line); flex-shrink: 0; }
  .ovl { min-width: 0; }
  .ov-num { display: flex; align-items: baseline; gap: 12px; }
  .ov-num b { font-size: 24px; font-weight: 600; letter-spacing: -.01em; }
  .ov-num span { color: var(--dim); }
  .stack { display: flex; gap: 2px; height: 12px; margin-top: 12px; border-radius: 4px; overflow: hidden; background: var(--track); }
  .stack i { display: block; height: 100%; }
  .legend { display: flex; flex-wrap: wrap; gap: 4px 20px; margin-top: 12px; font-size: 13px; color: var(--dim); min-width: 0; }
  .legend span { display: inline-flex; align-items: center; gap: 8px; }
  .legend em { width: 10px; height: 10px; border-radius: 3px; display: inline-block; flex-shrink: 0; }
  .legend em.free { background: var(--track); box-shadow: inset 0 0 0 1px var(--line); }
  .legend b { font-weight: 500; color: var(--text); }
  .legend.inline { margin: 0; flex-wrap: nowrap; }
  .prog-txt { min-width: 0; max-width: 100%; }
  .prog-txt .cur { color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; direction: rtl; text-align: left; }
  .clean { width: clamp(240px, 28vw, 300px); padding: 16px; border: 1px solid var(--line); border-radius: 8px; background: var(--sunk); }
  .clean .t { display: flex; align-items: baseline; gap: 8px; }
  .clean .t b { font-size: 20px; font-weight: 600; color: var(--green); }
  .clean p { color: var(--dim); font-size: 13px; margin: 4px 0 12px; line-height: 1.5; }

  .tabsbar { height: 48px; display: flex; align-items: center; gap: 16px; padding: 0 24px; border-bottom: 1px solid var(--line); flex-shrink: 0; min-width: 0; }
  .crumb { display: flex; align-items: center; gap: 4px; font-size: 13px; color: var(--dim); min-width: 0; overflow: hidden; }
  .crumb button { border: 0; background: none; color: var(--dim); cursor: pointer; padding: 2px 4px; border-radius: 4px; white-space: nowrap; }
  .crumb button:hover { color: var(--accent); background: var(--hover); }
  .crumb .cur { color: var(--text); font-weight: 500; padding: 2px 4px; white-space: nowrap; }
  .crumb .sep { color: var(--faint); }
  .crumb .meta { margin-left: 8px; }

  .work { flex: 1; display: flex; min-height: 0; }
  .list { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .thead { flex-shrink: 0; height: 36px; white-space: nowrap; border-bottom: 1px solid var(--line); font-size: 13px; color: var(--faint); }
  .thead > span { overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .rows { flex: 1; overflow-y: auto; overflow-x: hidden; min-height: 0; overscroll-behavior: contain; }
  .g { display: grid; align-items: center; gap: 16px; padding: 0 24px; }
  .r { text-align: right; }
  .row { width: 100%; height: 44px; border: 0; border-bottom: 1px solid var(--line2); background: none; text-align: left; cursor: pointer; font: inherit; color: var(--text); transition: background-color 140ms; }
  .row:hover { background: var(--hover); }
  .row[aria-selected="true"] { background: var(--rowon); }
  .row.static { cursor: default; }
  .row.static:hover { background: none; }
  .row:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .row.tall { height: 56px; }
  .state { padding: 28px 24px; max-width: 620px; }
  .state h2 { font-size: 15px; font-weight: 600; margin-bottom: 6px; }
  .state p { line-height: 1.6; margin-bottom: 12px; }

  .g.prog { grid-template-columns: minmax(150px, 240px) minmax(48px, 1fr) 72px 52px; }
  .nm { display: flex; align-items: center; gap: 12px; min-width: 0; }
  .nm .t { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .ico { width: 24px; height: 24px; border-radius: 6px; display: grid; place-items: center; font-size: 13px; flex-shrink: 0; }
  .ico.ghost { background: var(--track); color: var(--dim); }
  .ico.big { width: 40px; height: 40px; border-radius: 10px; }
  .bar { display: flex; height: 8px; border-radius: 4px; overflow: hidden; min-width: 2px; }
  .bar i { display: block; height: 100%; }
  .bar i + i { margin-left: 2px; }
  .pctc { color: var(--faint); font-size: 13px; }

  .g.fold { grid-template-columns: minmax(180px, 1fr) 108px 72px 64px minmax(160px, 1fr); gap: 12px; }
  .tw { width: 16px; height: 16px; color: var(--faint); display: grid; place-items: center; flex-shrink: 0; cursor: pointer; border-radius: 4px; transition: transform 200ms; }
  .tw :global(svg) { width: 12px; height: 12px; }
  .tw:hover { background: var(--line); color: var(--text); }
  .tw.open { transform: rotate(90deg); }
  .tw.none { visibility: hidden; }
  .fic { display: grid; place-items: center; color: var(--faint); flex-shrink: 0; }
  .fic.folder { color: #d9a53c; }
  .fic.huge :global(svg) { width: 28px; height: 28px; }
  .pbar { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .pbar .tr { flex: 1; height: 6px; border-radius: 3px; background: var(--track); overflow: hidden; }
  .pbar .tr i { display: block; height: 100%; background: var(--accent); border-radius: 3px; }
  .pbar span.num { width: 44px; text-align: right; font-size: 13px; color: var(--faint); }
  .note { display: flex; align-items: center; gap: 8px; min-width: 0; font-size: 13px; color: var(--dim); }
  .note .tx { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }

  .g.type { grid-template-columns: 96px minmax(140px, 1fr) 1.2fr 72px 88px; }
  .ext { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .one { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .g.big { grid-template-columns: minmax(240px, 1.3fr) minmax(200px, 1fr) 72px; }
  .two { display: flex; flex-direction: column; min-width: 0; }
  .two .a { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .two .b { font-family: "Cascadia Mono", Consolas, monospace; font-size: 13px; color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .detail { width: clamp(260px, 28%, 320px); flex-shrink: 0; border-left: 1px solid var(--line); display: flex; flex-direction: column; background: var(--sunk); min-height: 0; }
  .dscroll { flex: 1; overflow: auto; padding: 24px; }
  .dh { display: flex; align-items: center; gap: 12px; }
  .dh h2 { font-size: 15px; font-weight: 600; line-height: 1.3; word-break: break-word; }
  .dh .sub { color: var(--faint); font-size: 13px; }
  .dbig { font-size: 28px; font-weight: 600; margin: 24px 0 4px; letter-spacing: -.01em; }
  .dsmall { color: var(--dim); font-size: 13px; }
  .dsec { margin-top: 24px; }
  .dsec h3 { font-size: 13px; font-weight: 600; color: var(--dim); margin-bottom: 8px; }
  .part { display: grid; grid-template-columns: 10px 1fr auto; gap: 2px 12px; align-items: center; padding: 8px 0; border-bottom: 1px solid var(--line2); }
  .part:last-child { border-bottom: 0; }
  .part em { width: 10px; height: 10px; border-radius: 3px; }
  .part .p { grid-column: 2 / span 2; font-family: "Cascadia Mono", Consolas, monospace; font-size: 13px; color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .explain { line-height: 1.7; }
  .kv { display: grid; grid-template-columns: auto 1fr; gap: 6px 16px; font-size: 13px; }
  .kv dt { color: var(--faint); }
  .kv dd { text-align: right; }
  .pathbox { font-family: "Cascadia Mono", Consolas, monospace; font-size: 13px; color: var(--dim); word-break: break-all; padding: 8px 12px; border: 1px solid var(--line); border-radius: 6px; background: var(--white); user-select: text; -webkit-user-select: text; }
  .notice { margin-top: 16px; font-size: 13px; color: var(--green); line-height: 1.5; }
  .dact { padding: 16px 24px; border-top: 1px solid var(--line); display: flex; flex-direction: column; gap: 8px; }
  .dact > .btn { justify-content: center; }
  .rowb { display: flex; gap: 8px; }
  .rowb .btn { flex: 1; justify-content: center; }
  .why { font-size: 13px; color: var(--faint); line-height: 1.5; }
  .confirm { display: flex; flex-direction: column; gap: 8px; padding: 12px; border: 1px solid var(--line); border-radius: 8px; background: var(--white); }
  .confirm p { font-size: 13px; line-height: 1.5; word-break: break-word; }

  @media (max-width: 1100px) {
    .clean { width: 240px; }
    .g.fold { grid-template-columns: minmax(160px, 1fr) 96px 72px 56px; }
    .g.fold .note { display: none; }
    .thead.g.fold span:last-child { display: none; }
    .g.type { grid-template-columns: 80px minmax(100px, 1fr) 72px 72px; }
    .g.type > :nth-child(3) { display: none; }
    .g.big { grid-template-columns: minmax(200px, 1fr) 72px; }
    .g.big .note, .thead.g.big span:nth-child(2) { display: none; }
    .seg .cap { display: none; }
  }
  @media (max-width: 760px) {
    .overview { grid-template-columns: 1fr; }
    .clean { width: 100%; }
  }
  @media (prefers-reduced-motion: reduce) {
    .seg button, .row, .tw { transition: none; }
  }
</style>
