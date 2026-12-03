<script lang="ts">
  import { t } from "./i18n.svelte";
  // 安装追踪：选安装包 → 记录安装前状态 → 运行安装包 → 记录安装后状态并对比 → 选程序、核对后保存。
  // 以后卸载这个程序时，记录里还在的东西会作为残留列出来。
  import { onMount, tick } from "svelte";
  import {
    pickInstaller, traceBegin, traceCancel, traceDoneEarly, traceFinish, traceRun, traceSave,
    type LeftoverKind, type Program, type TraceItem, type TraceResult,
  } from "./api";
  import { batchActive } from "./batch.svelte";
  import { flow } from "./flow.svelte";
  import { refresh } from "./inventory.svelte";
  import { loadTraces } from "./trace.svelte";

  let { onclose }: { onclose: () => void } = $props();

  type Step = "pick" | "before" | "installing" | "after" | "result" | "none" | "saved";
  let step = $state<Step>("pick");
  let path = $state("");
  let picking = $state(false);
  let error = $state<string | null>(null);
  let long = $state(false);
  let ending = $state(false);
  let outcome = $state<"exited" | "early" | null>(null);
  let exitCode = $state<number | null>(null);

  let result = $state.raw<TraceResult | null>(null);
  let chosen = $state<string | null>(null);
  let unchecked = $state<Set<number>>(new Set());
  let collapsed = $state<Set<LeftoverKind>>(new Set());
  let saving = $state(false);
  let savedName = $state("");
  let savedCount = $state(0);

  const busyOther = $derived(flow.phase !== "idle" || batchActive());
  /** 会话还在后端（关对话框时要取消） */
  const live = $derived(step === "before" || step === "installing" || step === "after" || step === "result");

  const GROUPS = $derived<{ kind: LeftoverKind; label: string }[]>([
    { kind: "dir", label: t("文件夹", "Folders") },
    { kind: "file", label: t("文件和快捷方式", "Files and shortcuts") },
    { kind: "regKey", label: t("注册表键", "Registry keys") },
    { kind: "regValue", label: t("开机自启", "Startup") },
    { kind: "service", label: t("服务和驱动", "Services and drivers") },
    { kind: "task", label: t("计划任务", "Scheduled tasks") },
  ]);

  const chosenProgram = $derived(result?.programs.find((p) => p.id === chosen) ?? null);
  const others = $derived(result?.programs.filter((p) => p.id !== chosen) ?? []);
  /** 属于这次一起装上的其他程序的东西不算进来 */
  const visible = $derived((result?.items ?? []).filter((it) => !it.owner || it.owner === chosen));
  const groups = $derived(
    GROUPS.map((g) => ({ ...g, items: visible.filter((it) => it.kind === g.kind) })).filter((g) => g.items.length > 0),
  );
  const keptCount = $derived(visible.filter((it) => !unchecked.has(it.id)).length);

  let dlg: HTMLDivElement | undefined = $state();
  async function focusFirst() {
    await tick();
    dlg?.querySelector<HTMLElement>("[data-first]")?.focus();
  }
  onMount(focusFirst);

  async function browse() {
    picking = true;
    error = null;
    try {
      const p = await pickInstaller();
      if (p) path = p;
    } catch (e) {
      error = String(e);
    } finally {
      picking = false;
    }
  }

  async function begin() {
    const p = path.trim().replace(/^"(.*)"$/, "$1");
    if (!p || busyOther) return;
    error = null;
    step = "before";
    try {
      await traceBegin(p);
    } catch (e) {
      error = String(e);
      step = "pick";
      void focusFirst();
      return;
    }
    if (step !== "before") return; // 记录期间取消了
    step = "installing";
    long = false;
    ending = false;
    void focusFirst();
    let r;
    try {
      r = await traceRun(() => (long = true));
    } catch (e) {
      error = String(e);
      step = "pick";
      void focusFirst();
      return;
    }
    if (r.outcome === "cancelled") {
      onclose();
      return;
    }
    outcome = r.outcome;
    exitCode = r.exitCode;
    await finish();
  }

  async function finish() {
    step = "after";
    try {
      const res = await traceFinish();
      result = res;
      unchecked = new Set();
      if (res.programs.length === 0) {
        step = "none";
        await traceCancel();
      } else {
        chosen = res.suggested ?? res.programs[0].id;
        step = "result";
      }
      void refresh();
    } catch (e) {
      error = String(e);
      step = "none";
      await traceCancel().catch(() => {});
    }
    void focusFirst();
  }

  async function doneEarly() {
    ending = true;
    await traceDoneEarly();
  }

  async function cancel() {
    if (live) await traceCancel().catch(() => {});
    onclose();
  }

  function toggle(id: number) {
    const s = new Set(unchecked);
    if (s.has(id)) s.delete(id);
    else s.add(id);
    unchecked = s;
  }
  function toggleGroup(items: TraceItem[]) {
    const s = new Set(unchecked);
    const allOn = items.every((it) => !s.has(it.id));
    for (const it of items) {
      if (allOn) s.add(it.id);
      else s.delete(it.id);
    }
    unchecked = s;
  }
  function toggleCollapse(k: LeftoverKind) {
    const s = new Set(collapsed);
    if (s.has(k)) s.delete(k);
    else s.add(k);
    collapsed = s;
  }

  async function save() {
    if (!chosenProgram || saving) return;
    saving = true;
    error = null;
    try {
      await traceSave(chosenProgram.id, [...unchecked]);
      savedName = chosenProgram.name;
      savedCount = keptCount;
      step = "saved";
      void refresh();
      void loadTraces();
      void focusFirst();
    } catch (e) {
      error = String(e);
    } finally {
      saving = false;
    }
  }

  function label(it: TraceItem): string {
    if (it.kind === "regValue") return `${it.value ?? it.name ?? ""}`;
    if (it.kind === "service" || it.kind === "task") return it.name ?? it.target;
    return it.target;
  }
  function sub(it: TraceItem): string | null {
    if (it.kind === "regValue") return it.target;
    if (it.kind === "service") return it.driver ? t("驱动", "Driver") : null;
    return null;
  }
  /** 卸载时默认不勾选、要你确认的项 */
  function careful(it: TraceItem): boolean {
    return (it.kind === "regKey" && /^HKCR\\/i.test(it.target)) || (it.kind === "service" && it.driver);
  }
  function pubOf(p: Program): string {
    return [p.publisher, p.version].filter(Boolean).join(" · ");
  }

  function onKey(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    e.preventDefault();
    // 安装进行中和记录状态时不响应 Esc，避免误关
    if (step === "pick" || step === "result" || step === "none" || step === "saved") void cancel();
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="scrim">
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="trace-title" bind:this={dlg}>
    <h2 id="trace-title">{t("追踪安装", "Trace an install")}</h2>

    {#if step === "pick"}
      <p class="intro">
        {t("在安装前后各记录一次系统状态，记下这个安装包放进来的文件夹、注册表、服务、计划任务和开机自启。以后卸载它时，这些东西会一项不漏地列出来。", "Records the system before and after installing, noting the folders, registry entries, services, scheduled tasks and startup items the installer adds. When you uninstall it later, every one of them is listed.")}
      </p>
      <div class="pick">
        <input
          class="path"
          data-first
          bind:value={path}
          placeholder={t("安装包的路径，例如 D:\\Downloads\\setup.exe", "Installer path, e.g. D:\\Downloads\\setup.exe")}
          spellcheck="false"
          aria-label={t("安装包的路径", "Installer path")}
          onkeydown={(e) => e.key === "Enter" && begin()}
        />
        <button class="btn" disabled={picking} onclick={browse}>{t("浏览…", "Browse…")}</button>
      </div>
      <p class="dim small">{t("支持 .exe 和 .msi。追踪期间请不要同时安装或卸载别的软件，否则它们的改动也会被记进来。", "Supports .exe and .msi. Don't install or uninstall other software while tracing, or their changes get recorded too.")}</p>
      {#if error}<p class="err">{error}</p>{/if}
      <div class="acts">
        {#if busyOther}<span class="dim small">{t("有一个卸载在进行，完成后才能追踪", "An uninstall is in progress; you can trace once it finishes")}</span>{/if}
        <span class="sp"></span>
        <button class="btn" onclick={cancel}>{t("取消", "Cancel")}</button>
        <button class="btn p" disabled={!path.trim() || busyOther} onclick={begin}>{t("开始追踪", "Start tracing")}</button>
      </div>
    {:else if step === "before"}
      <div class="wait" role="status"><span class="spin" aria-hidden="true"></span>{t("正在记录安装前的状态，几秒钟…", "Recording the state before installing, a few seconds…")}</div>
      <div class="acts"><span class="sp"></span><button class="btn" data-first onclick={cancel}>{t("取消追踪", "Cancel tracing")}</button></div>
    {:else if step === "installing"}
      <div class="card" role="status">
        <p><b>{t("安装包已经打开，请照常完成安装。", "The installer is open. Finish installing as usual.")}</b></p>
        <p class="mono v" title={path}>{path}</p>
        <p class="dim small">{t("安装包关掉后会自动进入下一步。如果它装完后自己打开了软件，或者一直没退出，点「已经装完了」。", "The next step starts when the installer closes. If it opens the software afterwards or never exits, click Finished installing.")}</p>
      </div>
      {#if long}
        <p class="note" role="alert">{t("安装已经超过 10 分钟。如果其实已经装完，点「已经装完了」；如果安装包卡住了，可以取消追踪后自己关掉它。", "Installing has taken over 10 minutes. If it's actually done, click Finished installing. If the installer is stuck, cancel tracing and close it yourself.")}</p>
      {/if}
      <div class="acts">
        {#if ending}<span class="busy small">{t("正在结束等待…", "Finishing up…")}</span>{/if}
        <span class="sp"></span>
        <button class="btn" disabled={ending} onclick={cancel} title={t("不保存记录；安装包不会被关掉", "Nothing is saved; the installer stays open")}>{t("取消追踪", "Cancel tracing")}</button>
        <button class="btn p" data-first disabled={ending} onclick={doneEarly}>{t("已经装完了", "Finished installing")}</button>
      </div>
    {:else if step === "after"}
      <div class="wait" role="status"><span class="spin" aria-hidden="true"></span>{t("正在记录安装后的变化…", "Recording what changed…")}</div>
    {:else if step === "none"}
      <div class="card">
        {#if error}
          <p class="err">{error}</p>
        {:else}
          <p><b>{t("没有发现新装上的程序，这次不保存记录。", "No newly installed program was found, so nothing is saved.")}</b></p>
          <p class="dim small">
            {outcome === "early"
              ? t("可能安装还没真正完成。", "The install may not have actually finished.")
              : exitCode != null && exitCode !== 0
                ? t(`安装包以代码 ${exitCode} 退出，可能安装失败或被取消了。`, `The installer exited with code ${exitCode}; the install may have failed or been canceled.`)
                : t("可能安装被取消了，或者它是免安装软件，或者它只给你更新了已有的程序。", "The install may have been canceled, the software may be portable, or it only updated a program you already had.")}
            {t("记录要挂在程序列表里的某个程序上，所以没有新程序就没法保存。", "A record has to belong to a program in the list, so without a new program it can't be saved.")}
          </p>
        {/if}
      </div>
      <div class="acts"><span class="sp"></span><button class="btn p" data-first onclick={onclose}>{t("关闭", "Close")}</button></div>
    {:else if step === "result" && result}
      {#if result.programs.length > 1}
        <p class="intro">{t(`这次装上了 ${result.programs.length} 个程序。记录给哪一个？`, `${result.programs.length} programs were installed. Which one gets the record?`)}</p>
        <div class="progs" role="radiogroup" aria-label={t("记录给哪个程序", "Program for the record")}>
          {#each result.programs as p, i (p.id)}
            <label class="prog" class:on={chosen === p.id}>
              <input type="radio" name="trace-prog" value={p.id} bind:group={chosen} data-first={i === 0 ? "" : undefined} />
              <span class="pn">{p.name}</span>
              {#if pubOf(p)}<span class="dim small1">{pubOf(p)}</span>{/if}
            </label>
          {/each}
        </div>
      {:else}
        <p class="intro">{t("装上了 ", "Installed ")}<b>{chosenProgram?.name}</b>{chosenProgram && pubOf(chosenProgram) ? t(`（${pubOf(chosenProgram)}）`, ` (${pubOf(chosenProgram)})`) : ""}{t("。下面是这次安装放进来的东西，不想记的可以去掉勾选。", ". Below is what this install added; clear anything you don't want recorded.")}</p>
      {/if}
      {#if others.length > 0}
        <p class="dim small">{t(`这次还顺带装上了：${others.map((o) => o.name).join("、")}。它们安装目录里的东西不算进来。`, `Also installed: ${others.map((o) => o.name).join(", ")}. Files in their install folders aren't included.`)}</p>
      {/if}

      <div class="items" aria-label={t("这次安装放进来的东西", "What this install added")}>
        {#if groups.length === 0}
          <p class="hint">{t("没有发现它放进来的东西（安装目录以外）。", "Nothing was added outside its install folder.")}</p>
        {/if}
        {#each groups as g (g.kind)}
          {@const on = g.items.filter((it) => !unchecked.has(it.id)).length}
          <div class="grp">
            <div class="gh">
              <input
                type="checkbox"
                checked={on === g.items.length}
                indeterminate={on > 0 && on < g.items.length}
                onchange={() => toggleGroup(g.items)}
                aria-label={t(`${g.label}全选`, `Select all: ${g.label}`)}
              />
              <button class="gt" aria-expanded={!collapsed.has(g.kind)} onclick={() => toggleCollapse(g.kind)}>
                <span class="chev" class:open={!collapsed.has(g.kind)} aria-hidden="true"></span>
                {g.label}<span class="dim">{on === g.items.length ? g.items.length : `${on} / ${g.items.length}`}</span>
              </button>
            </div>
            {#if !collapsed.has(g.kind)}
              {#each g.items as it (it.id)}
                <label class="row">
                  <input type="checkbox" checked={!unchecked.has(it.id)} onchange={() => toggle(it.id)} />
                  <span class="rv">
                    <span class="mono t" title={it.target}>{label(it)}</span>
                    {#if sub(it)}<span class="faint s" title={sub(it)}>{sub(it)}</span>{/if}
                  </span>
                  {#if careful(it)}<span class="tag" title={t("卸载时默认不勾选，需要你确认", "Not selected by default when uninstalling; you confirm it")}>{t("需确认", "Confirm")}</span>{/if}
                </label>
              {/each}
            {/if}
          </div>
        {/each}
      </div>
      {#if error}<p class="err">{error}</p>{/if}
      <div class="acts">
        <span class="dim small">{t(`将记录 ${keptCount} 项`, `${keptCount} ${keptCount === 1 ? "item" : "items"} will be recorded`)}</span>
        <span class="sp"></span>
        <button class="btn" onclick={cancel}>{t("不保存", "Don't save")}</button>
        <button class="btn p" disabled={!chosenProgram || saving} onclick={save}>{saving ? t("正在保存…", "Saving…") : t("保存记录", "Save record")}</button>
      </div>
    {:else if step === "saved"}
      <div class="card">
        <p><b>{t(`已经为「${savedName}」保存了安装记录（${savedCount} 项）。`, `Saved an install record for "${savedName}" (${savedCount} ${savedCount === 1 ? "item" : "items"}).`)}</b></p>
        <p class="dim small">{t("以后卸载它时，记录里还在的东西会作为残留列出来，标着「安装时记录」。记录只用一次，清理后就不再使用。", "When you uninstall it, anything from the record that's still there is listed as a leftover, marked Recorded at install. A record is used once and discarded after cleaning.")}</p>
      </div>
      <div class="acts"><span class="sp"></span><button class="btn p" data-first onclick={onclose}>{t("完成", "Done")}</button></div>
    {/if}
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; background: rgb(0 0 0 / .28); display: grid; place-items: center; z-index: 50; padding: 16px; }
  .dialog { width: min(600px, calc(100vw - 32px)); max-height: calc(100vh - 32px); display: flex; flex-direction: column; background: var(--white); border: 1px solid var(--line); border-radius: 10px; padding: 20px; box-shadow: 0 12px 40px rgb(0 0 0 / .18); }
  h2 { font-size: 15px; font-weight: 600; margin-bottom: 6px; }
  .intro { font-size: 13px; color: var(--dim); line-height: 1.6; }
  .intro b { color: var(--text); }

  .pick { display: flex; gap: 8px; margin-top: 14px; }
  .path { flex: 1; min-width: 0; height: 32px; padding: 0 10px; border: 1px solid var(--line); border-radius: 6px; background: var(--white); color: var(--text); font: 13px Consolas, monospace; }
  .path::placeholder { color: var(--faint); font-family: inherit; }
  .path:focus-visible, .gt:focus-visible, input[type="checkbox"]:focus-visible, input[type="radio"]:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }

  .small { font-size: 12.5px; margin-top: 8px; line-height: 1.6; }
  .small1 { font-size: 12.5px; }
  .err { color: var(--red); font-size: 13px; line-height: 1.6; margin-top: 10px; }
  .busy { color: var(--accent); }
  .hint { color: var(--faint); font-size: 13px; padding: 10px; }
  .note { margin-top: 10px; padding: 10px 12px; border-radius: 8px; background: var(--sunk); border: 1px solid var(--line); font-size: 13px; line-height: 1.6; }

  .wait { display: flex; align-items: center; gap: 10px; min-height: 64px; font-size: 13px; color: var(--dim); }
  .spin { width: 14px; height: 14px; border-radius: 50%; border: 2px solid var(--line); border-top-color: var(--accent); animation: spin .8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }

  .card { margin-top: 12px; border: 1px solid var(--line); border-radius: 8px; padding: 12px 14px; background: var(--sunk); font-size: 13px; line-height: 1.6; }
  .v { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12.5px; user-select: text; margin-top: 2px; }

  .progs { display: flex; flex-direction: column; gap: 4px; margin-top: 10px; }
  .prog { display: flex; align-items: center; gap: 8px; min-height: 34px; padding: 0 10px; border: 1px solid var(--line); border-radius: 6px; font-size: 13px; cursor: pointer; }
  .prog:hover { background: var(--rowhover); }
  .prog.on { background: var(--rowon); border-color: var(--accent); }
  .prog .pn { font-weight: 600; }
  input[type="radio"], input[type="checkbox"] { accent-color: var(--accent); margin: 0; flex-shrink: 0; }

  .items { margin-top: 12px; min-height: 0; max-height: 320px; overflow: auto; border: 1px solid var(--line); border-radius: 6px; }
  .grp + .grp { border-top: 1px solid var(--line); }
  .gh { display: flex; align-items: center; gap: 8px; height: 34px; padding: 0 10px; background: var(--sunk); position: sticky; top: 0; z-index: 1; }
  .gt { display: flex; align-items: center; gap: 8px; flex: 1; height: 100%; border: 0; background: none; color: var(--text); font: inherit; font-size: 13px; font-weight: 600; text-align: left; cursor: pointer; }
  .gt .dim { font-weight: 400; }
  .chev { width: 6px; height: 6px; border-right: 1.5px solid var(--dim); border-bottom: 1.5px solid var(--dim); transform: rotate(-45deg); transition: transform .15s; }
  .chev.open { transform: rotate(45deg); }
  .row { display: flex; align-items: center; gap: 8px; min-height: 32px; padding: 4px 10px 4px 28px; border-top: 1px solid var(--line2); cursor: pointer; }
  .row:hover { background: var(--rowhover); }
  .rv { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .t { font-size: 12.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; user-select: text; }
  .s { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tag { flex-shrink: 0; font-size: 12px; padding: 1px 6px; border-radius: 4px; color: var(--dim); background: var(--track); }

  .acts { display: flex; align-items: center; gap: 8px; margin-top: 16px; }
  .acts .small { margin-top: 0; }
  .sp { flex: 1; }

  @media (prefers-reduced-motion: reduce) {
    * { transition: none !important; }
    .spin { animation-duration: 2.4s; }
  }
</style>
