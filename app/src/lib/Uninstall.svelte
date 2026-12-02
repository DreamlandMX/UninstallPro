<script lang="ts">
  import type { Leftover, LeftoverKind } from "./api";
  import { formatSize } from "./format";
  import { store } from "./inventory.svelte";
  import AppIcon from "./AppIcon.svelte";
  import DeleteModePicker from "./DeleteModePicker.svelte";
  import { prefs } from "./prefs.svelte";
  import {
    afterRestore, clean, confirm, finish, flow, recheck, retryOnReboot, scan, stop, switchToForce, ui,
  } from "./flow.svelte";

  const STEPS = $derived(["创建还原点", flow.appx ? "移除应用包" : "运行卸载程序", "扫描残留", "清理"]);
  const STEP_OF: Record<string, number> = {
    preparing: 0, confirm: 0, restoring: 0, restoreFailed: 0,
    running: 1, notFinished: 1, scanning: 2, results: 2, cleaning: 3, report: 4,
  };
  const step = $derived(STEP_OF[flow.phase] ?? 0);

  const GROUPS: { title: string; kinds: LeftoverKind[] }[] = [
    { title: "文件与文件夹", kinds: ["file", "dir"] },
    { title: "注册表", kinds: ["regKey", "regValue"] },
    { title: "服务与计划任务", kinds: ["service", "task"] },
  ];
  const LVL = { high: "高", medium: "中", low: "低" };

  const groups = $derived(
    GROUPS.map((g) => ({ ...g, items: flow.leftovers.filter((l) => g.kinds.includes(l.kind)) })).filter(
      (g) => g.items.length > 0,
    ),
  );
  const sum = (ls: { bytes: number | null }[]) => ls.reduce((a, l) => a + (l.bytes ?? 0), 0);
  const isFile = (l: Leftover) => l.kind === "file" || l.kind === "dir";
  const totalBytes = $derived(sum(flow.leftovers.filter(isFile)));
  const sel = $derived(new Set(flow.selected));
  const selItems = $derived(flow.leftovers.filter((l) => sel.has(l.id)));
  const selBytes = $derived(sum(selItems.filter(isFile)));

  function label(l: Leftover): string {
    if (l.kind === "regValue") return `${l.target}  →  ${l.value ?? ""}`;
    if (l.kind === "service") return l.name ?? l.target;
    return l.target;
  }
  function right(l: Leftover): string {
    if (l.kind === "service") return "服务";
    if (l.kind === "task") return "计划任务";
    if (l.kind === "regValue") return "值";
    return isFile(l) ? formatSize(l.bytes) : "";
  }

  function toggle(l: Leftover) {
    if (l.blocked || flow.busy) return;
    flow.selected = sel.has(l.id) ? flow.selected.filter((x) => x !== l.id) : [...flow.selected, l.id];
  }
  function groupState(items: Leftover[]): "on" | "mix" | "off" {
    const ok = items.filter((l) => !l.blocked);
    const n = ok.filter((l) => sel.has(l.id)).length;
    return n === 0 ? "off" : n === ok.length ? "on" : "mix";
  }
  function toggleGroup(items: Leftover[]) {
    if (flow.busy) return;
    const ids = items.filter((l) => !l.blocked).map((l) => l.id);
    if (groupState(items) === "on") flow.selected = flow.selected.filter((x) => !ids.includes(x));
    else flow.selected = [...new Set([...flow.selected, ...ids])];
  }

  // 清理报告
  const report = $derived.by(() => {
    const items = flow.journal?.items ?? [];
    return {
      done: items.filter((e) => e.status === "done"),
      doneBytes: sum(items.filter((e) => e.status === "done" && (e.kind === "file" || e.kind === "dir"))),
      problems: items.filter((e) => e.status !== "done"),
    };
  });
  const lockedFiles = $derived(
    report.problems.filter((e) => e.status === "failed" && (e.kind === "file" || e.kind === "dir")).map((e) => e.target),
  );

  function onClean() {
    void clean();
  }
  const purged = $derived(report.done.some((e) => e.purged));

  function forceInstead() {
    const p = store.programs.find((x) => x.id === flow.programId);
    if (p) void switchToForce(p);
  }
  async function toHistory() {
    await finish();
    ui.view = "history";
  }
</script>

<section class="main">
  <header class="head">
    <h1>{flow.phase === "idle" ? "残留" : `${flow.force ? "强制删除" : "卸载"} ${flow.name}`}</h1>
  </header>

  {#if flow.phase === "idle"}
    <div class="empty">
      <p>在程序列表里选一个程序，点「卸载」。</p>
      <p class="faint">卸载结束后，这里会列出它留下的文件、注册表、服务和计划任务。</p>
    </div>
  {:else}
    <div class="steps">
      {#each STEPS as s, i}
        <span
          class:done={i < step}
          class:cur={i === step}
          class:skip={(i === 1 && flow.force) || (i === 0 && !flow.makeRestorePoint && step > 0)}
        >{i + 1} {s}{(i === 1 && flow.force) || (i === 0 && !flow.makeRestorePoint && step > 0) ? "（跳过）" : ""}</span>
      {/each}
    </div>

    <div class="body">
      {#if flow.phase === "preparing" || flow.phase === "confirm"}
        {#if flow.error}
          <div class="state">
            <h2>不能开始卸载</h2>
            <p>{flow.error}</p>
            {#if !flow.force && !flow.appx}<p class="dim">如果它的卸载程序已经不见了，可以改用强制删除：跳过卸载程序，直接扫描并清理它留下的东西。</p>{/if}
            <div class="acts">
              {#if !flow.force && !flow.appx}<button class="btn p" onclick={forceInstead}>强制删除</button>{/if}
              <button class="btn" onclick={finish}>关闭</button>
            </div>
          </div>
        {:else if flow.phase === "preparing"}
          <div class="state"><p class="dim">正在记录 {flow.name} 的文件、注册表和关联项…</p></div>
        {/if}
      {:else if flow.phase === "restoring"}
        <div class="state"><p class="dim">正在创建系统还原点，通常需要几十秒…</p></div>
      {:else if flow.phase === "restoreFailed"}
        <div class="state">
          <h2>还原点没有创建</h2>
          <p>{flow.restore && "message" in flow.restore ? flow.restore.message : ""}</p>
          <p class="dim">{prefs.deleteMode === "permanent" ? "注册表仍会先备份，可以在卸载历史里还原；你选择了永久删除，文件删除后不能还原。" : "清理时文件仍会移入回收站、注册表仍会先备份，可以在卸载历史里还原。"}</p>
          <div class="acts">
            <button class="btn p" onclick={afterRestore}>不建还原点，继续</button>
            <button class="btn" onclick={finish}>取消</button>
          </div>
        </div>
      {:else if flow.phase === "running" && flow.appx}
        <div class="state">
          {#if flow.restore?.status === "skipped"}<p class="note">{flow.restore.message}</p>{/if}
          <h2>正在移除 {flow.name}</h2>
          <p class="dim">为当前用户移除这个应用包，通常几秒钟。完成后会自动扫描残留。</p>
        </div>
      {:else if flow.phase === "notFinished" && flow.appx && flow.error}
        <div class="state">
          <h2>{flow.name} 没有移除</h2>
          <p class="err">{flow.error}</p>
          <p class="dim">应用包还在，没有扫描残留。</p>
          <div class="acts"><button class="btn" onclick={finish}>关闭</button></div>
        </div>
      {:else if flow.phase === "running"}
        <div class="state">
          {#if flow.restore?.status === "skipped"}<p class="note">{flow.restore.message}</p>{/if}
          <h2>正在等待 {flow.name} 的卸载程序</h2>
          <p class="dim">请在它自己的窗口里完成卸载。窗口关闭后会自动扫描残留。</p>
          {#if flow.commandLine}<p class="mono cmd">{flow.commandLine}</p>{/if}
          {#if flow.longWait}
            <p>已经等了 10 分钟。卸载程序可能在等你操作，或者窗口被挡住了。</p>
          {/if}
          <div class="acts">
            <button class="btn" onclick={stop}>不再等待</button>
          </div>
        </div>
      {:else if flow.phase === "notFinished"}
        <div class="state">
          {#if flow.run?.outcome === "stopped"}
            <h2>已停止等待</h2>
            <p class="dim">卸载程序可能还在运行。确认它已经结束后再扫描，否则可能扫到正在删除的东西。</p>
          {:else if flow.run}
            <h2>{flow.name} 还在已安装列表里</h2>
            <p class="dim">卸载可能被取消了，或者没有成功{flow.run.exitCode != null ? `（退出代码 ${flow.run.exitCode}）` : ""}。有些卸载程序要重启后才完成。</p>
          {:else}
            <h2>出了点问题</h2>
          {/if}
          {#if flow.error}<p class="err">{flow.error}</p>{/if}
          <div class="acts">
            <button class="btn p" onclick={recheck}>再检查一次</button>
            <button class="btn" onclick={scan}>仍然扫描残留</button>
            <button class="btn" onclick={finish}>取消</button>
          </div>
        </div>
      {:else if flow.phase === "scanning"}
        <div class="state"><p class="dim">{flow.busy && flow.running.length > 0 ? "正在结束它正在运行的程序…" : "正在扫描残留…"}</p></div>
      {:else if flow.phase === "results" || flow.phase === "cleaning"}
        {#if flow.leftovers.length === 0}
          <div class="state">
            <h2>没有找到残留</h2>
            <p class="dim">{flow.name} 卸载得很干净。</p>
            <div class="acts"><button class="btn p" onclick={finish}>完成</button></div>
          </div>
        {:else}
          <div class="summary">
            <h2>找到 {flow.leftovers.length} 项残留{totalBytes > 0 ? `，共 ${formatSize(totalBytes)}` : ""}</h2>
            <p>只默认勾选确定属于该程序的项目。可能被其它程序共用、或可能含有你的文件的项目不会勾选。</p>
            {#if flow.killed && flow.killed.failed.length > 0}
              <p class="err">有 {flow.killed.failed.length} 个程序没能结束，它们用到的文件可能删不掉：{flow.killed.failed.join("、")}</p>
            {/if}
            {#if flow.error}<p class="err">{flow.error}</p>{/if}
          </div>
          {#each groups as g (g.title)}
            {@const st = groupState(g.items)}
            <div class="group">
              <div class="gh">
                <button class="cb" class:on={st === "on"} class:mix={st === "mix"} aria-label="全选 {g.title}" onclick={() => toggleGroup(g.items)}></button>
                {g.title}
                <span class="r">{g.kinds.includes("file") ? formatSize(sum(g.items)) : `${g.items.length} 项`}</span>
              </div>
              {#each g.items as l (l.id)}
                <div class="row" class:blocked={!!l.blocked} title={l.blocked ?? l.reason}>
                  <button class="cb" class:on={sel.has(l.id)} disabled={!!l.blocked} aria-label="选择" onclick={() => toggle(l)}></button>
                  <span class="lvl">{LVL[l.confidence]}</span>
                  <span class="mono">{label(l)}</span>
                  <span class="why">{l.blocked ?? l.reason}</span>
                  <span class="r dim num">{right(l)}</span>
                </div>
              {/each}
            </div>
          {/each}
        {/if}
      {:else if flow.phase === "report" && flow.journal}
        <div class="summary">
          <h2>已清理 {report.done.length} 项{report.doneBytes > 0 ? `，${formatSize(report.doneBytes)}` : ""}</h2>
          <p>{purged ? "文件已永久删除，不能还原。注册表已备份，可以在「卸载历史」里还原。" : "文件在回收站里，注册表已备份。可以在「卸载历史」里一键还原。"}</p>
        </div>
        {#if report.problems.length > 0}
          <div class="group">
            <div class="gh">没有清理的项<span class="r">{report.problems.length} 项</span></div>
            {#each report.problems as e}
              <div class="row">
                <span class="st">{e.status === "rebootPending" ? "重启后删除" : e.status === "failed" ? "失败" : "跳过"}</span>
                <span class="mono">{e.value ? `${e.target}  →  ${e.value}` : e.target}</span>
                <span class="why wide">{e.detail ?? ""}</span>
              </div>
            {/each}
          </div>
        {/if}
      {/if}
    </div>

    {#if flow.phase === "results" || flow.phase === "cleaning"}
      {#if flow.leftovers.length > 0}
        <div class="bottom">
          <span class="dim">已选 {selItems.length} 项{selBytes > 0 ? ` · ${formatSize(selBytes)}` : ""} · 注册表先备份</span>
          <span class="sp"></span>
          <DeleteModePicker disabled={flow.busy} />
          <button class="btn" disabled={flow.busy} onclick={finish}>跳过</button>
          <button class="btn p" disabled={flow.busy || selItems.length === 0} onclick={onClean}>
            {flow.phase === "cleaning" ? "正在清理…" : "清理所选"}
          </button>
        </div>
      {/if}
    {:else if flow.phase === "report"}
      <div class="bottom">
        {#if lockedFiles.length > 0}
          <span class="dim">{lockedFiles.length} 个文件被占用</span>
          <button class="btn" disabled={flow.busy} onclick={() => retryOnReboot(lockedFiles)}>重启后删除</button>
        {/if}
        {#if flow.error}<span class="err">{flow.error}</span>{/if}
        <span class="sp"></span>
        <button class="btn" onclick={toHistory}>查看卸载历史</button>
        <button class="btn p" onclick={finish}>完成</button>
      </div>
    {/if}
  {/if}
</section>


{#if flow.phase === "confirm" && !flow.error}
  <div class="scrim">
    <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="dlg-t">
      <h2 id="dlg-t">{flow.force ? `强制删除 ${flow.name}？` : `卸载 ${flow.name}？`}</h2>
      {#if flow.force}
        <p>不运行它的卸载程序，直接扫描它留下的文件和注册表。扫描结果由你确认后才会清理。</p>
        {#if flow.running.length > 0}
          <p class="warn">下面这些程序正在运行，扫描前会先结束它们（未保存的内容会丢失）：</p>
          <ul class="procs">
            {#each flow.running as r (r.path)}
              <li>
                <AppIcon name={r.name} src={r.icon ?? undefined} size={16} />
                <span class="pn">{r.name}{r.pids.length > 1 ? ` ×${r.pids.length}` : ""}</span>
                <span class="pp mono" title={r.path}>{r.path}</span>
              </li>
            {/each}
          </ul>
        {/if}
      {:else if flow.appx}
        <p>会为当前用户移除这个商店应用包，结束后扫描残留，由你确认后才会清理。应用包本身移除后不能从卸载历史还原，需要时可以从商店重新安装。</p>
      {:else}
        <p>会运行它自己的卸载程序。结束后扫描残留，由你确认后才会清理。</p>
        {#if flow.commandLine}<p class="mono cmd">{flow.commandLine}</p>{/if}
      {/if}
      <label class="chk">
        <input type="checkbox" bind:checked={flow.makeRestorePoint} />
        先创建系统还原点
      </label>
      <div class="acts end">
        <button class="btn" onclick={finish}>取消</button>
        <button class="btn p" onclick={confirm}>{flow.force ? (flow.running.length > 0 ? "结束程序并扫描残留" : "扫描残留") : "开始卸载"}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--white); }
  .head { height: 56px; display: flex; align-items: center; padding: 0 20px; border-bottom: 1px solid var(--line); flex-shrink: 0; }
  .head h1 { font-size: 15px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .empty { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 4px; color: var(--dim); }

  .steps { display: flex; gap: 28px; padding: 0 20px; height: 42px; align-items: center; border-bottom: 1px solid var(--line); font-size: 12.5px; color: var(--faint); flex-shrink: 0; }
  .steps .done { color: var(--dim); }
  .steps .cur { color: var(--text); font-weight: 600; }
  .steps .skip { color: var(--faint); font-weight: 400; }

  .body { flex: 1; overflow: auto; padding-bottom: 20px; }
  .state { padding: 28px 20px; max-width: 620px; }
  .state h2 { font-size: 15px; font-weight: 600; margin-bottom: 6px; }
  .state p { font-size: 12.5px; margin-top: 4px; line-height: 1.6; }
  .note { color: var(--dim); margin-bottom: 14px; }
  .cmd { margin-top: 10px !important; padding: 8px 10px; background: var(--bg); border: 1px solid var(--line); border-radius: 6px; word-break: break-all; user-select: text; }
  .acts { display: flex; gap: 8px; margin-top: 18px; }
  .acts.end { justify-content: flex-end; }
  .err { color: var(--red); font-size: 12.5px; }

  .summary { padding: 18px 20px 6px; }
  .summary h2 { font-size: 15px; font-weight: 600; }
  .summary p { color: var(--dim); font-size: 12.5px; margin-top: 2px; }
  .summary .err { margin-top: 6px; }
  .group { padding: 0 20px; }
  .gh { display: flex; align-items: center; gap: 10px; height: 40px; margin-top: 10px; font-weight: 600; font-size: 12.5px; border-bottom: 1px solid var(--line); }
  .gh .r { margin-left: auto; font-weight: 400; color: var(--dim); }
  .row { display: flex; align-items: center; gap: 12px; height: 38px; border-bottom: 1px solid var(--line2); font-size: 12.5px; }
  .row .mono { flex: 1; min-width: 0; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row.blocked .mono { color: var(--faint); }
  .row .why { width: 200px; color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row .why.wide { width: 260px; }
  .row .r { width: 70px; text-align: right; }
  .lvl { width: 16px; color: var(--faint); font-size: 12px; }
  .st { width: 70px; color: var(--dim); flex-shrink: 0; }

  .cb { width: 15px; height: 15px; padding: 0; border: 1px solid var(--cbline); border-radius: 3px; background: var(--white); flex-shrink: 0; display: grid; place-items: center; cursor: pointer; }
  .cb:disabled { opacity: .4; cursor: default; }
  .cb.on, .cb.mix { background: var(--accent); border-color: var(--accent); }
  .cb.on::after { content: ""; width: 7px; height: 4px; border: 1.6px solid #fff; border-top: 0; border-right: 0; transform: rotate(-45deg) translate(1px, -1px); }
  .cb.mix::after { content: ""; width: 7px; height: 1.6px; background: #fff; }

  .bottom { display: flex; align-items: center; gap: 10px; padding: 12px 20px; border-top: 1px solid var(--line); background: var(--white); font-size: 12.5px; flex-shrink: 0; }
  .bottom .sp { flex: 1; }

  .scrim { position: fixed; inset: 0; background: rgb(0 0 0 / .28); display: grid; place-items: center; z-index: 50; }
  .dialog { width: 440px; max-width: calc(100vw - 32px); background: var(--white); border: 1px solid var(--line); border-radius: 10px; padding: 20px; box-shadow: 0 12px 40px rgb(0 0 0 / .18); }
  .dialog h2 { font-size: 15px; font-weight: 600; margin-bottom: 8px; word-break: break-word; }
  .dialog p { font-size: 12.5px; color: var(--dim); line-height: 1.6; }
  .dialog .warn { color: var(--text); margin-top: 10px; }
  .procs { list-style: none; margin: 6px 0 0; padding: 0; max-height: 160px; overflow: auto; border: 1px solid var(--line2); border-radius: 6px; }
  .procs li { display: flex; align-items: center; gap: 8px; padding: 6px 10px; font-size: 12.5px; border-bottom: 1px solid var(--line2); min-width: 0; }
  .procs li:last-child { border-bottom: 0; }
  .procs .pn { flex-shrink: 0; max-width: 45%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .procs .pp { flex: 1; min-width: 0; color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chk { display: flex; align-items: center; gap: 8px; margin-top: 14px; font-size: 12.5px; accent-color: var(--accent); }
</style>
