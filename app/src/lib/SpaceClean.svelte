<script lang="ts">
  import { t } from "./i18n.svelte";
  import type { Confidence, SpaceItem } from "./api";
  import DeleteModePicker from "./DeleteModePicker.svelte";
  import Rec from "./Rec.svelte";
  import { formatSize } from "./format";
  import { ui } from "./flow.svelte";
  import { store } from "./inventory.svelte";
  import { prefs } from "./prefs.svelte";
  import { clean, done, loadItems, needsLoad, space } from "./spacescan.svelte";

  // 占用算完后才算清理列表（后端要用算好的占用）
  $effect(() => {
    if (needsLoad()) void loadItems();
  });

  const sum = (xs: { bytes: number | null }[]) => xs.reduce((a, x) => a + (x.bytes ?? 0), 0);
  const fresh = $derived(space.loadedRun === store.footprintRun && !space.loading);
  const caches = $derived(space.items.filter((x) => x.group === "cache"));
  const orphans = $derived(space.items.filter((x) => x.group === "orphan"));
  const done_ = $derived(Object.keys(store.footprints).length);

  // ---------- 清理列表 ----------

  const SUB = $derived<{ c: Confidence; title: string; rec: "ok" | "mid" | "no"; note: string }[]>([
    {
      c: "high", title: t("确定属于已卸载的软件", "Definitely from uninstalled software"), rec: "ok",
      note: t(
        "这些文件夹的主人已经卸载了（卸载历史里有记录，或者名字和已卸载软件对得上），留着只占地方。",
        "The software these folders belonged to is gone (it's in the uninstall history, or the names match uninstalled software). They only take up space.",
      ),
    },
    {
      c: "medium", title: t("没有程序认领，30 天以上没有改动", "Unclaimed, unchanged for 30+ days"), rec: "mid",
      note: t(
        "没有已安装的程序认领它，也很久没动过，多半是卸载残留；但也可能是免安装的绿色软件的数据。认得出来再勾。",
        "No installed program claims them and they haven't changed in a long time, so they're most likely leftovers, but they could be data from portable software. Only select what you recognize.",
      ),
    },
    {
      c: "low", title: t("没有程序认领，最近还在被使用", "Unclaimed, but used recently"), rec: "no",
      note: t(
        "最近还有改动，说明可能有东西在用它（比如绿色软件、开发工具）。不确定就别勾。",
        "Recent changes mean something may still use them (portable software, developer tools). Leave them unless you're sure.",
      ),
    },
  ]);
  const groups = $derived([
    {
      id: "cache", title: t("可清理的缓存", "Caches you can clean"), rec: "ok" as const, items: caches,
      note: t(
        "浏览器和各个软件为了加快速度临时存的文件（网页图片、显卡着色器缓存、更新安装包等）。只删缓存文件夹里面的东西，文件夹本身留着；程序下次用到时会自己重新生成，不会丢失设置、聊天记录或文档。正在运行的程序默认不勾。",
        "Temporary files that browsers and other software keep to run faster (web images, shader caches, update installers and so on). Only the contents of each cache folder are deleted; the folder stays. Programs rebuild them when needed, and no settings, chat history or documents are lost. Programs that are running aren't selected by default.",
      ),
    },
    ...SUB.map((s) => ({
      id: `orphan-${s.c}`,
      title: `${t("已卸载软件的残留", "Leftovers from uninstalled software")} · ${s.title}`,
      rec: s.rec,
      note: s.note,
      items: orphans.filter((x) => x.confidence === s.c),
    })),
  ].filter((g) => g.items.length > 0));

  const sel = $derived(new Set(space.selected));
  const selItems = $derived(space.items.filter((x) => sel.has(x.id)));
  const selBytes = $derived(sum(selItems));
  const busy = $derived(space.loading || space.cleaning);

  function toggle(x: SpaceItem) {
    if (x.blocked || busy) return;
    space.selected = sel.has(x.id) ? space.selected.filter((i) => i !== x.id) : [...space.selected, x.id];
  }
  function groupState(items: SpaceItem[]): "on" | "mix" | "off" {
    const ok = items.filter((x) => !x.blocked);
    const n = ok.filter((x) => sel.has(x.id)).length;
    return n === 0 ? "off" : n === ok.length ? "on" : "mix";
  }
  function toggleGroup(items: SpaceItem[]) {
    if (busy) return;
    const ids = items.filter((x) => !x.blocked).map((x) => x.id);
    if (groupState(items) === "on") space.selected = space.selected.filter((i) => !ids.includes(i));
    else space.selected = [...new Set([...space.selected, ...ids])];
  }

  function onClean() {
    void clean([...space.selected], prefs.deleteMode);
  }

  const report = $derived.by(() => {
    const items = space.journal?.items ?? [];
    const ok = items.filter((e) => e.status === "done");
    return { done: ok, bytes: sum(ok), purged: ok.some((e) => e.purged), problems: items.filter((e) => e.status !== "done") };
  });
</script>

<section class="main">
  <header class="head">
    {#if !space.journal}
      <button class="back" onclick={() => (space.view = "overview")} aria-label={t("返回空间概览", "Back to space overview")}>‹</button>
    {/if}
    <h1>{t("可以清理的空间", "Space you can free up")}</h1>
    <span class="sp"></span>
    {#if !space.journal}
      <button class="btn" disabled={busy || store.scanning} onclick={loadItems}>{space.loading ? t("正在扫描…", "Scanning…") : t("重新扫描", "Scan again")}</button>
    {/if}
  </header>

  {#if space.journal}
    <div class="body">
      <div class="summary">
        <h2>{t(`已清理 ${report.done.length} 项${report.bytes > 0 ? `，${formatSize(report.bytes)}` : ""}`, `Cleaned ${report.done.length} ${report.done.length === 1 ? "item" : "items"}${report.bytes > 0 ? `, ${formatSize(report.bytes)}` : ""}`)}</h2>
        <p>
          {report.purged
            ? t("已永久删除，不能还原。", "Deleted permanently; can't be restored.")
            : t("文件在回收站里，可以在「卸载历史」里的「缓存清理」一键还原。", "The files are in the Recycle Bin. You can restore them in one click under Cache cleanup in the uninstall history.")}
        </p>
      </div>
      {#if report.problems.length > 0}
        <div class="group">
          <div class="gh">{t("没有清理的项", "Not cleaned")}<span class="r">{t(`${report.problems.length} 项`, `${report.problems.length}`)}</span></div>
          {#each report.problems as e}
            <div class="row">
              <span class="st">{e.status === "failed" ? t("失败", "Failed") : t("跳过", "Skipped")}</span>
              <span class="mono" title={e.target}>{e.target}</span>
              <span class="why wide" title={e.detail ?? ""}>{e.detail ?? ""}</span>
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
      {#if !fresh}
        <div class="state"><p class="dim">{store.scanning ? t(`正在计算占用 ${done_} / ${store.programs.length}…`, `Measuring disk usage ${done_} / ${store.programs.length}…`) : t("正在查找可清理的缓存和残留…", "Looking for caches and leftovers to clean…")}</p></div>
      {:else if space.items.length === 0}
        <div class="state">
          <h2>{t("没有可以清理的", "Nothing to clean")}</h2>
          <p class="dim">{t("没有找到程序缓存，也没有已卸载软件留下的文件夹。", "No program caches, and no folders left by uninstalled software.")}</p>
        </div>
      {:else}
        <div class="summary">
          <p>{t("默认只勾选了「推荐清理」的项。每组下面写了里面是什么、为什么能删；标「看情况」「不建议」的请认出来再勾。", "Only items marked Safe to clean are selected by default. Each group explains what's inside and why it can go; only select Your call or Not advised items you recognize.")}</p>
          {#if space.error}<p class="err">{space.error}</p>{/if}
        </div>
        {#each groups as g (g.id)}
          {@const st = groupState(g.items)}
          <div class="group">
            <div class="gh">
              <button class="cb" class:on={st === "on"} class:mix={st === "mix"} disabled={busy} aria-label={t(`全选 ${g.title}`, `Select all: ${g.title}`)} onclick={() => toggleGroup(g.items)}></button>
              {g.title}
              <Rec level={g.rec} />
              <span class="r">{formatSize(sum(g.items))}</span>
            </div>
            <div class="gnote">{g.note}</div>
            {#each g.items as x (x.id)}
              <div class="row" class:blocked={!!x.blocked}>
                <button class="cb" class:on={sel.has(x.id)} disabled={!!x.blocked || busy} aria-label={t("选择", "Select")} onclick={() => toggle(x)}></button>
                {#if x.group === "cache"}<span class="who" title={x.name ?? ""}>{x.name ?? ""}</span>{/if}
                <span class="mono" title={x.target}>{x.target}</span>
                <span class="why" title={x.blocked ?? x.reason}>{x.blocked ?? x.reason}</span>
                <span class="r dim num">{formatSize(x.bytes)}</span>
              </div>
            {/each}
          </div>
        {/each}
      {/if}
    </div>
    {#if fresh && space.items.length > 0}
      <div class="bottom">
        <span class="dim">{t(`已选 ${selItems.length} 项`, `${selItems.length} selected`)}{selBytes > 0 ? ` · ${formatSize(selBytes)}` : ""}</span>
        <span class="sp"></span>
        <DeleteModePicker disabled={busy} />
        <button class="btn p" disabled={busy || selItems.length === 0} onclick={onClean}>
          {space.cleaning ? t("正在清理…", "Cleaning…") : t("清理所选", "Clean selected")}
        </button>
      </div>
    {/if}
  {/if}
</section>


<style>
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--white); }
  .head { height: 56px; display: flex; align-items: center; gap: 10px; padding: 0 20px; border-bottom: 1px solid var(--line); flex-shrink: 0; }
  .head h1 { font-size: 15px; font-weight: 600; white-space: nowrap; }
  .back { width: 24px; height: 24px; margin-left: -6px; border: 0; border-radius: 5px; background: none; color: var(--dim); font-size: 18px; line-height: 1; cursor: pointer; }
  .back:hover { background: var(--hover); color: var(--text); }
  .sp { flex: 1; }


  .body { flex: 1; overflow: auto; padding-bottom: 20px; }
  .state { padding: 28px 20px; max-width: 620px; }
  .state h2 { font-size: 15px; font-weight: 600; margin-bottom: 6px; }
  .state p { font-size: 12.5px; margin-top: 4px; line-height: 1.6; }
  .err { color: var(--red); font-size: 12.5px; }

  .r { text-align: right; }

  .summary { padding: 18px 20px 6px; }
  .summary h2 { font-size: 15px; font-weight: 600; }
  .summary p { color: var(--dim); font-size: 12.5px; margin-top: 2px; line-height: 1.6; }
  .summary .err { margin-top: 6px; }
  .group { padding: 0 20px; }
  .gh { display: flex; align-items: center; gap: 10px; height: 40px; margin-top: 10px; font-weight: 600; font-size: 12.5px; border-bottom: 1px solid var(--line); }
  .gh .r { margin-left: auto; font-weight: 400; color: var(--dim); }
  .gnote { color: var(--dim); font-size: 12px; line-height: 1.6; padding: 8px 0 4px 25px; }
  .row { display: flex; align-items: center; gap: 12px; height: 38px; border-bottom: 1px solid var(--line2); font-size: 12.5px; }
  .row .who { width: 130px; flex-shrink: 0; color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row .mono { flex: 1; min-width: 0; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; user-select: text; }
  .row.blocked .mono { color: var(--faint); }
  .row .why { width: 220px; flex-shrink: 0; color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row .why.wide { width: 260px; }
  .row .r { width: 70px; flex-shrink: 0; }
  .st { width: 70px; color: var(--dim); flex-shrink: 0; }

  .cb { width: 15px; height: 15px; padding: 0; border: 1px solid var(--cbline); border-radius: 3px; background: var(--white); flex-shrink: 0; display: grid; place-items: center; cursor: pointer; }
  .cb:disabled { opacity: .4; cursor: default; }
  .cb.on, .cb.mix { background: var(--accent); border-color: var(--accent); }
  .cb.on::after { content: ""; width: 7px; height: 4px; border: 1.6px solid #fff; border-top: 0; border-right: 0; transform: rotate(-45deg) translate(1px, -1px); }
  .cb.mix::after { content: ""; width: 7px; height: 1.6px; background: #fff; }

  .bottom { display: flex; align-items: center; gap: 10px; padding: 12px 20px; border-top: 1px solid var(--line); background: var(--white); font-size: 12.5px; flex-shrink: 0; }
</style>
