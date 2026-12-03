<script lang="ts">
  import { t } from "./i18n.svelte";
  // 垃圾清理：选分类 → 扫描（只读）→ 按类看明细、勾选 → 清理
  import type { JunkCategory, JunkItem } from "./api";
  import DeleteModePicker from "./DeleteModePicker.svelte";
  import Rec from "./Rec.svelte";
  import AppIcon from "./AppIcon.svelte";
  import Icon, { type IconName } from "./Icon.svelte";
  import { formatSize } from "./format";
  import { ui } from "./flow.svelte";
  import { store } from "./inventory.svelte";
  import { prefs } from "./prefs.svelte";
  import { clean, done, junk, scan } from "./junkscan.svelte";

  const CATS = $derived<{ id: JunkCategory; title: string; note: string; rec: "ok" | "mid" }[]>([
    {
      id: "system", title: t("系统垃圾", "System junk"), rec: "ok",
      note: t(
        "临时文件、Windows 更新下载过的安装包、错误报告、蓝屏转储、缩略图缓存。都是 Windows 和软件用完没删的东西，临时文件只删 24 小时以前的。",
        "Temporary files, installers downloaded by Windows Update, error reports, crash dumps and the thumbnail cache. Windows and other software left them behind; only temporary files older than 24 hours are deleted.",
      ),
    },
    {
      id: "software", title: t("常用软件垃圾", "Software junk"), rec: "ok",
      note: t(
        "浏览器和各个软件的缓存（网页图片、显卡着色器、更新包等）。删掉后软件会按需重新生成，不会丢设置、聊天记录和文档；正在运行的软件默认不勾。",
        "Caches from browsers and other software (web images, shader caches, update packages and so on). Software rebuilds them as needed, and no settings, chat history or documents are lost. Software that's running isn't selected by default.",
      ),
    },
    {
      id: "registry", title: t("注册表垃圾", "Registry junk"), rec: "ok",
      note: t(
        "已卸载软件留下的设置、「设置 → 应用」里的失效条目、失效的右键菜单和文件关联。和「注册表」页同一套判断，删除前自动备份。",
        "Settings left by uninstalled software, dead entries in Settings → Apps, and broken context-menu items and file associations. Same rules as the Registry page; backed up before removal.",
      ),
    },
    {
      id: "shortcut", title: t("失效的快捷方式", "Broken shortcuts"), rec: "ok",
      note: t(
        "桌面和开始菜单里，指向的程序和所在文件夹都已经被删掉、点了打不开的快捷方式。指向 U 盘、网络盘的不算。",
        "Desktop and Start menu shortcuts whose program and folder are both gone, so they no longer open. Shortcuts to USB or network drives don't count.",
      ),
    },
    {
      id: "traces", title: t("使用痕迹", "Activity history"), rec: "mid",
      note: t(
        "最近打开的文件、任务栏跳转列表、「运行」框和资源管理器地址栏的历史。不占多少空间，删了只是清除记录（不会删到文件本身），默认不勾。",
        "Recent files, taskbar jump lists, and Run box and File Explorer address bar history. It takes little space; deleting it only clears the records (the files themselves stay). Not selected by default.",
      ),
    },
  ]);

  /** 分类默认展开；小项默认收起 */
  let closed = $state<Record<string, boolean>>({});
  let openSub = $state<Record<string, boolean>>({});

  type Sub = { key: string; name: string; items: JunkItem[]; programId: string | null };
  /** 不是某个程序的行，用分类的线条图标 */
  const CAT_ICON: Record<JunkCategory, IconName> = { system: "trash", software: "grid", registry: "reg", shortcut: "ghost", traces: "history" };
  /** 分类下的一行：软件缓存按程序合并（一个程序可能有好几个缓存文件夹），其余一项一行 */
  function subsOf(c: JunkCategory, items: JunkItem[]): Sub[] {
    if (c !== "software") return items.map((x) => ({ key: `${c}:${x.id}`, name: x.label, items: [x], programId: null }));
    const m = new Map<string, JunkItem[]>();
    for (const x of items) {
      const k = x.programId ?? x.label;
      m.set(k, [...(m.get(k) ?? []), x]);
    }
    return [...m.values()]
      .map((xs) => ({ key: `${c}:${xs[0].programId ?? xs[0].label}`, name: xs[0].label.replace(/ 的缓存$| cache$/i, ""), items: xs, programId: xs[0].programId }))
      .sort((a, b) => sum(b.items) - sum(a.items));
  }
  function subState(xs: JunkItem[]): "on" | "mix" | "off" {
    const n = xs.filter((x) => sel.has(x.id)).length;
    return n === 0 ? "off" : n === xs.length ? "on" : "mix";
  }
  function toggleSub(xs: JunkItem[]) {
    if (busy) return;
    const ids = xs.map((x) => x.id);
    if (subState(xs) === "on") junk.selected = junk.selected.filter((i) => !ids.includes(i));
    else {
      junk.selected = [...new Set([...junk.selected, ...ids])];
      junk.cats[xs[0].category] = true;
    }
  }
  /** 默认全勾的标「推荐清理」，有默认不勾的（程序正在运行等）标「看情况」 */
  const subRec = (xs: JunkItem[]): "ok" | "mid" => (xs.every((x) => x.checked) ? "ok" : "mid");
  function subHint(xs: JunkItem[]): string {
    const off = xs.find((x) => !x.checked);
    if (off && off.category === "software") return off.reason;
    if (xs.length > 1) return t(`${xs.length} 个缓存文件夹`, `${xs.length} cache folders`);
    const x = xs[0];
    if (x.category === "software") return x.target;
    return x.reason;
  }

  const sel = $derived(new Set(junk.selected));
  const busy = $derived(junk.scanning || junk.cleaning);
  const scanned = $derived(junk.scannedAt !== null);
  /** 软件缓存来自程序列表页算好的占用，没算完时先等一等 */
  const waitFootprints = $derived(junk.cats.software && (!store.loaded || store.scanning));

  const byCat = $derived(
    Object.fromEntries(CATS.map((c) => [c.id, junk.items.filter((x) => x.category === c.id)])) as Record<JunkCategory, JunkItem[]>,
  );
  const sum = (xs: JunkItem[]) => xs.reduce((a, x) => a + (x.bytes ?? 0), 0);
  const count = (xs: JunkItem[]) => xs.reduce((a, x) => a + x.count, 0);
  const selItems = $derived(junk.items.filter((x) => junk.cats[x.category] && sel.has(x.id)));
  const selBytes = $derived(sum(selItems));

  function catState(c: JunkCategory): "on" | "mix" | "off" {
    if (!junk.cats[c]) return "off";
    const items = byCat[c];
    if (!scanned || items.length === 0) return "on";
    const n = items.filter((x) => sel.has(x.id)).length;
    return n === 0 ? "off" : n === items.length ? "on" : "mix";
  }
  function toggleCat(c: JunkCategory) {
    if (busy) return;
    const ids = byCat[c].map((x) => x.id);
    if (catState(c) === "on") {
      junk.cats[c] = false;
      junk.selected = junk.selected.filter((i) => !ids.includes(i));
    } else {
      junk.cats[c] = true;
      junk.selected = [...new Set([...junk.selected, ...ids])];
    }
  }
  function toggle(x: JunkItem) {
    if (busy) return;
    if (sel.has(x.id)) junk.selected = junk.selected.filter((i) => i !== x.id);
    else {
      junk.selected = [...junk.selected, x.id];
      junk.cats[x.category] = true;
    }
  }

  function sizeOf(xs: JunkItem[]): string {
    const b = sum(xs);
    const n = count(xs);
    if (b > 0) return formatSize(b);
    return n > 0 ? t(`${n} 项`, n === 1 ? "1 item" : `${n} items`) : "";
  }
  function itemSize(x: JunkItem): string {
    if (x.bytes != null && x.bytes > 0) return formatSize(x.bytes);
    return t(`${x.count} 项`, x.count === 1 ? "1 item" : `${x.count} items`);
  }

  const report = $derived.by(() => {
    const items = junk.journal?.items ?? [];
    const ok = items.filter((e) => e.status === "done");
    return {
      done: ok,
      bytes: ok.reduce((a, e) => a + (e.bytes ?? 0), 0),
      purged: ok.some((e) => e.purged),
      problems: items.filter((e) => e.status !== "done"),
    };
  });
  const inUse = $derived(report.problems.filter((e) => e.status === "skipped" && /正在使用|in use/i.test(e.detail ?? "")).length);
</script>

<section class="main">
  <header class="head">
    <h1>{t("垃圾清理", "Junk cleanup")}</h1>
    {#if scanned && !junk.journal}
      <span class="cnt">{t("共找到 ", "Found ")}{formatSize(sum(junk.items.filter((x) => junk.cats[x.category])))}</span>
    {/if}
    <span class="sp"></span>
    {#if scanned && !junk.journal}
      <button class="btn" disabled={busy || waitFootprints} onclick={scan}>{junk.scanning ? t("正在扫描…", "Scanning…") : t("重新扫描", "Scan again")}</button>
    {/if}
  </header>

  {#if junk.journal}
    <div class="body">
      <div class="summary">
        <h2>{t(`已清理 ${report.done.length} 项${report.bytes > 0 ? `，腾出 ${formatSize(report.bytes)}` : ""}`, `Cleaned ${report.done.length} ${report.done.length === 1 ? "item" : "items"}${report.bytes > 0 ? `, freed ${formatSize(report.bytes)}` : ""}`)}</h2>
        <p>
          {report.purged
            ? t("文件已永久删除。注册表删除前已备份，可以在「卸载历史」里的「垃圾清理」还原。", "Files were deleted permanently. Registry entries were backed up first; restore them under Junk cleanup in the uninstall history.")
            : t("文件在回收站里，注册表已备份，可以在「卸载历史」里的「垃圾清理」一键还原。清空回收站后才会真正腾出空间。", "Files are in the Recycle Bin and registry entries are backed up; restore them in one click under Junk cleanup in the uninstall history. Space is only freed once the Recycle Bin is emptied.")}
          {#if inUse > 0}{t(`有 ${inUse} 项正在被使用，跳过了，这很正常。`, ` ${inUse} in use and skipped; that's normal.`)}{/if}
        </p>
      </div>
      {#if report.problems.length > 0}
        <div class="group">
          <div class="gh plain">{t("没有清理的项", "Not cleaned")}<span class="r">{t(`${report.problems.length} 项`, `${report.problems.length}`)}</span></div>
          {#each report.problems as e}
            <div class="row">
              <span class="st">{e.status === "failed" ? t("失败", "Failed") : t("跳过", "Skipped")}</span>
              <span class="mono" title={e.target}>{e.value ? `${e.target}\\${e.value}` : e.target}</span>
              <span class="why" title={e.detail ?? ""}>{e.detail ?? ""}</span>
            </div>
          {/each}
        </div>
      {/if}
    </div>
    <div class="bottom">
      <span class="sp"></span>
      <button class="btn" onclick={() => { done(); ui.view = "history"; }}>{t("查看卸载历史", "View uninstall history")}</button>
      <button class="btn p" onclick={done}>{t("完成", "Done")}</button>
    </div>
  {:else}
    <div class="body">
      <div class="summary">
        <p>
          {#if scanned}
            {t("默认只勾选了能放心删的项。点每一行左边的小箭头，可以看到具体会删掉哪些文件夹、文件或注册表项；不想删的取消勾选即可。", "Only items that are safe to delete are selected. Click the arrow on a row to see exactly which folders, files or registry entries will go; clear anything you want to keep.")}
          {:else}
            {t("勾选要清理的分类，然后点「开始扫描」。扫描只是查找，不会删除任何东西；扫完会列出每一项，由你确认后再清理。", "Pick the categories to clean, then click Start scan. Scanning only looks and deletes nothing; afterwards every item is listed for you to confirm before cleaning.")}
          {/if}
        </p>
        {#if junk.error}<p class="err">{junk.error}</p>{/if}
      </div>

      <div class="cats">
        {#each CATS as c (c.id)}
          {@const st = catState(c.id)}
          {@const items = byCat[c.id]}
          {@const expandable = scanned && items.length > 0}
          {@const isOpen = expandable && !closed[c.id]}
          {@const picked = items.filter((x) => sel.has(x.id))}
          <div class="cat" class:off={!junk.cats[c.id]}>
            <div class="ch">
              <button class="cb" class:on={st === "on"} class:mix={st === "mix"} disabled={busy} aria-label={t(`选择 ${c.title}`, `Select ${c.title}`)} onclick={() => toggleCat(c.id)}></button>
              <button class="ct" disabled={!expandable} onclick={() => (closed[c.id] = !closed[c.id])}>
                <span class="tw">{expandable ? (isOpen ? "⌄" : "›") : ""}</span>
                <span class="title">{c.title}</span>
                <Rec level={c.rec} />
              </button>
              <span class="r">
                {#if junk.scanning && junk.cats[c.id]}
                  <span class="faint">{t("扫描中…", "Scanning…")}</span>
                {:else if scanned}
                  {#if items.length === 0}<span class="faint">{t("没有发现", "Nothing found")}</span>{:else}<span class="num">{t("共 ", "Total ")}{sizeOf(items)}{#if junk.cats[c.id]}{t("，已选 ", ", selected ")}{sizeOf(picked) || "0"}{/if}</span>{/if}
                {/if}
              </span>
            </div>
            <div class="cn">{c.note}</div>
            {#if isOpen}
              <div class="items">
                {#each subsOf(c.id, items) as g (g.key)}
                  {@const so = !!openSub[g.key]}
                  <div class="row sub">
                    <button class="cb" class:on={subState(g.items) === "on"} class:mix={subState(g.items) === "mix"} disabled={busy} aria-label={t(`选择 ${g.name}`, `Select ${g.name}`)} onclick={() => toggleSub(g.items)}></button>
                    <button class="st2" onclick={() => (openSub[g.key] = !so)} title={t("点开看具体删哪些", "Show exactly what gets deleted")}>
                      <span class="tw">{so ? "⌄" : "›"}</span>
                      {#if c.id === "software"}
                        <AppIcon name={g.name} src={g.programId ? store.icons[g.programId] : undefined} size={18} />
                      {:else}
                        <span class="gi"><Icon name={CAT_ICON[c.id]} /></span>
                      {/if}
                      <span class="lbl">{g.name}</span>
                      <Rec level={subRec(g.items)} />
                      <span class="hint">{subHint(g.items)}</span>
                    </button>
                    <span class="r num">{sizeOf(g.items)}</span>
                  </div>
                  {#if so}
                    <div class="det">
                      {#if g.items.length > 1}
                        {#each g.items as x (x.id)}
                          <div class="drow">
                            <button class="cb" class:on={sel.has(x.id)} disabled={busy} aria-label={t("选择", "Select")} onclick={() => toggle(x)}></button>
                            <span class="mono" title={x.target}>{x.target}</span>
                            <span class="r num">{itemSize(x)}</span>
                          </div>
                        {/each}
                      {:else}
                        {@const x = g.items[0]}
                        {#if x.details.length > 0}
                          {#each x.details as d}
                            <div class="drow">
                              <span class="mono" title={d.path}>{d.path}</span>
                              <span class="note" title={d.note}>{d.note}</span>
                              <span class="r num">{d.bytes != null ? formatSize(d.bytes) : ""}</span>
                            </div>
                          {/each}
                          {#if x.more > 0}<div class="drow faint">{t(`还有 ${x.more} 项没列出来${x.target ? `（都在 ${x.target} 里）` : ""}`, `${x.more} more not listed${x.target ? ` (all in ${x.target})` : ""}`)}</div>{/if}
                        {:else}
                          <div class="drow">
                            <span class="mono" title={x.target}>{x.target || x.label}</span>
                            <span class="r num">{itemSize(x)}</span>
                          </div>
                          {#if x.category !== "software"}<div class="drow faint">{x.reason}</div>{/if}
                        {/if}
                      {/if}
                    </div>
                  {/if}
                {/each}
              </div>
            {/if}
          </div>
        {/each}
      </div>
    </div>

    <div class="bottom">
      {#if !scanned}
        {#if waitFootprints}<span class="dim">{t("正在计算各个程序的占用，算完才能找到软件缓存…", "Measuring each program's disk usage; software caches can be found once that's done…")}</span>{/if}
        <span class="sp"></span>
        <button class="btn p big" disabled={busy || waitFootprints || !Object.values(junk.cats).some(Boolean)} onclick={scan}>
          {junk.scanning ? t("正在扫描…", "Scanning…") : t("开始扫描", "Start scan")}
        </button>
      {:else}
        <span class="dim">
          {t(`已选 ${selItems.length} 项`, `${selItems.length} selected`)}{selBytes > 0 ? ` · ${formatSize(selBytes)}` : ""}{#if prefs.deleteMode === "recycle"}{t(" · 移到回收站不会马上腾出空间", " · Moving to the Recycle Bin doesn't free space right away")}{/if}
        </span>
        <span class="sp"></span>
        <DeleteModePicker disabled={busy} />
        <button class="btn p" disabled={busy || selItems.length === 0} onclick={() => clean(prefs.deleteMode)}>
          {junk.cleaning ? t("正在清理…", "Cleaning…") : t("清理所选", "Clean selected")}
        </button>
      {/if}
    </div>
  {/if}
</section>

<style>
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--white); }
  .head { height: 56px; display: flex; align-items: center; gap: 10px; padding: 0 20px; border-bottom: 1px solid var(--line); flex-shrink: 0; }
  .head h1 { font-size: 15px; font-weight: 600; white-space: nowrap; }
  .cnt { color: var(--faint); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .sp { flex: 1; }
  .body { flex: 1; overflow: auto; padding-bottom: 20px; }
  .err { color: var(--red); font-size: 12.5px; margin-top: 6px; }
  .summary { padding: 18px 20px 6px; }
  .summary h2 { font-size: 15px; font-weight: 600; }
  .summary p { color: var(--dim); font-size: 12.5px; margin-top: 2px; line-height: 1.6; }

  .cats { padding: 6px 20px 0; display: flex; flex-direction: column; gap: 10px; }
  .cat { border: 1px solid var(--line); border-radius: 8px; padding: 12px 14px; }
  .cat.off .title, .cat.off .cn { color: var(--faint); }
  .ch { display: flex; align-items: center; gap: 10px; }
  .ct {
    flex: 1; min-width: 0; display: flex; align-items: center; gap: 8px; border: 0; background: none; padding: 0;
    font: inherit; color: var(--text); text-align: left; cursor: pointer;
  }
  .ct:disabled { cursor: default; }
  .title { font-size: 13.5px; font-weight: 600; }
  .tw { width: 10px; color: var(--faint); text-align: center; flex-shrink: 0; }
  .ch .r { font-size: 12.5px; color: var(--dim); white-space: nowrap; }
  .cn { color: var(--dim); font-size: 12px; line-height: 1.6; margin: 4px 0 0 43px; }
  .items { margin: 8px 0 0 25px; border-top: 1px solid var(--line2); }
  .row.sub { height: 38px; }
  .st2 {
    flex: 1; min-width: 0; display: flex; align-items: center; gap: 8px; border: 0; background: none; padding: 0;
    font: inherit; color: var(--text); text-align: left; cursor: pointer; height: 100%;
  }
  .st2 .lbl { width: auto; max-width: 260px; }
  .gi { width: 18px; height: 18px; display: grid; place-items: center; color: var(--faint); flex-shrink: 0; }
  .hint { flex: 1; min-width: 0; color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .det { margin: 0 0 6px 43px; padding: 4px 0; border-bottom: 1px solid var(--line2); }
  .drow { display: flex; align-items: center; gap: 10px; min-height: 26px; font-size: 12px; }
  .drow .mono { flex: 1; min-width: 0; color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; user-select: text; }
  .drow .note { max-width: 320px; flex-shrink: 1; color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .drow .r { width: 76px; flex-shrink: 0; text-align: right; color: var(--dim); }
  .faint { color: var(--faint); }

  .group { padding: 0 20px; }
  .gh { display: flex; align-items: center; gap: 10px; height: 40px; margin-top: 10px; font-weight: 600; font-size: 12.5px; border-bottom: 1px solid var(--line); }
  .gh .r { margin-left: auto; font-weight: 400; color: var(--dim); }
  .row { display: flex; align-items: center; gap: 12px; height: 36px; border-bottom: 1px solid var(--line2); font-size: 12.5px; }
  .row:last-child { border-bottom: 0; }
  .row .lbl { width: 190px; flex-shrink: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row .mono { flex: 1; min-width: 0; color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; user-select: text; }
  .row .why { width: 260px; flex-shrink: 0; color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row .r { width: 76px; flex-shrink: 0; text-align: right; }
  .st { width: 40px; color: var(--dim); flex-shrink: 0; }
  .num { font-variant-numeric: tabular-nums; }

  .cb { width: 15px; height: 15px; padding: 0; border: 1px solid var(--cbline); border-radius: 3px; background: var(--white); flex-shrink: 0; display: grid; place-items: center; cursor: pointer; }
  .cb:disabled { opacity: .4; cursor: default; }
  .cb.on, .cb.mix { background: var(--accent); border-color: var(--accent); }
  .cb.on::after { content: ""; width: 7px; height: 4px; border: 1.6px solid #fff; border-top: 0; border-right: 0; transform: rotate(-45deg) translate(1px, -1px); }
  .cb.mix::after { content: ""; width: 7px; height: 1.6px; background: #fff; }

  .bottom { display: flex; align-items: center; gap: 10px; padding: 12px 20px; border-top: 1px solid var(--line); background: var(--white); font-size: 12.5px; flex-shrink: 0; }
  .btn.big { height: 34px; padding: 0 22px; font-size: 13px; }
</style>
