<script lang="ts">
  import { t } from "./i18n.svelte";
  import { onMount } from "svelte";
  import { cliHint, dismissCliHint, type CliHint, type Confidence, type Leftover } from "./api";
  import DeleteModePicker from "./DeleteModePicker.svelte";
  import Rec from "./Rec.svelte";
  import { ui } from "./flow.svelte";
  import { clean, orphans, scan } from "./orphanscan.svelte";
  import { prefs } from "./prefs.svelte";

  // 每组配一个建议和一句白话，让不熟悉的人也知道能不能删
  const GROUPS = $derived<{ id: Confidence; title: string; rec: "ok" | "mid" | "no"; note: string }[]>([
    {
      id: "high", title: t("程序已经整个不在了", "The program is gone entirely"), rec: "ok",
      note: t(
        "它要启动的程序文件和所在的文件夹都已经不存在，留着只会在开机或定时运行时报错。删掉没有任何影响。",
        "Both the program it starts and its folder no longer exist, so it only causes errors at startup or on schedule. Removing it has no side effects.",
      ),
    },
    {
      id: "medium", title: t("程序文件没了，文件夹还在", "Program file gone, folder still there"), rec: "mid",
      note: t(
        "多半是卸载没卸干净；也可能是程序正在升级、换了文件名。如果你认得出是已经卸载的软件，可以放心删。",
        "Most likely an incomplete uninstall, but the program could be mid-update or have renamed its file. If you recognize it as uninstalled software, it's safe to remove.",
      ),
    },
    {
      id: "low", title: t("驱动，或位于 Windows 系统目录", "Drivers, or inside the Windows folder"), rec: "no",
      note: t(
        "驱动和系统组件可能只是暂时找不到文件，误删可能导致硬件或系统功能出问题。不确定就别勾。",
        "Drivers and system components may only be missing their files temporarily, and removing them by mistake can break hardware or Windows features. Leave them unless you're sure.",
      ),
    },
  ]);

  let now = $state(Date.now());
  // 命令行卸载过程序：它留下的服务和计划任务要重新扫描才看得到
  let hint = $state<CliHint | null>(null);
  onMount(() => {
    void cliHint().then((h) => (hint = h)).catch(() => {});
    if (orphans.scannedAt === null && !orphans.scanning) void scan();
    const timer = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(timer);
  });

  const groups = $derived(
    GROUPS.map((g) => ({ ...g, items: orphans.items.filter((x) => x.confidence === g.id) })).filter((g) => g.items.length > 0),
  );
  const sel = $derived(new Set(orphans.selected));
  const selItems = $derived(orphans.items.filter((x) => sel.has(x.id)));
  const busy = $derived(orphans.scanning || orphans.cleaning);

  function ago(at: number): string {
    const m = Math.floor((now - at) / 60_000);
    if (m < 1) return t("刚刚", "just now");
    if (m < 60) return t(`${m} 分钟前`, m === 1 ? "1 minute ago" : `${m} minutes ago`);
    const h = Math.floor(m / 60);
    return t(`${h} 小时前`, h === 1 ? "1 hour ago" : `${h} hours ago`);
  }

  function tag(x: Leftover): string {
    if (x.kind === "service") return x.driver ? t("驱动", "Driver") : t("服务", "Service");
    return x.kind === "task" ? t("计划任务", "Task") : t("开机自启", "Startup");
  }
  function label(x: Leftover): string {
    if (x.kind === "regValue") return x.value ?? x.target;
    return x.name ?? x.target;
  }
  function where(x: { kind: Leftover["kind"]; target: string; value: string | null }): string {
    return x.kind === "regValue" ? `${x.target}\\${x.value ?? ""}` : x.target;
  }

  function toggle(x: Leftover) {
    if (x.blocked || busy) return;
    orphans.selected = sel.has(x.id) ? orphans.selected.filter((i) => i !== x.id) : [...orphans.selected, x.id];
  }
  function groupState(items: Leftover[]): "on" | "mix" | "off" {
    const ok = items.filter((x) => !x.blocked);
    const n = ok.filter((x) => sel.has(x.id)).length;
    return n === 0 ? "off" : n === ok.length ? "on" : "mix";
  }
  function toggleGroup(items: Leftover[]) {
    if (busy) return;
    const ids = items.filter((x) => !x.blocked).map((x) => x.id);
    if (groupState(items) === "on") orphans.selected = orphans.selected.filter((i) => !ids.includes(i));
    else orphans.selected = [...new Set([...orphans.selected, ...ids])];
  }

  function hintText(h: CliHint): string {
    const [first, ...rest] = h.programs;
    return rest.length ? t(`「${first}」等 ${h.programs.length} 个程序`, `"${first}" and ${rest.length} more`) : t(`「${first}」`, `"${first}"`);
  }
  async function dismissHint(rescan: boolean) {
    const h = hint;
    hint = null;
    if (h) await dismissCliHint(h.id).catch(() => {});
    if (rescan) void scan();
  }

  function onClean() {
    void clean([...orphans.selected], prefs.deleteMode);
  }

  const report = $derived.by(() => {
    const items = orphans.journal?.items ?? [];
    const ok = items.filter((e) => e.status === "done");
    return { done: ok, purged: ok.some((e) => e.purged), problems: items.filter((e) => e.status !== "done") };
  });
</script>

<section class="main">
  <header class="head">
    <h1>{t("孤儿项", "Orphans")}{#if orphans.scannedAt !== null && !orphans.journal}<span class="cnt">{t(`${orphans.items.length} 项`, `${orphans.items.length}`)}</span>{/if}</h1>
    <span class="sp"></span>
    {#if !orphans.journal}
      <button class="btn" disabled={busy} onclick={scan}>{orphans.scanning ? t("正在扫描…", "Scanning…") : t("重新扫描", "Scan again")}</button>
    {/if}
  </header>

  {#if hint && !orphans.journal}
    <div class="clihint" role="status">
      <p>
        {t(
          `命令行卸载了${hintText(hint)}，没有清理残留。重新扫描可以找出它留下的服务和计划任务；注册表残留请到「注册表」页查看。`,
          `${hintText(hint)} was uninstalled from the command line without cleaning leftovers. Scan again to find services and tasks it left; check the Registry page for registry leftovers.`,
        )}
      </p>
      <button class="btn" onclick={() => dismissHint(false)}>{t("知道了", "Got it")}</button>
      <button class="btn p" disabled={busy} onclick={() => dismissHint(true)}>{t("重新扫描", "Scan again")}</button>
    </div>
  {/if}

  {#if orphans.journal}
    <div class="body">
      <div class="summary">
        <h2>{t(`已删除 ${report.done.length} 项`, `Removed ${report.done.length} ${report.done.length === 1 ? "item" : "items"}`)}</h2>
        <p>
          {t(
            "服务、计划任务和注册表项删除前已备份，可以在「卸载历史」里的「孤儿项清理」一键还原。",
            "Services, tasks and registry entries were backed up first; restore them in one click under Orphan cleanup in the uninstall history.",
          )}{report.purged
            ? t("启动文件夹里的快捷方式已永久删除，不能还原。", " Shortcuts in the Startup folder were deleted permanently and can't be restored.")
            : ""}
        </p>
      </div>
      {#if report.problems.length > 0}
        <div class="group">
          <div class="gh">{t("没有删除的项", "Not removed")}<span class="r">{t(`${report.problems.length} 项`, `${report.problems.length}`)}</span></div>
          {#each report.problems as e}
            <div class="row">
              <span class="st">{e.status === "failed" ? t("失败", "Failed") : t("跳过", "Skipped")}</span>
              <span class="mono" title={where(e)}>{where(e)}</span>
              <span class="why wide" title={e.detail ?? ""}>{e.detail ?? ""}</span>
            </div>
          {/each}
        </div>
      {/if}
    </div>
    <div class="bottom">
      <span class="sp"></span>
      <button class="btn" onclick={() => (ui.view = "history")}>{t("查看卸载历史", "View uninstall history")}</button>
      <button class="btn p" onclick={scan}>{t("完成", "Done")}</button>
    </div>
  {:else}
    <div class="body">
      {#if orphans.scanning && orphans.scannedAt === null}
        <div class="state"><p class="dim">{t("正在检查服务、驱动、计划任务和开机自启…", "Checking services, drivers, scheduled tasks and startup items…")}</p></div>
      {:else if orphans.error && orphans.scannedAt === null}
        <div class="state">
          <h2>{t("扫描失败", "Scan failed")}</h2>
          <p class="err">{orphans.error}</p>
          <div class="acts"><button class="btn p" onclick={scan}>{t("重试", "Retry")}</button></div>
        </div>
      {:else if orphans.items.length === 0}
        <div class="state">
          <h2>{t("没有发现孤儿项", "No orphans found")}</h2>
          <p class="dim">{t("所有服务、驱动、计划任务和开机自启指向的程序都还在。", "Every service, driver, scheduled task and startup item still points to an existing program.")}</p>
        </div>
      {:else}
        <div class="summary">
          <p>
            {t(
              "「孤儿项」是软件卸载后没清掉的后台项：服务、驱动、计划任务、开机自启。它们要运行的程序已经不在了，留着不占多少空间，但会在开机或定时运行时白白报错、拖慢开机。默认只勾选「推荐清理」的一组；删除前自动备份，可以在「卸载历史」里还原。",
              "Orphans are background items that uninstalls left behind: services, drivers, scheduled tasks and startup items whose programs no longer exist. They take little space, but they fail at startup or on schedule for nothing and slow down booting. Only the Safe to clean group is selected by default; everything is backed up before removal and can be restored from the uninstall history.",
            )}
            {#if orphans.scannedAt !== null}<span class="faint">{t("上次扫描 ", "Last scanned ")}{ago(orphans.scannedAt)}</span>{/if}
          </p>
          {#if orphans.error}<p class="err">{orphans.error}</p>{/if}
        </div>
        {#each groups as g (g.id)}
          {@const st = groupState(g.items)}
          <div class="group">
            <div class="gh">
              <button class="cb" class:on={st === "on"} class:mix={st === "mix"} disabled={busy || g.items.every((x) => !!x.blocked)} aria-label={t(`全选 ${g.title}`, `Select all: ${g.title}`)} onclick={() => toggleGroup(g.items)}></button>
              {g.title}
              <Rec level={g.rec} />
              <span class="r">{t(`${g.items.length} 项`, `${g.items.length}`)}</span>
            </div>
            <div class="gnote">{g.note}</div>
            {#each g.items as x (x.id)}
              <div class="row" class:blocked={!!x.blocked}>
                <button class="cb" class:on={sel.has(x.id)} disabled={!!x.blocked || busy} aria-label={t("选择", "Select")} onclick={() => toggle(x)}></button>
                <span class="tag">{tag(x)}</span>
                <span class="nm" title={where(x)}>{label(x)}</span>
                <span class="why" title={x.blocked ?? x.reason}>{x.blocked ?? x.reason}</span>
              </div>
            {/each}
          </div>
        {/each}
      {/if}
    </div>

    {#if orphans.items.length > 0}
      <div class="bottom">
        <span class="dim">{t(`已选 ${selItems.length} 项 · 删除前自动备份`, `${selItems.length} selected · backed up before removal`)}</span>
        <span class="sp"></span>
        <DeleteModePicker disabled={busy} />
        <button class="btn p" disabled={busy || selItems.length === 0} onclick={onClean}>
          {orphans.cleaning ? t("正在清理…", "Cleaning…") : t("清理所选", "Clean selected")}
        </button>
      </div>
    {/if}
  {/if}
</section>


<style>
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--white); }
  .head { height: 56px; display: flex; align-items: center; gap: 10px; padding: 0 20px; border-bottom: 1px solid var(--line); flex-shrink: 0; }
  .head h1 { font-size: 15px; font-weight: 600; }
  .cnt { color: var(--faint); font-weight: 400; margin-left: 8px; font-variant-numeric: tabular-nums; }
  .sp { flex: 1; }

  .body { flex: 1; overflow: auto; padding-bottom: 20px; }
  .state { padding: 28px 20px; max-width: 620px; }
  .state h2 { font-size: 15px; font-weight: 600; margin-bottom: 6px; }
  .state p { font-size: 12.5px; margin-top: 4px; line-height: 1.6; }
  .acts { display: flex; gap: 8px; margin-top: 18px; }
  .err { color: var(--red); font-size: 12.5px; }
  .faint { color: var(--faint); margin-left: 6px; }

  .summary { padding: 18px 20px 6px; }
  .summary h2 { font-size: 15px; font-weight: 600; }
  .summary p { color: var(--dim); font-size: 12.5px; margin-top: 2px; line-height: 1.6; }
  .summary .err { margin-top: 6px; }
  .group { padding: 0 20px; }
  .gh { display: flex; align-items: center; gap: 10px; height: 40px; margin-top: 10px; font-weight: 600; font-size: 12.5px; border-bottom: 1px solid var(--line); }
  .gh .r { margin-left: auto; font-weight: 400; color: var(--dim); }
  .gnote { color: var(--dim); font-size: 12px; line-height: 1.6; padding: 8px 0 4px 25px; }
  .row { display: flex; align-items: center; gap: 12px; height: 38px; border-bottom: 1px solid var(--line2); font-size: 12.5px; }
  .tag { width: 56px; flex-shrink: 0; color: var(--dim); }
  .nm { width: 220px; flex-shrink: 0; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row.blocked .nm { color: var(--faint); }
  .row .why { flex: 1; min-width: 0; color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row .mono { flex: 1; min-width: 0; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row .why.wide { flex: none; width: 260px; }
  .st { width: 70px; color: var(--dim); flex-shrink: 0; }

  .cb { width: 15px; height: 15px; padding: 0; border: 1px solid var(--cbline); border-radius: 3px; background: var(--white); flex-shrink: 0; display: grid; place-items: center; cursor: pointer; }
  .cb:disabled { opacity: .4; cursor: default; }
  .cb.on, .cb.mix { background: var(--accent); border-color: var(--accent); }
  .cb.on::after { content: ""; width: 7px; height: 4px; border: 1.6px solid #fff; border-top: 0; border-right: 0; transform: rotate(-45deg) translate(1px, -1px); }
  .cb.mix::after { content: ""; width: 7px; height: 1.6px; background: #fff; }

  .clihint { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 10px; margin: 14px 20px 0; padding: 10px 12px; border: 1px solid var(--line); border-left: 3px solid var(--accent); border-radius: 6px; background: var(--white); flex-shrink: 0; }
  .clihint p { flex: 1 1 320px; min-width: 0; font-size: 13px; line-height: 1.6; color: var(--text); }

  .bottom { display: flex; align-items: center; gap: 10px; padding: 12px 20px; border-top: 1px solid var(--line); background: var(--white); font-size: 12.5px; flex-shrink: 0; }
</style>
