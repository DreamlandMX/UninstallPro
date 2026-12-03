<script lang="ts">
  import { t } from "./i18n.svelte";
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
      const at = store.lastUsed[p.id];
      return at == null || daysSince(at) >= UNUSED_DAYS;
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
    if (upd.running && upd.running !== u.id) return t("已经有一个更新在进行", "Another update is in progress");
    if (upBusy) return t("卸载进行中，完成后再更新", "An uninstall is in progress; update once it finishes");
    return t(`用 winget 更新到 ${u.available}`, `Update to ${u.available} with winget`);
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
    return a.disabled ? a.title : t("没有找到它的卸载程序，请单独强制删除", "No uninstaller found; force remove it on its own");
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
        { label: t("强制卸载…", "Force uninstall…"), title: t("卸载不在列表里的程序：选它的 exe、快捷方式、文件夹或正在运行的它", "Uninstall a program that isn't in the list: pick its exe, shortcut, folder or running process"), run: () => (forceOpen = true) },
        {
          label: t("追踪安装…", "Trace an install…"),
          disabled: busy,
          title: busy ? t("已经有一个卸载在进行", "Another uninstall is in progress") : t("运行一个安装包并记下它放进系统的东西，以后卸载时一项不漏", "Run an installer and record everything it adds, so uninstalling it later misses nothing"),
          run: () => (trace.open = true),
        },
        "sep",
        { label: t("导出为表格 (CSV)", "Export as spreadsheet (CSV)"), disabled: !!upd.exporting, title: t("名称、版本、发布者、大小、安装位置等，保存到「文档」里的 UninstallPro 文件夹", "Name, version, publisher, size, install location and more, saved to the UninstallPro folder in Documents"), run: () => void exportList("csv") },
        {
          label: t("导出为 winget 清单", "Export as winget list"),
          disabled: !upd.version || !!upd.exporting,
          title: upd.version ? t("换电脑后用 winget import 一次装回来；winget 里没有的另附一份名单", "On a new PC, reinstall everything at once with winget import; programs winget doesn't have get a separate list") : t("系统里没有 winget", "winget isn't installed on this PC"),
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
          ? { label: t(`卸载所选 ${checked.length} 个`, `Uninstall ${checked.length} selected`), primary: true, disabled: busy, title: busy ? t("已经有一个卸载在进行", "Another uninstall is in progress") : "", run: uninstallChecked }
          : { label: act.label, primary: true, disabled: act.disabled, title: act.title, run: () => void start(p, act.force) },
        "sep",
        { label: t("打开安装位置", "Open install location"), disabled: !p.installLocation, title: p.installLocation ? "" : t("注册表没有记录安装位置", "The registry has no install location for it"), run: () => void revealInFolder(p.installLocation!).catch(() => {}) },
        { label: t("复制名称", "Copy name"), run: () => void navigator.clipboard?.writeText(p.name).catch(() => {}) },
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
    <button class="btn ghost" onclick={() => refresh()} disabled={store.loading} title={t("刷新 (F5)", "Refresh (F5)")}>{t("刷新", "Refresh")}</button>
    {#if upd.version}
      <button class="btn ghost" onclick={checkNow} disabled={upd.checking} title={t("用 Windows 自带的 winget 查哪些程序有新版本（会联网）", "Use winget, which comes with Windows, to see which programs have new versions (goes online)")}>
        {upd.checking ? t("正在检查更新…", "Checking for updates…") : t("检查更新", "Check for updates")}
      </button>
    {/if}
    <button class="btn ghost" aria-haspopup="menu" aria-expanded={!!menu && menu.more} onclick={openMore}>{t("更多", "More")}</button>
    <label class="search">
      <Icon name="search" />
      <input bind:this={searchEl} bind:value={query} placeholder={t("搜索名称、发布者、路径", "Search name, publisher, path")} spellcheck="false" />
      {#if !query}<kbd>Ctrl F</kbd>{/if}
    </label>
  </header>

  <div class="filters">
    <button class:on={filter === "all"} onclick={() => (filter = "all")}>{t("全部", "All")}</button>
    <button class:on={filter === "unused"} onclick={() => (filter = "unused")}>{t(`${UNUSED_DAYS} 天未使用`, `Unused ${UNUSED_DAYS} days`)}</button>
    <button class:on={filter === "recent"} onclick={() => (filter = "recent")}>{t(`最近 ${RECENT_DAYS} 天安装`, `Installed in last ${RECENT_DAYS} days`)}</button>
    <button class:on={filter === "big"} onclick={() => (filter = "big")}>{t("大于 1 GB", "Over 1 GB")}</button>
    <button class:on={filter === "service"} onclick={() => (filter = "service")}>{t("含服务", "Has services")}</button>
    <button class:on={filter === "startup"} onclick={() => (filter = "startup")}>{t("开机自启", "Runs at startup")}</button>
    {#if hasUpdates}
      <button class:on={filter === "updates"} onclick={() => (filter = "updates")}>{t("有更新", "Updates")}<span class="badge num">{updCount}</span></button>
    {/if}
    <span class="meta">
      {#if store.loaded}
        {t(`${rows.length} 项`, `${rows.length} ${rows.length === 1 ? "item" : "items"}`)}{#if rowsTotal > 0}{t(" · 共占用 ", " · using ")}{formatSize(rowsTotal)}{/if}{#if store.scanning}<span class="busy">{t(" · 正在计算占用", " · measuring disk usage")}</span>{/if}{#if unknownUsage > 0}{t(`，其中 ${unknownUsage} 项没有使用记录`, `; ${unknownUsage} with no usage record`)}{/if}
      {/if}
    </span>
  </div>

  {#if upd.notice}
    <div class="notice" class:bad={!upd.notice.ok} role="status">
      <div class="nt">
        <span>{upd.notice.text}</span>
        {#if upd.notice.path}<button class="lnk" onclick={() => void revealInFolder(upd.notice!.path!).catch(() => {})}>{t("打开文件夹", "Open folder")}</button>{/if}
        <span class="sp"></span>
        <button class="lnk" aria-label={t("关闭提示", "Dismiss")} onclick={() => (upd.notice = null)}>{t("关闭", "Close")}</button>
      </div>
      {#if upd.notice.detail?.length}<pre class="tail">{upd.notice.detail.join("\n")}</pre>{/if}
    </div>
  {:else if upd.exporting}
    <div class="notice" role="status"><div class="nt"><span class="busy">{upd.exporting === "winget" ? t("正在导出 winget 清单…", "Exporting winget list…") : t("正在导出表格…", "Exporting spreadsheet…")}</span></div></div>
  {/if}

  {#if checked.length > 0}
    <div class="selbar" role="region" aria-label={t("已勾选的程序", "Selected programs")}>
      <span>{t("已选 ", "")}<b class="num">{checked.length}</b>{t(" 个", " selected")}{checkedBytes > 0 ? t(` · 共占用 ${formatSize(checkedBytes)}`, ` · using ${formatSize(checkedBytes)}`) : ""}</span>
      <span class="sp"></span>
      <button class="btn ghost" onclick={() => (checked = [])}>{t("取消选择", "Clear selection")}</button>
      <button class="btn p" disabled={busy} title={busy ? t("已经有一个卸载在进行", "Another uninstall is in progress") : ""} onclick={uninstallChecked}>{t("卸载所选", "Uninstall selected")}</button>
    </div>
  {/if}

  <div class="content">
    <div class="scroll" bind:this={scrollEl}>
      {#if store.error}
        <div class="empty">
          <p>{t("读取程序列表失败", "Couldn't read the program list")}</p>
          <p class="mono">{store.error}</p>
          <button class="btn" onclick={() => refresh()}>{t("重试", "Retry")}</button>
        </div>
      {:else if !store.loaded}
        <div class="empty"><p class="faint">{t("正在读取已安装的程序…", "Reading installed programs…")}</p></div>
      {:else if rows.length === 0 && otherUps.length === 0}
        <div class="empty"><p class="faint">{query ? t("没有匹配的程序", "No matching programs") : filter === "updates" ? t("这一页没有可更新的程序", "Nothing here has updates") : t("这里没有程序", "No programs here")}</p></div>
      {:else}
        <table>
          <thead>
            <tr>
              {#if canBatch}
                <th class="c-chk">
                  <button class="cb" class:on={headState === "on"} class:mix={headState === "mix"} disabled={eligibleRows.length === 0}
                    aria-label={headState === "on" ? t("取消勾选当前列表", "Clear selection in this list") : t("勾选当前列表里能卸载的程序", "Select uninstallable programs in this list")} title={t("勾选当前列表里能卸载的程序 (Ctrl A)", "Select uninstallable programs in this list (Ctrl A)")} onclick={toggleAll}></button>
                </th>
              {/if}
              {@render th("name", t("名称", "Name"), "c-name")}
              {@render th("publisher", t("发布者", "Publisher"), "c-pub")}
              {@render th("version", t("版本", "Version"), "c-ver")}
              {@render th("size", t("实际占用", "Disk usage"), "c-size r")}
              {@render th("lastUsed", t("最近使用", "Last used"), "c-used")}
              {@render th("installDate", t("安装日期", "Installed"), "c-date")}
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
                      aria-label={t(`勾选 ${p.name}`, `Select ${p.name}`)} onclick={(e) => toggleCheck(e, p, i)}></button>
                  </td>
                {/if}
                <td class="c-name">
                  <div class="pi">
                    <AppIcon name={p.name} src={store.icons[p.id]} />
                    <span class="nm" title={p.name}>{p.name}</span>
                    {#if p.arch === "x86"}<span class="tag">{t("32 位", "32-bit")}</span>{/if}
                    {#if upd.checked && upgradeFor(p.id)}<span class="tag up" title={t(`可以更新到 ${upgradeFor(p.id)?.available}`, `Can update to ${upgradeFor(p.id)?.available}`)}>{t("可更新", "Update")}</span>{/if}
                    {#if store.suspects[p.id]?.flagged}<span class="tag watch" title={t("打开详情查看原因", "Open details to see why")}>{t("值得留意", "Worth a look")}</span>{/if}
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
                  {used != null ? formatAgo(used) : t("无记录", "No record")}
                </td>
                <td class="c-date dim num">{p.installDate ?? "—"}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
      {#if otherUps.length > 0 && !store.error}
        <div class="others">
          <h2>{t("其他可更新", "Other updates")}<span class="cnt">{otherUps.length}</span></h2>
          <p class="faint">{t("winget 能更新，但名称或版本和上面的程序列表对不上（常见于运行库），所以单独列出。", "winget can update these, but their names or versions don't match the program list above (common with runtimes), so they're listed separately.")}</p>
          {#each otherUps as u (u.id)}
            {@const r = upd.results[u.id]}
            <div class="orow">
              <div class="oi">
                <div class="ell" title={u.name}>{u.name}</div>
                <div class="faint mono ell">{u.id} · {u.version} → {u.available}</div>
                {#if upd.running === u.id}
                  <div class="busy ell">{upd.lines.at(-1) ?? t("正在启动 winget…", "Starting winget…")}</div>
                {:else if r && !r.ok}
                  <div class="bad ell" title={r.tail.join("\n")}>{t(`更新失败${r.code ? `（${r.code}）` : ""}：`, `Update failed${r.code ? ` (${r.code})` : ""}: `)}{r.tail.at(-1) ?? ""}</div>
                {/if}
              </div>
              <button class="btn" disabled={!!upd.running || upBusy} title={upTitle(u)} onclick={() => void upgrade(u)}>
                {upd.running === u.id ? t("正在更新…", "Updating…") : t("更新", "Update")}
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
