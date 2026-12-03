<script lang="ts">
  import { t } from "./i18n.svelte";
  import type { BatchGroup, BatchState, Journal, Leftover } from "./api";
  import AppIcon from "./AppIcon.svelte";
  import DeleteModePicker from "./DeleteModePicker.svelte";
  import { formatSize } from "./format";
  import { store } from "./inventory.svelte";
  import { prefs } from "./prefs.svelte";
  import { ui } from "./flow.svelte";
  import {
    batch, cleanSelected, confirmBatch, finishBatch, retryOnRebootAll, runAll, runnable, skipCurrent, stopAll,
  } from "./batch.svelte";

  const STEPS = $derived([t("创建还原点", "Restore point"), t("运行卸载程序", "Run uninstallers"), t("扫描残留", "Scan leftovers"), t("清理", "Clean up")]);
  const STEP_OF: Record<string, number> = {
    preparing: 0, confirm: 0, restoring: 0, restoreFailed: 0, running: 1, scanning: 2, results: 2, cleaning: 3, report: 4,
  };
  const step = $derived(STEP_OF[batch.phase] ?? 0);

  const STATE = $derived<Record<BatchState, string>>({
    waiting: t("等待", "Waiting"), running: t("正在卸载", "Uninstalling"), finished: t("已卸载", "Uninstalled"),
    stillRegistered: t("没卸掉", "Still installed"), skipped: t("已跳过", "Skipped"), failed: t("不能卸载", "Can't uninstall"),
  });
  const LVL = $derived({ high: t("高", "High"), medium: t("中", "Med"), low: t("低", "Low") });
  const KIND = $derived<Record<string, string>>({
    file: t("文件", "File"), dir: t("文件夹", "Folder"), regKey: t("注册表", "Registry"), regValue: t("注册表值", "Reg value"),
    service: t("服务", "Service"), task: t("计划任务", "Task"),
  });

  const ok = $derived(runnable());
  const quietable = $derived(ok.filter((i) => i.canQuiet && !i.appx).length);
  const current = $derived(batch.items.findIndex((i) => i.state === "running"));
  const doneCount = $derived(batch.items.filter((i) => i.state !== "waiting" && i.state !== "running").length);
  const finished = $derived(batch.items.filter((i) => i.state === "finished"));
  const notFinished = $derived(batch.items.filter((i) => i.state !== "finished"));

  // 残留
  const isFile = (l: { kind: string }) => l.kind === "file" || l.kind === "dir";
  const sum = (ls: { bytes: number | null }[]) => ls.reduce((a, l) => a + (l.bytes ?? 0), 0);
  const all = $derived(batch.groups.flatMap((g) => g.leftovers));
  const sel = $derived(new Set(batch.selected));
  const selItems = $derived(all.filter((l) => sel.has(l.id)));
  const selBytes = $derived(sum(selItems.filter(isFile)));
  const totalBytes = $derived(sum(all.filter(isFile)));
  let collapsed = $state<Record<number, boolean>>({});

  function label(l: Leftover): string {
    if (l.kind === "regValue") return `${l.target}  →  ${l.value ?? ""}`;
    if (l.kind === "service") return l.name ?? l.target;
    return l.target;
  }
  function right(l: Leftover): string {
    return isFile(l) ? formatSize(l.bytes) : KIND[l.kind];
  }
  function toggle(l: Leftover) {
    if (l.blocked || batch.busy) return;
    batch.selected = sel.has(l.id) ? batch.selected.filter((x) => x !== l.id) : [...batch.selected, l.id];
  }
  function groupState(g: BatchGroup): "on" | "mix" | "off" {
    const okIds = g.leftovers.filter((l) => !l.blocked);
    const n = okIds.filter((l) => sel.has(l.id)).length;
    return n === 0 ? "off" : n === okIds.length ? "on" : "mix";
  }
  function toggleGroup(g: BatchGroup) {
    if (batch.busy) return;
    const ids = g.leftovers.filter((l) => !l.blocked).map((l) => l.id);
    if (groupState(g) === "on") batch.selected = batch.selected.filter((x) => !ids.includes(x));
    else batch.selected = [...new Set([...batch.selected, ...ids])];
  }

  // 报告
  const entries = $derived(batch.journals.flatMap((j) => j.items.map((e) => ({ j, e }))));
  const done = $derived(entries.filter(({ e }) => e.status === "done"));
  const doneBytes = $derived(sum(done.filter(({ e }) => isFile(e)).map(({ e }) => e)));
  const problems = $derived(entries.filter(({ e }) => e.status !== "done"));
  const lockedOf = (j: Journal) => j.items.filter((e) => e.status === "failed" && isFile(e)).map((e) => e.target);
  const lockedCount = $derived(batch.journals.reduce((n, j) => n + lockedOf(j).length, 0));
  const purged = $derived(done.some(({ e }) => e.purged));

  async function toHistory() {
    await finishBatch();
    ui.view = "history";
  }
</script>

{#snippet icon(id: string, name: string)}
  <AppIcon {name} src={store.icons[id]} size={18} />
{/snippet}

<section class="main">
  <header class="head">
    <h1>{t(`批量卸载 ${batch.items.length || batch.count} 个程序`, `Uninstall ${batch.items.length || batch.count} program${(batch.items.length || batch.count) === 1 ? "" : "s"}`)}</h1>
  </header>

  <div class="steps">
    {#each STEPS as s, i}
      {@const skip = i === 0 && !batch.makeRestorePoint && step > 0}
      <span class:done={i < step} class:cur={i === step} class:skip>{i + 1} {s}{skip ? t("（跳过）", " (skipped)") : ""}</span>
    {/each}
  </div>

  <div class="body">
    {#if batch.phase === "preparing" || batch.phase === "confirm"}
      {#if batch.error}
        <div class="state">
          <h2>{t("不能开始批量卸载", "Can't start the batch uninstall")}</h2>
          <p class="err">{batch.error}</p>
          <div class="acts"><button class="btn" onclick={finishBatch}>{t("关闭", "Close")}</button></div>
        </div>
      {:else if batch.phase === "preparing"}
        <div class="state"><p class="dim">{t(`正在记录 ${batch.count} 个程序的文件、注册表和关联项…`, `Recording files, registry entries and linked items for ${batch.count} programs…`)}</p></div>
      {/if}
    {:else if batch.phase === "restoring"}
      <div class="state"><p class="dim">{t("正在创建系统还原点，通常需要几十秒…", "Creating a restore point; this usually takes under a minute…")}</p></div>
    {:else if batch.phase === "restoreFailed"}
      <div class="state">
        <h2>{t("还原点没有创建", "No restore point was created")}</h2>
        <p>{batch.restore && "message" in batch.restore ? batch.restore.message : ""}</p>
        <p class="dim">{prefs.deleteMode === "permanent"
            ? t("注册表仍会先备份，可以在卸载历史里还原；你选择了永久删除，文件删除后不能还原。", "Registry entries are still backed up first and can be restored from the uninstall history. You chose permanent deletion, so deleted files can't be restored.")
            : t("清理时文件仍会移入回收站、注册表仍会先备份，可以在卸载历史里还原。", "Files still go to the Recycle Bin and registry entries are still backed up first, so you can restore them from the uninstall history.")}</p>
        <div class="acts">
          <button class="btn p" onclick={runAll}>{t("不建还原点，继续", "Continue without one")}</button>
          <button class="btn" onclick={finishBatch}>{t("取消", "Cancel")}</button>
        </div>
      </div>
    {:else if batch.phase === "running"}
      <div class="summary">
        {#if batch.restore?.status === "skipped"}<p class="note">{batch.restore.message}</p>{/if}
        <h2>{batch.stopping ? t("正在停止…", "Stopping…") : t(`正在卸载第 ${Math.min(doneCount + 1, batch.items.length)} 个，共 ${batch.items.length} 个`, `Uninstalling ${Math.min(doneCount + 1, batch.items.length)} of ${batch.items.length}`)}</h2>
        <p>{batch.quiet ? t("支持静默的程序会在后台卸载；其他程序请在它们自己的窗口里完成。", "Programs that support it uninstall silently in the background; finish the others in their own windows.") : t("请在每个程序自己的卸载窗口里完成卸载，结束后会自动开始下一个。", "Finish each uninstall in the program's own window; the next one starts automatically.")}</p>
        {#if batch.longWait != null}
          <p class="warn">{batch.items[batch.longWait]?.name}{t(" 已经等了 10 分钟。它的卸载程序可能在等你操作，或者窗口被挡住了。", " has been waiting for 10 minutes. Its uninstaller may be waiting for you, or its window may be hidden.")}</p>
        {/if}
      </div>
      <div class="group">
        {#each batch.items as it, i (it.id)}
          <div class="row q" class:cur={i === current} aria-current={i === current ? "step" : undefined}>
            {@render icon(it.id, it.name)}
            <span class="nm">{it.name}</span>
            {#if it.ranQuiet}<span class="tag">{t("静默", "Silent")}</span>{/if}
            <span class="why">{it.error ?? (it.exitCode != null && it.state === "stillRegistered" ? t(`退出代码 ${it.exitCode}`, `Exit code ${it.exitCode}`) : "")}</span>
            <span class="st s-{it.state}">{STATE[it.state]}</span>
          </div>
        {/each}
      </div>
    {:else if batch.phase === "scanning"}
      <div class="state"><p class="dim">{t(`正在扫描 ${finished.length} 个程序的残留…`, `Scanning leftovers of ${finished.length} programs…`)}</p></div>
    {:else if batch.phase === "results" || batch.phase === "cleaning"}
      <div class="summary">
        <h2>
          {t(`已卸载 ${finished.length} 个${notFinished.length > 0 ? `，${notFinished.length} 个没有卸载` : ""}`, `Uninstalled ${finished.length}${notFinished.length > 0 ? `, ${notFinished.length} not uninstalled` : ""}`)}
          {#if all.length > 0}{t(` · 找到 ${all.length} 项残留${totalBytes > 0 ? `，共 ${formatSize(totalBytes)}` : ""}`, ` · found ${all.length} ${all.length === 1 ? "leftover" : "leftovers"}${totalBytes > 0 ? `, ${formatSize(totalBytes)}` : ""}`)}{/if}
        </h2>
        {#if all.length > 0}
          <p>{t("只默认勾选确定属于该程序的项目。几个程序都留下的同一项只列在第一个程序下。", "Only items that certainly belong to each program are selected. An item left by several programs is listed under the first one only.")}</p>
        {:else if finished.length > 0}
          <p>{t("卸载得很干净，没有找到残留。", "Clean uninstall; no leftovers found.")}</p>
        {/if}
        {#if batch.error}<p class="err">{batch.error}</p>{/if}
      </div>
      {#if notFinished.length > 0}
        <div class="group">
          <div class="gh">{t("没有卸载的程序", "Not uninstalled")}<span class="r">{t(`${notFinished.length} 个 · 可以稍后单独卸载`, `${notFinished.length} · you can uninstall them one by one later`)}</span></div>
          {#each notFinished as it (it.id)}
            <div class="row q">
              {@render icon(it.id, it.name)}
              <span class="nm">{it.name}</span>
              <span class="why wide">{it.error ?? (it.state === "stillRegistered" ? t(`还在已安装列表里${it.exitCode != null ? `（退出代码 ${it.exitCode}）` : ""}，可能被取消或要重启`, `Still in the installed list${it.exitCode != null ? ` (exit code ${it.exitCode})` : ""}; it may have been canceled or need a restart`) : "")}</span>
              <span class="st s-{it.state}">{STATE[it.state]}</span>
            </div>
          {/each}
        </div>
      {/if}
      {#each batch.groups as g (g.item)}
        {@const st = groupState(g)}
        {@const open = !collapsed[g.item]}
        <div class="group">
          <div class="gh">
            <button class="cb" class:on={st === "on"} class:mix={st === "mix"} aria-label={t(`全选 ${g.name} 的残留`, `Select all leftovers of ${g.name}`)} disabled={batch.busy} onclick={() => toggleGroup(g)}></button>
            <button class="fold" aria-expanded={open} onclick={() => (collapsed[g.item] = open)}>
              {@render icon(g.id, g.name)}
              <span class="gname">{g.name}</span>
              <span class="chev" class:open aria-hidden="true"></span>
            </button>
            <span class="r">{t(`${g.leftovers.length} 项`, `${g.leftovers.length}`)}{sum(g.leftovers.filter(isFile)) > 0 ? ` · ${formatSize(sum(g.leftovers.filter(isFile)))}` : ""}</span>
          </div>
          {#if open}
            {#each g.leftovers as l (l.id)}
              <div class="row" class:blocked={!!l.blocked} title={l.blocked ?? l.reason}>
                <button class="cb" class:on={sel.has(l.id)} disabled={!!l.blocked || batch.busy} aria-label={t(`选择 ${label(l)}`, `Select ${label(l)}`)} onclick={() => toggle(l)}></button>
                <span class="lvl" title={t(`把握：${LVL[l.confidence]}`, `Confidence: ${LVL[l.confidence]}`)}>{LVL[l.confidence]}</span>
                <span class="mono">{label(l)}</span>
                <span class="why">{l.blocked ?? l.reason}</span>
                <span class="r dim num">{right(l)}</span>
              </div>
            {/each}
          {/if}
        </div>
      {/each}
    {:else if batch.phase === "report"}
      <div class="summary">
        <h2>{t(`已清理 ${done.length} 项${doneBytes > 0 ? `，${formatSize(doneBytes)}` : ""}`, `Cleaned ${done.length} ${done.length === 1 ? "item" : "items"}${doneBytes > 0 ? `, ${formatSize(doneBytes)}` : ""}`)}</h2>
        <p>{purged ? t("文件已永久删除，不能还原。注册表已备份，可以在「卸载历史」里还原。", "Files were deleted permanently and can't be restored. Registry entries were backed up and can be restored from the uninstall history.") : t("文件在回收站里，注册表已备份。可以在「卸载历史」里按程序还原。", "Files are in the Recycle Bin and registry entries are backed up. Restore them per program from the uninstall history.")}</p>
      </div>
      {#if problems.length > 0}
        <div class="group">
          <div class="gh">{t("没有清理的项", "Not cleaned")}<span class="r">{t(`${problems.length} 项`, `${problems.length}`)}</span></div>
          {#each problems as { j, e }}
            <div class="row">
              <span class="st2">{e.status === "rebootPending" ? t("重启后删除", "Deleted after restart") : e.status === "failed" ? t("失败", "Failed") : t("跳过", "Skipped")}</span>
              <span class="mono">{e.value ? `${e.target}  →  ${e.value}` : e.target}</span>
              <span class="why wide">{j.program}{e.detail ? ` · ${e.detail}` : ""}</span>
            </div>
          {/each}
        </div>
      {/if}
    {/if}
  </div>

  {#if batch.phase === "running"}
    <div class="bottom">
      <span class="dim">{t(`${doneCount} / ${batch.items.length} 已处理`, `${doneCount} / ${batch.items.length} done`)}</span>
      <span class="sp"></span>
      <button class="btn" disabled={current < 0 || batch.stopping} onclick={skipCurrent}>{t("跳过这个", "Skip this one")}</button>
      <button class="btn" disabled={batch.stopping} onclick={stopAll}>{t("停止全部", "Stop all")}</button>
    </div>
  {:else if batch.phase === "results" || batch.phase === "cleaning"}
    <div class="bottom">
      {#if all.length > 0}
        <span class="dim">{t(`已选 ${selItems.length} 项`, `${selItems.length} selected`)}{selBytes > 0 ? ` · ${formatSize(selBytes)}` : ""}{t(" · 注册表先备份", " · registry backed up first")}</span>
        <span class="sp"></span>
        <DeleteModePicker disabled={batch.busy} />
        <button class="btn" disabled={batch.busy} onclick={finishBatch}>{t("跳过", "Skip")}</button>
        <button class="btn p" disabled={batch.busy || selItems.length === 0} onclick={cleanSelected}>
          {batch.phase === "cleaning" ? t("正在清理…", "Cleaning…") : t("清理所选", "Clean selected")}
        </button>
      {:else}
        <span class="sp"></span>
        <button class="btn p" onclick={finishBatch}>{t("完成", "Done")}</button>
      {/if}
    </div>
  {:else if batch.phase === "report"}
    <div class="bottom">
      {#if lockedCount > 0}
        <span class="dim">{t(`${lockedCount} 个文件被占用`, `${lockedCount} ${lockedCount === 1 ? "file is" : "files are"} in use`)}</span>
        <button class="btn" disabled={batch.busy} onclick={() => retryOnRebootAll(lockedOf)}>{t("重启后删除", "Delete after restart")}</button>
      {/if}
      {#if batch.error}<span class="err">{batch.error}</span>{/if}
      <span class="sp"></span>
      <button class="btn" onclick={toHistory}>{t("查看卸载历史", "View uninstall history")}</button>
      <button class="btn p" onclick={finishBatch}>{t("完成", "Done")}</button>
    </div>
  {/if}
</section>

{#if batch.phase === "confirm" && !batch.error}
  <div class="scrim">
    <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="bdlg-t">
      <h2 id="bdlg-t">{t(`卸载这 ${ok.length} 个程序？`, ok.length === 1 ? "Uninstall this program?" : `Uninstall these ${ok.length} programs?`)}</h2>
      <p>{t("会一个接一个运行它们自己的卸载程序。全部结束后一起扫描残留，由你确认后才会清理。", "Their own uninstallers run one after another. When all are done, leftovers are scanned together, and nothing is cleaned until you confirm.")}</p>
      <ul class="list">
        {#each batch.items as it (it.id)}
          <li class:off={it.state !== "waiting"}>
            {@render icon(it.id, it.name)}
            <span class="nm">{it.name}</span>
            {#if it.state !== "waiting"}
              <span class="why2" title={it.error ?? ""}>{t("跳过：", "Skipped: ")}{it.error}</span>
            {:else if it.appx}
              <span class="tag">{t("商店应用", "Store app")}</span>
            {:else if it.canQuiet}
              <span class="tag">{t("可静默", "Silent OK")}</span>
            {/if}
          </li>
        {/each}
      </ul>
      <label class="chk">
        <input type="checkbox" bind:checked={batch.makeRestorePoint} />
        {t("先创建系统还原点（整批一个）", "Create a restore point first (one for the whole batch)")}
      </label>
      <label class="chk" class:dis={quietable === 0}>
        <input type="checkbox" bind:checked={batch.quiet} disabled={quietable === 0} />
        {t("尽量静默卸载", "Uninstall silently when possible")}
        <span class="hint">{quietable === 0 ? t("所选程序都不支持", "None of the selected programs support it") : t(`${quietable} 个支持；会跳过卸载程序里的选项，例如「保留用户数据」`, `${quietable} support it; uninstaller options such as "keep user data" are skipped`)}</span>
      </label>
      <div class="acts end">
        <button class="btn" onclick={finishBatch}>{t("取消", "Cancel")}</button>
        <button class="btn p" disabled={ok.length === 0} onclick={confirmBatch}>{t("开始卸载", "Start uninstalling")}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--white); }
  .head { height: 56px; display: flex; align-items: center; padding: 0 20px; border-bottom: 1px solid var(--line); flex-shrink: 0; }
  .head h1 { font-size: 15px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .steps { display: flex; gap: 28px; padding: 0 20px; height: 42px; align-items: center; border-bottom: 1px solid var(--line); font-size: 12.5px; color: var(--faint); flex-shrink: 0; }
  .steps .done { color: var(--dim); }
  .steps .cur { color: var(--text); font-weight: 600; }
  .steps .skip { color: var(--faint); font-weight: 400; }

  .body { flex: 1; overflow: auto; padding-bottom: 20px; }
  .state { padding: 28px 20px; max-width: 620px; }
  .state h2 { font-size: 15px; font-weight: 600; margin-bottom: 6px; }
  .state p { font-size: 13px; margin-top: 4px; line-height: 1.6; }
  .note { color: var(--dim); margin-bottom: 10px; }
  .warn { color: var(--text); margin-top: 8px !important; }
  .acts { display: flex; gap: 8px; margin-top: 18px; }
  .acts.end { justify-content: flex-end; }
  .err { color: var(--red); font-size: 13px; }

  .summary { padding: 18px 20px 6px; }
  .summary h2 { font-size: 15px; font-weight: 600; }
  .summary p { color: var(--dim); font-size: 13px; margin-top: 2px; }
  .summary .err { margin-top: 6px; }
  .group { padding: 0 20px; }
  .gh { display: flex; align-items: center; gap: 10px; height: 40px; margin-top: 10px; font-weight: 600; font-size: 13px; border-bottom: 1px solid var(--line); }
  .gh .r { margin-left: auto; font-weight: 400; color: var(--dim); white-space: nowrap; }
  .fold { display: flex; align-items: center; gap: 10px; min-width: 0; border: 0; background: none; padding: 0; font: inherit; color: inherit; cursor: pointer; border-radius: 4px; }
  .fold:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .gname { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chev { width: 6px; height: 6px; border: 1.5px solid var(--faint); border-top: 0; border-left: 0; transform: rotate(-45deg); flex-shrink: 0; }
  .chev.open { transform: rotate(45deg) translate(-2px, -1px); }
  @media (prefers-reduced-motion: no-preference) { .chev { transition: transform .15s; } }

  .row { display: flex; align-items: center; gap: 12px; height: 38px; border-bottom: 1px solid var(--line2); font-size: 13px; }
  .row.q { height: 44px; }
  .row.cur { background: var(--accent-soft); margin: 0 -20px; padding: 0 20px; }
  .row .mono { flex: 1; min-width: 0; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row.blocked .mono { color: var(--faint); }
  .row .nm { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row .why { width: 220px; color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row .why.wide { width: 320px; }
  .row .r { width: 70px; text-align: right; flex-shrink: 0; }
  .lvl { width: 16px; color: var(--faint); font-size: 12px; flex-shrink: 0; }
  .st { width: 64px; text-align: right; color: var(--dim); flex-shrink: 0; }
  .st2 { width: 70px; color: var(--dim); flex-shrink: 0; }
  .s-running { color: var(--accent); font-weight: 600; }
  .s-finished { color: var(--text); }
  .s-waiting, .s-skipped { color: var(--faint); }
  .s-stillRegistered, .s-failed { color: var(--red); }
  .tag { color: var(--faint); font-size: 12px; flex-shrink: 0; }
  .num { font-variant-numeric: tabular-nums; }

  .cb { width: 15px; height: 15px; padding: 0; border: 1px solid var(--cbline); border-radius: 3px; background: var(--white); flex-shrink: 0; display: grid; place-items: center; cursor: pointer; }
  .cb:disabled { opacity: .4; cursor: default; }
  .cb:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .cb.on, .cb.mix { background: var(--accent); border-color: var(--accent); }
  .cb.on::after { content: ""; width: 7px; height: 4px; border: 1.6px solid #fff; border-top: 0; border-right: 0; transform: rotate(-45deg) translate(1px, -1px); }
  .cb.mix::after { content: ""; width: 7px; height: 1.6px; background: #fff; }

  .bottom { display: flex; align-items: center; gap: 10px; padding: 12px 20px; border-top: 1px solid var(--line); background: var(--white); font-size: 13px; flex-shrink: 0; }
  .bottom .sp { flex: 1; }

  .scrim { position: fixed; inset: 0; background: rgb(0 0 0 / .28); display: grid; place-items: center; z-index: 50; }
  .dialog { width: 480px; max-width: calc(100vw - 32px); max-height: calc(100vh - 48px); display: flex; flex-direction: column; background: var(--white); border: 1px solid var(--line); border-radius: 10px; padding: 20px; box-shadow: 0 12px 40px rgb(0 0 0 / .18); }
  .dialog h2 { font-size: 15px; font-weight: 600; margin-bottom: 8px; }
  .dialog > p { font-size: 13px; color: var(--dim); line-height: 1.6; }
  .list { list-style: none; margin: 12px 0 4px; padding: 0; border: 1px solid var(--line); border-radius: 6px; overflow: auto; min-height: 0; max-height: 280px; }
  .list li { display: flex; align-items: center; gap: 10px; height: 36px; padding: 0 12px; border-bottom: 1px solid var(--line2); font-size: 13px; }
  .list li:last-child { border-bottom: 0; }
  .list li.off .nm { color: var(--faint); }
  .list .nm { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .why2 { max-width: 200px; color: var(--red); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chk { display: flex; align-items: center; gap: 8px; margin-top: 12px; font-size: 13px; accent-color: var(--accent); flex-wrap: wrap; }
  .chk.dis { color: var(--faint); }
  .hint { flex-basis: 100%; padding-left: 21px; color: var(--faint); font-size: 12px; }
</style>
