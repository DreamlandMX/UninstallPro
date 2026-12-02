<script lang="ts">
  import Icon from "./Icon.svelte";
  import AppIcon from "./AppIcon.svelte";
  import Drawer from "./Drawer.svelte";
  import ContextMenu, { type MenuItem } from "./ContextMenu.svelte";
  import ForceDialog from "./ForceDialog.svelte";
  import TraceDialog from "./TraceDialog.svelte";
  import { trace } from "./trace.svelte";
  import { revealInFolder } from "./api";
  import { mainAction } from "./actions";
  import type { Category, Program } from "./api";
  import { store, refresh } from "./inventory.svelte";
  import { flow, start, ui } from "./flow.svelte";
  import { batchActive, startBatch } from "./batch.svelte";
  import { onMount, tick } from "svelte";
  import { daysSince, formatAgo, formatSize } from "./format";
  import { upd, check, exportList, upgradeFor, others, upgrade } from "./updates.svelte";
  import type { Upgradable } from "./api";

  let { category, title }: { category: Category; title: string } = $props();

  type Filter = "all" | "unused" | "recent" | "big" | "service" | "startup" | "updates";
  type SortKey = "name" | "publisher" | "version" | "size" | "lastUsed" | "installDate";

  let query = $state("");
  let filter = $state<Filter>("all");
  let sortKey = $state<SortKey>("name");
  let sortAsc = $state(true);
  let searchEl: HTMLInputElement | undefined = $state();
  let scrollEl: HTMLDivElement | undefined = $state();

  const inCategory = $derived(store.programs.filter((p) => p.category === category));

  const UNUSED_DAYS = 90;
  const RECENT_DAYS = 30;
  const BIG = 1024 ** 3;

  /** 真实占用；还没算出来时为 null */
  function realSize(p: Program): number | null {
    return store.footprints[p.id]?.total ?? null;
  }
  // 进度条以本页最大的程序为满格
  const maxSize = $derived(Math.max(1, ...inCategory.map((p) => realSize(p) ?? 0)));

  function matches(p: Program, q: string): boolean {
    if (!q) return true;
    return [p.name, p.publisher, p.installLocation].some((s) => s?.toLowerCase().includes(q));
  }

  function passesFilter(p: Program): boolean {
    if (filter === "unused") {
      const t = store.lastUsed[p.id];
      return t == null || daysSince(t) >= UNUSED_DAYS;
    }
    if (filter === "recent") {
      if (!p.installDate) return false;
      return daysSince(new Date(p.installDate + "T00:00:00").getTime()) < RECENT_DAYS;
    }
    if (filter === "big") return (realSize(p) ?? 0) >= BIG;
    if (filter === "service") return (store.linkCounts[p.id]?.services ?? 0) > 0;
    if (filter === "startup") return (store.linkCounts[p.id]?.startup ?? 0) > 0;
    if (filter === "updates") return upgradeFor(p.id) != null;
    return true;
  }

  const collator = new Intl.Collator("zh-CN", { numeric: true, sensitivity: "base" });

  function sortValue(p: Program): string | number | null {
    switch (sortKey) {
      case "name": return p.name;
      case "publisher": return p.publisher;
      case "version": return p.version;
      case "size": return realSize(p);
      case "lastUsed": return store.lastUsed[p.id] ?? null;
      case "installDate": return p.installDate;
    }
  }

  const rows = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const list = inCategory.filter((p) => matches(p, q) && passesFilter(p));
    const dir = sortAsc ? 1 : -1;
    return list.sort((a, b) => {
      const va = sortValue(a);
      const vb = sortValue(b);
      // 空值永远排在最后
      if (va == null && vb == null) return collator.compare(a.name, b.name);
      if (va == null) return 1;
      if (vb == null) return -1;
      const c = typeof va === "number" && typeof vb === "number" ? va - vb : collator.compare(String(va), String(vb));
      return c * dir || collator.compare(a.name, b.name);
    });
  });

  const hasUpdates = $derived(!!upd.version && upd.checked);
  const updCount = $derived(inCategory.filter((p) => upgradeFor(p.id) != null).length);
  // 没对上程序列表的可更新包，只在「程序」页的「有更新」下面列出
  const otherUps = $derived(category === "program" && filter === "updates" ? others() : []);
  const upBusy = $derived(flow.phase !== "idle" || batchActive());
  function upTitle(u: Upgradable): string {
    if (upd.running && upd.running !== u.id) return "已经有一个更新在进行";
    if (upBusy) return "卸载进行中，完成后再更新";
    return `用 winget 更新到 ${u.available}`;
  }
  // 检查完有结果就切到「有更新」，让结果一眼可见
  async function checkNow() {
    await check();
    if (upd.checked && updCount + (category === "program" ? others().length : 0) > 0) filter = "updates";
  }

  const selected = $derived(rows.find((p) => p.id === ui.selectedId) ?? null);

  // 勾选（批量卸载）：系统组件页不显示；没有卸载程序或不能卸载的不能勾
  const canBatch = $derived(category !== "system");
  function checkable(p: Program): boolean {
    const a = mainAction(p, false);
    return !a.disabled && !a.force;
  }
  function uncheckableWhy(p: Program): string {
    const a = mainAction(p, false);
    return a.disabled ? a.title : "没有找到它的卸载程序，请单独强制删除";
  }
  let checked = $state<string[]>([]);
  let anchor = $state<number | null>(null);
  const checkedSet = $derived(new Set(checked));
  const checkedPrograms = $derived(inCategory.filter((p) => checkedSet.has(p.id)));
  const checkedBytes = $derived(checkedPrograms.reduce((s, p) => s + (realSize(p) ?? 0), 0));
  const eligibleRows = $derived(rows.filter(checkable));
  const headState = $derived.by(() => {
    const n = eligibleRows.filter((p) => checkedSet.has(p.id)).length;
    return n === 0 ? "off" : n === eligibleRows.length ? "on" : "mix";
  });
  const busy = $derived(flow.phase !== "idle" || batchActive());

  function toggleCheck(e: MouseEvent, p: Program, i: number) {
    e.stopPropagation();
    const on = !checkedSet.has(p.id);
    if (e.shiftKey && anchor != null) {
      // Shift：从上次点的那一行到这一行，全部设成和这一行相同的状态
      const [a, b] = anchor < i ? [anchor, i] : [i, anchor];
      const ids = rows.slice(a, b + 1).filter(checkable).map((x) => x.id);
      checked = on ? [...new Set([...checked, ...ids])] : checked.filter((x) => !ids.includes(x));
    } else {
      checked = on ? [...checked, p.id] : checked.filter((x) => x !== p.id);
    }
    anchor = i;
  }
  function toggleAll() {
    const ids = eligibleRows.map((p) => p.id);
    checked = headState === "on" ? checked.filter((x) => !ids.includes(x)) : [...new Set([...checked, ...ids])];
  }
  function uninstallChecked() {
    if (busy || checked.length === 0) return;
    const ids = checkedPrograms.map((p) => p.id);
    checked = [];
    void startBatch(ids);
  }
  const unknownUsage = $derived(filter === "unused" ? rows.filter((p) => store.lastUsed[p.id] == null).length : 0);
  const rowsTotal = $derived(rows.reduce((s, p) => s + (realSize(p) ?? 0), 0));

  function sortBy(k: SortKey) {
    if (sortKey === k) sortAsc = !sortAsc;
    else {
      sortKey = k;
      // 数值和日期默认从大到小更有用
      sortAsc = k === "name" || k === "publisher";
    }
  }

  // 从空间页跳过来时，把选中的程序滚到可见处
  onMount(async () => {
    if (!ui.selectedId) return;
    await tick();
    const i = rows.findIndex((p) => p.id === ui.selectedId);
    if (i >= 0) scrollEl?.querySelector(`tr[data-i="${i}"]`)?.scrollIntoView({ block: "center" });
  });

  function move(delta: number) {
    if (rows.length === 0) return;
    const i = rows.findIndex((p) => p.id === ui.selectedId);
    const next = i < 0 ? 0 : Math.min(rows.length - 1, Math.max(0, i + delta));
    ui.selectedId = rows[next].id;
    scrollEl?.querySelector(`tr[data-i="${next}"]`)?.scrollIntoView({ block: "nearest" });
  }

  // 右键菜单：先选中这一行（右侧详情跟着变），再在鼠标处弹出
  let menu = $state<{ x: number; y: number; items: (MenuItem | "sep")[]; more?: boolean } | null>(null);
  let forceOpen = $state(false);
  function openMore(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: r.left,
      y: r.bottom + 4,
      more: true,
      items: [
        { label: "强制卸载…", title: "卸载不在列表里的程序：选它的 exe、快捷方式、文件夹或正在运行的它", run: () => (forceOpen = true) },
        {
          label: "追踪安装…",
          disabled: busy,
          title: busy ? "已经有一个卸载在进行" : "运行一个安装包并记下它放进系统的东西，以后卸载时一项不漏",
          run: () => (trace.open = true),
        },
        "sep",
        { label: "导出为表格 (CSV)", disabled: !!upd.exporting, title: "名称、版本、发布者、大小、安装位置等，保存到「文档」里的 UninstallPro 文件夹", run: () => void exportList("csv") },
        {
          label: "导出为 winget 清单",
          disabled: !upd.version || !!upd.exporting,
          title: upd.version ? "换电脑后用 winget import 一次装回来；winget 里没有的另附一份名单" : "系统里没有 winget",
          run: () => void exportList("winget"),
        },
      ],
    };
  }
  function openMenu(e: MouseEvent, p: Program) {
    e.preventDefault();
    ui.selectedId = p.id;
    const act = mainAction(p, (flow.phase !== "idle" && flow.programId !== p.id) || batchActive());
    const many = checkedSet.has(p.id) && checked.length > 1;
    menu = {
      x: e.clientX,
      y: e.clientY,
      items: [
        many
          ? { label: `卸载所选 ${checked.length} 个`, primary: true, disabled: busy, title: busy ? "已经有一个卸载在进行" : "", run: uninstallChecked }
          : { label: act.label, primary: true, disabled: act.disabled, title: act.title, run: () => void start(p, act.force) },
        "sep",
        { label: "打开安装位置", disabled: !p.installLocation, title: p.installLocation ? "" : "注册表没有记录安装位置", run: () => void revealInFolder(p.installLocation!).catch(() => {}) },
        { label: "复制名称", run: () => void navigator.clipboard?.writeText(p.name).catch(() => {}) },
      ],
    };
  }

  function onKey(e: KeyboardEvent) {
    if (menu || forceOpen || trace.open || upd.agreement) return; // 菜单和对话框自己处理按键
    const typing = document.activeElement instanceof HTMLInputElement;
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a" && !typing && canBatch) {
      e.preventDefault();
      checked = [...new Set([...checked, ...eligibleRows.map((p) => p.id)])];
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
      e.preventDefault();
      searchEl?.focus();
      searchEl?.select();
    } else if (e.key === "F5") {
      e.preventDefault();
      void refresh();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      move(e.key === "ArrowDown" ? 1 : -1);
    } else if (e.key === "Escape") {
      if (document.activeElement === searchEl && query) query = "";
      else if (checked.length > 0) checked = [];
      else ui.selectedId = null;
    }
  }
</script>

<svelte:window onkeydown={onKey} />

{#snippet th(k: SortKey, label: string, cls = "")}
  <th class={cls} class:on={sortKey === k}>
    <button onclick={() => sortBy(k)}>{label}{#if sortKey === k}<span class="dir">{sortAsc ? "↑" : "↓"}</span>{/if}</button>
  </th>
{/snippet}

<section class="main">
  <header class="head">
    <h1>{title}<span class="cnt">{store.loaded ? inCategory.length : ""}</span></h1>
    <span class="sp"></span>
    <button class="btn ghost" onclick={() => refresh()} disabled={store.loading} title="刷新 (F5)">刷新</button>
    {#if upd.version}
      <button class="btn ghost" onclick={checkNow} disabled={upd.checking} title="用 Windows 自带的 winget 查哪些程序有新版本（会联网）">
        {upd.checking ? "正在检查更新…" : "检查更新"}
      </button>
    {/if}
    <button class="btn ghost" aria-haspopup="menu" aria-expanded={!!menu && menu.more} onclick={openMore}>更多</button>
    <label class="search">
      <Icon name="search" />
      <input bind:this={searchEl} bind:value={query} placeholder="搜索名称、发布者、路径" spellcheck="false" />
      {#if !query}<kbd>Ctrl F</kbd>{/if}
    </label>
  </header>

  <div class="filters">
    <button class:on={filter === "all"} onclick={() => (filter = "all")}>全部</button>
    <button class:on={filter === "unused"} onclick={() => (filter = "unused")}>{UNUSED_DAYS} 天未使用</button>
    <button class:on={filter === "recent"} onclick={() => (filter = "recent")}>最近 {RECENT_DAYS} 天安装</button>
    <button class:on={filter === "big"} onclick={() => (filter = "big")}>大于 1 GB</button>
    <button class:on={filter === "service"} onclick={() => (filter = "service")}>含服务</button>
    <button class:on={filter === "startup"} onclick={() => (filter = "startup")}>开机自启</button>
    {#if hasUpdates}
      <button class:on={filter === "updates"} onclick={() => (filter = "updates")}>有更新<span class="badge num">{updCount}</span></button>
    {/if}
    <span class="meta">
      {#if store.loaded}
        {rows.length} 项{#if rowsTotal > 0} · 共占用 {formatSize(rowsTotal)}{/if}{#if store.scanning}<span class="busy"> · 正在计算占用</span>{/if}{#if unknownUsage > 0}，其中 {unknownUsage} 项没有使用记录{/if}
      {/if}
    </span>
  </div>

  {#if upd.notice}
    <div class="notice" class:bad={!upd.notice.ok} role="status">
      <div class="nt">
        <span>{upd.notice.text}</span>
        {#if upd.notice.path}<button class="lnk" onclick={() => void revealInFolder(upd.notice!.path!).catch(() => {})}>打开文件夹</button>{/if}
        <span class="sp"></span>
        <button class="lnk" aria-label="关闭提示" onclick={() => (upd.notice = null)}>关闭</button>
      </div>
      {#if upd.notice.detail?.length}<pre class="tail">{upd.notice.detail.join("\n")}</pre>{/if}
    </div>
  {:else if upd.exporting}
    <div class="notice" role="status"><div class="nt"><span class="busy">正在导出{upd.exporting === "winget" ? " winget 清单" : "表格"}…</span></div></div>
  {/if}

  {#if checked.length > 0}
    <div class="selbar" role="region" aria-label="已勾选的程序">
      <span>已选 <b class="num">{checked.length}</b> 个{checkedBytes > 0 ? ` · 共占用 ${formatSize(checkedBytes)}` : ""}</span>
      <span class="sp"></span>
      <button class="btn ghost" onclick={() => (checked = [])}>取消选择</button>
      <button class="btn p" disabled={busy} title={busy ? "已经有一个卸载在进行" : ""} onclick={uninstallChecked}>卸载所选</button>
    </div>
  {/if}

  <div class="content">
    <div class="scroll" bind:this={scrollEl}>
      {#if store.error}
        <div class="empty">
          <p>读取程序列表失败</p>
          <p class="mono">{store.error}</p>
          <button class="btn" onclick={() => refresh()}>重试</button>
        </div>
      {:else if !store.loaded}
        <div class="empty"><p class="faint">正在读取已安装的程序…</p></div>
      {:else if rows.length === 0 && otherUps.length === 0}
        <div class="empty"><p class="faint">{query ? "没有匹配的程序" : filter === "updates" ? "这一页没有可更新的程序" : "这里没有程序"}</p></div>
      {:else}
        <table>
          <thead>
            <tr>
              {#if canBatch}
                <th class="c-chk">
                  <button class="cb" class:on={headState === "on"} class:mix={headState === "mix"} disabled={eligibleRows.length === 0}
                    aria-label={headState === "on" ? "取消勾选当前列表" : "勾选当前列表里能卸载的程序"} title="勾选当前列表里能卸载的程序 (Ctrl A)" onclick={toggleAll}></button>
                </th>
              {/if}
              {@render th("name", "名称", "c-name")}
              {@render th("publisher", "发布者", "c-pub")}
              {@render th("version", "版本", "c-ver")}
              {@render th("size", "实际占用", "c-size r")}
              {@render th("lastUsed", "最近使用", "c-used")}
              {@render th("installDate", "安装日期", "c-date")}
            </tr>
          </thead>
          <tbody>
            {#each rows as p, i (p.id)}
              {@const used = store.lastUsed[p.id]}
              {@const size = realSize(p)}
              {@const ok = checkable(p)}
              <tr data-i={i} class:sel={p.id === ui.selectedId} class:chk={checkedSet.has(p.id)} onclick={() => (ui.selectedId = p.id === ui.selectedId ? null : p.id)} oncontextmenu={(e) => openMenu(e, p)}>
                {#if canBatch}
                  <td class="c-chk">
                    <button class="cb" class:on={checkedSet.has(p.id)} disabled={!ok} title={ok ? "" : uncheckableWhy(p)}
                      aria-label="勾选 {p.name}" onclick={(e) => toggleCheck(e, p, i)}></button>
                  </td>
                {/if}
                <td class="c-name">
                  <div class="pi">
                    <AppIcon name={p.name} src={store.icons[p.id]} />
                    <span class="nm" title={p.name}>{p.name}</span>
                    {#if p.arch === "x86"}<span class="tag">32 位</span>{/if}
                    {#if upd.checked && upgradeFor(p.id)}<span class="tag up" title="可以更新到 {upgradeFor(p.id)?.available}">可更新</span>{/if}
                    {#if store.suspects[p.id]?.flagged}<span class="tag watch" title="打开详情查看原因">值得留意</span>{/if}
                  </div>
                </td>
                <td class="c-pub dim ell" title={p.publisher ?? ""}>{p.publisher ?? "—"}</td>
                <td class="c-ver dim ell num" title={p.version ?? ""}>{p.version ?? "—"}</td>
                <td class="c-size r">
                  {#if size != null}
                    <span class:faint={size === 0}>{formatSize(size)}</span><span class="meter"><i style:width="{Math.max(1, (size / maxSize) * 100)}%"></i></span>
                  {:else if store.scanning}
                    <span class="faint">…</span><span class="meter"></span>
                  {:else}
                    <span class="faint">—</span><span class="meter"></span>
                  {/if}
                </td>
                <td class="c-used" class:dim={used != null && daysSince(used) < UNUSED_DAYS} class:faint={used == null || daysSince(used) >= UNUSED_DAYS}>
                  {used != null ? formatAgo(used) : "无记录"}
                </td>
                <td class="c-date dim num">{p.installDate ?? "—"}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
      {#if otherUps.length > 0 && !store.error}
        <div class="others">
          <h2>其他可更新<span class="cnt">{otherUps.length}</span></h2>
          <p class="faint">winget 能更新，但名称或版本和上面的程序列表对不上（常见于运行库），所以单独列出。</p>
          {#each otherUps as u (u.id)}
            {@const r = upd.results[u.id]}
            <div class="orow">
              <div class="oi">
                <div class="ell" title={u.name}>{u.name}</div>
                <div class="faint mono ell">{u.id} · {u.version} → {u.available}</div>
                {#if upd.running === u.id}
                  <div class="busy ell">{upd.lines.at(-1) ?? "正在启动 winget…"}</div>
                {:else if r && !r.ok}
                  <div class="bad ell" title={r.tail.join("\n")}>更新失败{r.code ? `（${r.code}）` : ""}：{r.tail.at(-1) ?? ""}</div>
                {/if}
              </div>
              <button class="btn" disabled={!!upd.running || upBusy} title={upTitle(u)} onclick={() => void upgrade(u)}>
                {upd.running === u.id ? "正在更新…" : "更新"}
              </button>
            </div>
          {/each}
        </div>
      {/if}
    </div>
    {#if selected}
      {#key selected.id}
        <Drawer
          p={selected}
          icon={store.icons[selected.id]}
          lastUsed={store.lastUsed[selected.id]}
          footprint={store.footprints[selected.id]}
          scanning={store.scanning}
        />
      {/key}
    {/if}
  </div>
</section>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} items={menu.items} onclose={() => (menu = null)} />
{/if}
{#if forceOpen}
  <ForceDialog onclose={() => (forceOpen = false)} />
{/if}
{#if trace.open}
  <TraceDialog onclose={() => (trace.open = false)} />
{/if}

<style>
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--white); }
  .head { height: 56px; display: flex; align-items: center; gap: 10px; padding: 0 20px; border-bottom: 1px solid var(--line); flex-shrink: 0; }
  .head h1 { font-size: 15px; font-weight: 600; }
  .cnt { color: var(--faint); font-weight: 400; margin-left: 8px; font-variant-numeric: tabular-nums; }
  .sp { flex: 1; }
  .btn.ghost { border-color: transparent; color: var(--dim); background: transparent; }
  .btn.ghost:hover:not(:disabled) { background: var(--hover); color: var(--text); }

  .search {
    width: 260px; height: 30px; border: 1px solid var(--line); border-radius: 5px; background: var(--bg);
    display: flex; align-items: center; gap: 8px; padding: 0 8px 0 10px; color: var(--faint); cursor: text;
  }
  .search:focus-within { border-color: var(--accent); }
  .search input { flex: 1; min-width: 0; border: 0; outline: 0; background: transparent; color: var(--text); font: inherit; }
  .search input::placeholder { color: var(--faint); }
  kbd {
    font: 11px Consolas, monospace; border: 1px solid var(--line); border-bottom-width: 2px;
    border-radius: 4px; padding: 0 4px; background: var(--white); color: var(--faint); white-space: nowrap;
  }

  .filters {
    display: flex; gap: 18px; padding: 0 20px; height: 38px; align-items: center; flex-shrink: 0;
    border-bottom: 1px solid var(--line); font-size: 12.5px; color: var(--dim);
  }
  .filters button {
    height: 38px; display: flex; align-items: center; border: 0; background: none; cursor: pointer;
    color: var(--dim); border-bottom: 2px solid transparent; padding: 0; font-size: 12.5px;
  }
  .filters button:hover { color: var(--text); }
  .filters button.on { color: var(--text); border-color: var(--text); }
  .filters button { white-space: nowrap; flex-shrink: 0; }
  .meta { margin-left: auto; color: var(--faint); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }

  .content { flex: 1; display: flex; min-height: 0; }
  .scroll { flex: 1; overflow: auto; min-width: 0; }

  table { width: 100%; border-collapse: collapse; table-layout: fixed; }
  th {
    position: sticky; top: 0; z-index: 1; background: var(--white); text-align: left;
    height: 34px; padding: 0 12px; border-bottom: 1px solid var(--line); white-space: nowrap;
  }
  th button {
    border: 0; background: none; padding: 0; cursor: pointer; font-size: 12px; color: var(--faint);
    display: inline-flex; gap: 4px; align-items: center;
  }
  th button:hover, th.on button { color: var(--dim); }
  th.r button { flex-direction: row-reverse; }
  .dir { font-size: 11px; }
  th.c-pub { width: 22%; }
  th.c-ver { width: 13%; }
  th.c-size { width: 150px; }
  .meter {
    display: inline-block; width: 48px; height: 3px; background: var(--track); border-radius: 2px;
    margin-left: 10px; vertical-align: middle; overflow: hidden;
  }
  .meter i { display: block; height: 100%; background: var(--meter); }
  .busy { color: var(--accent); }
  th.c-used { width: 92px; }
  th.c-date { width: 108px; }
  /* 空间不够（例如打开了详情）时，先藏版本和安装日期，再藏发布者 */
  .scroll { container-type: inline-size; }
  @container (max-width: 880px) {
    .c-ver, .c-date { display: none; }
  }
  @container (max-width: 580px) {
    .c-pub, .c-size { display: none; }
  }

  td { padding: 0 12px; height: 44px; border-bottom: 1px solid var(--line2); white-space: nowrap; }
  th:first-child, td:first-child { padding-left: 20px; }
  th.c-chk, td.c-chk { width: 44px; padding-right: 0; }
  td.c-chk + td, th.c-chk + th { padding-left: 4px; }
  tbody tr.chk td { background: var(--accent-soft); }

  .cb { width: 15px; height: 15px; padding: 0; border: 1px solid var(--cbline); border-radius: 3px; background: var(--white); display: grid; place-items: center; cursor: pointer; }
  .cb:disabled { opacity: .35; cursor: default; }
  .cb:hover:not(:disabled) { border-color: var(--accent); }
  .cb:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .cb.on, .cb.mix { background: var(--accent); border-color: var(--accent); }
  .cb.on::after { content: ""; width: 7px; height: 4px; border: 1.6px solid #fff; border-top: 0; border-right: 0; transform: rotate(-45deg) translate(1px, -1px); }
  .cb.mix::after { content: ""; width: 7px; height: 1.6px; background: #fff; }

  .selbar {
    display: flex; align-items: center; gap: 10px; height: 44px; padding: 0 20px; flex-shrink: 0;
    border-bottom: 1px solid var(--line); background: var(--accent-soft); font-size: 13px;
  }
  .selbar b { font-weight: 600; }
  th:last-child, td:last-child { padding-right: 20px; }
  .r { text-align: right; font-variant-numeric: tabular-nums; }
  .num { font-variant-numeric: tabular-nums; }
  .ell { overflow: hidden; text-overflow: ellipsis; }
  tbody tr { cursor: default; }
  tbody tr:hover td { background: var(--rowhover); }
  tbody tr.sel td { background: var(--accent-soft); }

  .pi { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .nm { overflow: hidden; text-overflow: ellipsis; }
  .tag { color: var(--faint); font-size: 11.5px; flex-shrink: 0; }
  .tag.watch { color: var(--dim); background: var(--line2); border-radius: 4px; padding: 1px 6px; font-size: 12px; }
  .tag.up { color: var(--accent); background: var(--accent-soft); border-radius: 4px; padding: 1px 6px; font-size: 12px; }
  .badge { margin-left: 6px; font-size: 12px; color: var(--accent); }

  .notice { flex-shrink: 0; padding: 8px 20px; border-bottom: 1px solid var(--line); background: var(--greensoft); font-size: 13px; }
  .notice.bad { background: var(--redsoft); }
  .notice .nt { display: flex; align-items: center; gap: 12px; min-height: 26px; }
  .notice .nt > span:first-child { min-width: 0; overflow-wrap: anywhere; }
  .lnk { border: 0; background: none; padding: 0; color: var(--accent); font: inherit; font-size: 13px; cursor: pointer; white-space: nowrap; }
  .lnk:hover { text-decoration: underline; }
  .lnk:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .tail { margin-top: 6px; max-height: 120px; overflow: auto; font: 12.5px Consolas, monospace; color: var(--dim); white-space: pre-wrap; word-break: break-word; user-select: text; }

  .others { padding: 20px; border-top: 1px solid var(--line); }
  .others h2 { font-size: 13.5px; font-weight: 600; }
  .others > p { font-size: 13px; margin: 4px 0 10px; }
  .orow { display: flex; align-items: center; gap: 12px; padding: 10px 0; border-bottom: 1px solid var(--line2); font-size: 13px; }
  .orow .oi { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .orow .mono { font: 12.5px Consolas, monospace; }
  .bad { color: var(--red); }

  .empty { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; padding: 40px; text-align: center; }
  .empty .mono { max-width: 520px; word-break: break-all; }
</style>
