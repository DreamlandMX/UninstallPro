<script lang="ts">
  // 强制卸载：列表外的程序。选 exe / 快捷方式、文件夹或正在运行的程序 → 认出它 → 走「强制删除」流程
  import { onMount, tick } from "svelte";
  import {
    listProcesses, pickPath, resolveForced,
    type ForceInput, type ForcedTarget, type ProcInfo,
  } from "./api";
  import { mainAction } from "./actions";
  import AppIcon from "./AppIcon.svelte";
  import { batchActive } from "./batch.svelte";
  import { flow, start, startForced } from "./flow.svelte";
  import { store } from "./inventory.svelte";

  let { onclose }: { onclose: () => void } = $props();

  type Src = "file" | "folder" | "process";
  const TABS: { id: Src; label: string }[] = [
    { id: "file", label: "程序文件或快捷方式" },
    { id: "folder", label: "安装文件夹" },
    { id: "process", label: "正在运行的程序" },
  ];

  let src = $state<Src>("file");
  let path = $state("");
  let input = $state.raw<ForceInput | null>(null);
  /** 每次识别加一：慢的结果回来时用户可能已经换了选择 */
  let seq = 0;
  let target = $state<ForcedTarget | null>(null);
  let error = $state<string | null>(null);
  let resolving = $state(false);
  let picking = $state(false);

  let procs = $state<ProcInfo[] | null>(null);
  let procErr = $state<string | null>(null);
  let filter = $state("");
  const shown = $derived(
    (procs ?? []).filter((p) => !filter || `${p.name} ${p.path}`.toLowerCase().includes(filter.toLowerCase())),
  );
  let chosenPid = $state<number | null>(null);

  const busyOther = $derived(flow.phase !== "idle" || batchActive());
  const matchedProgram = $derived(target?.matched ? store.programs.find((p) => p.id === target!.matched!.id) : undefined);

  let dlg: HTMLDivElement | undefined = $state();
  onMount(async () => {
    await tick();
    dlg?.querySelector<HTMLElement>("[data-first]")?.focus();
  });

  function setSrc(s: Src) {
    if (s === src) return;
    src = s;
    path = "";
    clear();
    if (s === "process" && procs === null) void loadProcs();
  }
  function clear() {
    seq++;
    resolving = false;
    input = null;
    target = null;
    error = null;
    chosenPid = null;
  }

  async function loadProcs() {
    procErr = null;
    procs = null;
    try {
      procs = await listProcesses();
    } catch (e) {
      procErr = String(e);
      procs = [];
    }
  }

  async function resolve(i: ForceInput) {
    const my = ++seq;
    input = i;
    target = null;
    error = null;
    resolving = true;
    try {
      const t = await resolveForced(i);
      if (my === seq) target = t;
    } catch (e) {
      if (my === seq) error = String(e);
    } finally {
      if (my === seq) resolving = false;
    }
  }

  async function browse() {
    picking = true;
    try {
      const p = await pickPath(src === "folder");
      if (p) {
        path = p;
        await resolve({ kind: src === "folder" ? "folder" : "file", path: p });
      }
    } catch (e) {
      error = String(e);
    } finally {
      picking = false;
    }
  }

  function submitPath() {
    const p = path.trim().replace(/^"(.*)"$/, "$1");
    if (!p) return clear();
    if (input && input.kind !== "process" && input.path === p) return;
    void resolve({ kind: src === "folder" ? "folder" : "file", path: p });
  }

  function choose(p: ProcInfo) {
    chosenPid = p.pids[0];
    void resolve({ kind: "process", pid: p.pids[0] });
  }

  function next() {
    if (!input || !target || target.matched || busyOther) return;
    void startForced(input, target.name);
    onclose();
  }
  function useNormal() {
    if (!matchedProgram) return;
    const act = mainAction(matchedProgram, busyOther);
    if (act.disabled) return;
    void start(matchedProgram, act.force);
    onclose();
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="scrim" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="dialog" bind:this={dlg} role="dialog" aria-modal="true" aria-labelledby="fd-t">
    <h2 id="fd-t">强制卸载</h2>
    <p class="intro">适合不在程序列表里的软件：卸载项被删掉了、绿色软件、装坏了的。选它的程序文件、安装文件夹，或者正在运行的它；扫描出来的东西由你确认后才清理。</p>

    <div class="seg" role="tablist" aria-label="从哪里找">
      {#each TABS as t, i}
        <button role="tab" aria-selected={src === t.id} class:on={src === t.id} data-first={i === 0 ? "" : undefined} onclick={() => setSrc(t.id)}>{t.label}</button>
      {/each}
    </div>

    {#if src !== "process"}
      <div class="pick">
        <input
          class="path"
          bind:value={path}
          placeholder={src === "folder" ? "例如 D:\\Apps\\SomeTool" : "例如 D:\\Apps\\SomeTool\\tool.exe 或桌面上的快捷方式"}
          spellcheck="false"
          aria-label={src === "folder" ? "安装文件夹的路径" : "程序文件或快捷方式的路径"}
          onkeydown={(e) => e.key === "Enter" && submitPath()}
          onblur={submitPath}
        />
        <button class="btn" disabled={picking} onclick={browse}>浏览…</button>
      </div>
    {:else}
      <div class="plist">
        <input class="path" bind:value={filter} placeholder="按名称或路径筛选" spellcheck="false" aria-label="筛选正在运行的程序" />
        <div class="rows" role="listbox" aria-label="正在运行的程序">
          {#if procs === null}
            <p class="hint">正在读取正在运行的程序…</p>
          {:else if procErr}
            <p class="hint err">{procErr}</p>
          {:else if shown.length === 0}
            <p class="hint">{filter ? "没有匹配的程序" : "没有可以选的程序（系统进程不列出）"}</p>
          {:else}
            {#each shown as p (p.path)}
              <button role="option" aria-selected={chosenPid != null && p.pids.includes(chosenPid)} class="prow" class:on={chosenPid != null && p.pids.includes(chosenPid)} onclick={() => choose(p)} title={p.path}>
                <AppIcon name={p.name} src={p.icon ?? undefined} size={16} />
                <span class="pn">{p.name}</span>
                <span class="pp">{p.path}</span>
              </button>
            {/each}
          {/if}
        </div>
        <button class="link" onclick={loadProcs} disabled={procs === null}>刷新列表</button>
      </div>
    {/if}

    <div class="result" aria-live="polite">
      {#if resolving}
        <p class="hint">正在识别…</p>
      {:else if error}
        <p class="err">{error}</p>
      {:else if target?.matched}
        <div class="card">
          <p><b>这是「{target.matched.name}」的文件。</b>它在程序列表里，用它自己的卸载更干净。</p>
        </div>
      {:else if target}
        <div class="card">
          <div class="who">
            <span class="nm">{target.name}</span>
            {#if target.publisher || target.version}<span class="dim">{[target.publisher, target.version].filter(Boolean).join(" · ")}</span>{/if}
          </div>
          <div class="kv"><span class="k">要清理的文件夹</span><span class="mono v" title={target.dir}>{target.dir}</span></div>
          <p class="dim small">还会按名称和发布者查找它在 AppData、注册表、开始菜单里留下的东西。{target.running.length > 0 ? `它有 ${target.running.length} 个程序正在运行，下一步会请你确认后结束。` : ""}</p>
        </div>
      {/if}
    </div>

    <div class="acts">
      {#if busyOther}<span class="dim small">已经有一个卸载在进行</span>{/if}
      <span class="sp"></span>
      <button class="btn" onclick={onclose}>取消</button>
      {#if target?.matched}
        <button class="btn p" disabled={!matchedProgram || busyOther} onclick={useNormal}>
          {matchedProgram ? `${mainAction(matchedProgram, false).label} ${target.matched.name}` : "在列表里找不到它，请刷新"}
        </button>
      {:else}
        <button class="btn p" disabled={!target || resolving || busyOther} onclick={next}>下一步</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; background: rgb(0 0 0 / .28); display: grid; place-items: center; z-index: 50; padding: 16px; }
  .dialog { width: min(560px, calc(100vw - 32px)); max-height: calc(100vh - 32px); display: flex; flex-direction: column; background: var(--white); border: 1px solid var(--line); border-radius: 10px; padding: 20px; box-shadow: 0 12px 40px rgb(0 0 0 / .18); }
  h2 { font-size: 15px; font-weight: 600; margin-bottom: 6px; }
  .intro { font-size: 12.5px; color: var(--dim); line-height: 1.6; }

  .seg { display: flex; gap: 2px; padding: 2px; margin-top: 14px; border-radius: 7px; background: var(--track); }
  .seg button { flex: 1; height: 30px; border: 0; border-radius: 5px; background: none; color: var(--dim); font: inherit; font-size: 13px; cursor: pointer; white-space: nowrap; }
  .seg button:hover { color: var(--text); }
  .seg button.on { background: var(--white); color: var(--text); font-weight: 600; box-shadow: 0 1px 2px rgb(0 0 0 / .08); }
  .seg button:focus-visible, .prow:focus-visible, .link:focus-visible, .path:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }

  .pick { display: flex; gap: 8px; margin-top: 12px; }
  .path { flex: 1; min-width: 0; height: 32px; padding: 0 10px; border: 1px solid var(--line); border-radius: 6px; background: var(--white); color: var(--text); font: 13px Consolas, monospace; }
  .path::placeholder { color: var(--faint); font-family: inherit; }

  .plist { margin-top: 12px; display: flex; flex-direction: column; gap: 6px; min-height: 0; }
  .plist .path { flex: none; font-family: inherit; }
  .rows { height: 220px; overflow: auto; border: 1px solid var(--line); border-radius: 6px; }
  .prow { display: flex; align-items: center; gap: 8px; width: 100%; height: 34px; padding: 0 10px; border: 0; border-bottom: 1px solid var(--line2); background: none; color: var(--text); font: inherit; font-size: 13px; text-align: left; cursor: pointer; }
  .prow:hover { background: var(--rowhover); }
  .prow.on { background: var(--rowon); }
  .prow .pn { flex-shrink: 0; max-width: 40%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .prow .pp { flex: 1; min-width: 0; color: var(--faint); font: 12px Consolas, monospace; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .link { align-self: flex-start; border: 0; background: none; padding: 2px 0; color: var(--accent); font: inherit; font-size: 13px; cursor: pointer; }
  .link:hover { text-decoration: underline; }
  .link:disabled { color: var(--faint); cursor: default; text-decoration: none; }

  .result { min-height: 56px; margin-top: 14px; font-size: 13px; }
  .hint { color: var(--faint); font-size: 13px; padding: 10px; }
  .err { color: var(--red); font-size: 13px; line-height: 1.6; }
  .card { border: 1px solid var(--line); border-radius: 8px; padding: 12px 14px; background: var(--sunk); line-height: 1.6; }
  .who { display: flex; align-items: baseline; gap: 10px; flex-wrap: wrap; margin-bottom: 6px; }
  .nm { font-weight: 600; font-size: 14px; }
  .kv { display: flex; gap: 10px; align-items: baseline; min-width: 0; }
  .k { color: var(--dim); flex-shrink: 0; }
  .v { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12.5px; color: var(--text); user-select: text; }
  .small { font-size: 12.5px; margin-top: 6px; }

  .acts { display: flex; align-items: center; gap: 8px; margin-top: 16px; }
  .sp { flex: 1; }

  @media (max-width: 560px) {
    .seg button { font-size: 12.5px; }
    .seg { flex-wrap: wrap; }
  }
  @media (prefers-reduced-motion: reduce) {
    * { transition: none !important; }
  }
</style>
