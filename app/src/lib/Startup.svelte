<script lang="ts">
  import { t } from "./i18n.svelte";
  import { onMount } from "svelte";
  import type { Autorun, AutorunKind } from "./api";
  import { autoruns, load, toggle } from "./autorunlist.svelte";

  const TABS = $derived<{ id: AutorunKind; label: string }[]>([
    { id: "startup", label: t("开机自启", "Startup") },
    { id: "service", label: t("服务", "Services") },
    { id: "task", label: t("计划任务", "Scheduled tasks") },
  ]);

  let tab = $state<AutorunKind>("startup");
  let showBuiltin = $state(false);

  onMount(() => {
    if (!autoruns.loaded && !autoruns.loading) void load();
  });

  const shown = $derived(autoruns.items.filter((a) => showBuiltin || !a.builtin));
  const count = (k: AutorunKind) => shown.filter((a) => a.kind === k).length;
  const rows = $derived(shown.filter((a) => a.kind === tab));
  const enabledCount = $derived(rows.filter((a) => a.enabled).length);
  const tabLabel = $derived(TABS.find((x) => x.id === tab)!.label);
  const serviceChanged = $derived(autoruns.changedServices.length > 0);

  function stateText(a: Autorun): string {
    if (a.kind === "service") return a.note ?? "";
    if (a.once) return t("仅下次", "Next boot only");
    return a.enabled ? t("已启用", "Enabled") : t("已禁用", "Disabled");
  }
  function where(a: Autorun): string {
    return `${a.target}\n${t("登记在：", "Registered at: ")}${a.location}`;
  }
</script>

<section class="main">
  <header class="head">
    <h1>{t("启动项与服务", "Startup & services")}{#if autoruns.loaded}<span class="cnt">{t(`${rows.length} 项，${enabledCount} 项启用`, `${rows.length} items, ${enabledCount} enabled`)}</span>{/if}</h1>
    <span class="sp"></span>
    <label class="chk">
      <input type="checkbox" bind:checked={showBuiltin} />
      {t("显示 Windows 自带的", "Show built-in Windows items")}
    </label>
    <button class="btn" disabled={autoruns.loading} onclick={load}>{autoruns.loading ? t("正在读取…", "Loading…") : t("刷新", "Refresh")}</button>
  </header>

  <div class="filters">
    {#each TABS as tb (tb.id)}
      <button class:on={tab === tb.id} onclick={() => (tab = tb.id)}>{tb.label}{#if autoruns.loaded}&nbsp;{count(tb.id)}{/if}</button>
    {/each}
  </div>

  <div class="body">
    {#if autoruns.loading && !autoruns.loaded}
      <div class="state"><p class="dim">{t("正在读取启动项、服务和计划任务…", "Reading startup items, services and scheduled tasks…")}</p></div>
    {:else if autoruns.error && !autoruns.loaded}
      <div class="state">
        <h2>{t("读取失败", "Couldn't read them")}</h2>
        <p class="err">{autoruns.error}</p>
        <div class="acts"><button class="btn p" onclick={load}>{t("重试", "Retry")}</button></div>
      </div>
    {:else}
      <div class="summary">
        {#if tab === "startup"}
          <p>{t("禁用后开机不再运行，和任务管理器里的「启动应用」是同一个开关，随时可以重新启用。", "Disabled items don't run at startup. It's the same switch as Startup apps in Task Manager, and you can turn it back on anytime.")}</p>
        {:else if tab === "service"}
          <p>{t("禁用会把服务的启动类型改为「已禁用」，重新启用时恢复原来的类型。正在运行的服务不会被停止，重启电脑后生效。", "Disabling sets the service's startup type to Disabled; enabling restores the original type. Running services aren't stopped; the change takes effect after a restart.")}</p>
          {#if serviceChanged}<p class="note">{t("已修改服务的启动类型，重启电脑后生效。", "Service startup type changed. Restart your PC for it to take effect.")}</p>{/if}
        {:else}
          <p>{t("禁用后任务不再按计划运行，随时可以重新启用。", "Disabled tasks don't run on schedule. You can turn them back on anytime.")}</p>
        {/if}
        {#if autoruns.error}<p class="err">{autoruns.error}</p>{/if}
      </div>
      {#if rows.length === 0}
        <div class="state"><p class="dim">{t(`没有${tabLabel}${showBuiltin ? "" : "（不含 Windows 自带的）"}。`, `No ${tabLabel.toLowerCase()}${showBuiltin ? "" : " (excluding built-in Windows items)"}.`)}</p></div>
      {:else}
        <div class="group">
          <div class="gh">
            <span class="c-name">{t("名称", "Name")}</span>
            <span class="c-owner">{t("所属程序", "Program")}</span>
            <span class="c-state">{tab === "service" ? t("启动类型", "Startup type") : t("状态", "Status")}</span>
            <span class="c-sw"></span>
          </div>
          {#each rows as a (a.id)}
            {@const err = autoruns.errors[a.id]}
            {@const busy = autoruns.busy.includes(a.id)}
            <div class="row" class:off={!a.enabled} class:ro={!!a.locked}>
              <span class="c-name" title={where(a)}>
                <span class="nm">{a.name}</span>
                {#if err}
                  <span class="err ell">{err}</span>
                {:else}
                  <span class="mono ell">{a.target}</span>
                {/if}
              </span>
              <span class="c-owner ell" class:faint={!a.owner} title={a.owner ?? ""}>{a.builtin ? "Windows" : a.owner ?? t("未知", "Unknown")}</span>
              <span class="c-state">{stateText(a)}</span>
              <span class="c-sw">
                <button
                  class="sw"
                  class:on={a.enabled}
                  class:busy
                  role="switch"
                  aria-checked={a.enabled}
                  aria-label={a.enabled ? t(`禁用 ${a.name}`, `Disable ${a.name}`) : t(`启用 ${a.name}`, `Enable ${a.name}`)}
                  disabled={!!a.locked || busy}
                  title={a.locked ?? (a.enabled ? t("禁用", "Disable") : t("启用", "Enable"))}
                  onclick={() => toggle(a)}
                ></button>
              </span>
            </div>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</section>

<style>
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--white); }
  .head { height: 56px; display: flex; align-items: center; gap: 12px; padding: 0 20px; border-bottom: 1px solid var(--line); flex-shrink: 0; }
  .head h1 { font-size: 15px; font-weight: 600; white-space: nowrap; }
  .cnt { color: var(--faint); font-weight: 400; margin-left: 8px; font-variant-numeric: tabular-nums; }
  .sp { flex: 1; }
  .chk { display: flex; align-items: center; gap: 6px; font-size: 12.5px; color: var(--dim); cursor: pointer; white-space: nowrap; }
  .chk input { accent-color: var(--accent); margin: 0; }

  .filters {
    display: flex; gap: 18px; padding: 0 20px; height: 38px; align-items: center; flex-shrink: 0;
    border-bottom: 1px solid var(--line); font-size: 12.5px;
  }
  .filters button {
    height: 38px; display: flex; align-items: center; border: 0; background: none; cursor: pointer; white-space: nowrap;
    color: var(--dim); border-bottom: 2px solid transparent; padding: 0; font-size: 12.5px; flex-shrink: 0;
    font-variant-numeric: tabular-nums;
  }
  .filters button:hover { color: var(--text); }
  .filters button.on { color: var(--text); border-color: var(--text); }

  .body { flex: 1; overflow: auto; padding-bottom: 20px; }
  .state { padding: 28px 20px; max-width: 620px; }
  .state h2 { font-size: 15px; font-weight: 600; margin-bottom: 6px; }
  .state p { font-size: 12.5px; margin-top: 4px; line-height: 1.6; }
  .acts { display: flex; gap: 8px; margin-top: 18px; }
  .err { color: var(--red); font-size: 12px; }
  .summary { padding: 18px 20px 6px; }
  .summary p { color: var(--dim); font-size: 12.5px; margin-top: 2px; line-height: 1.6; }
  .summary .note { color: var(--text); }
  .summary .err { margin-top: 6px; }

  .group { padding: 0 20px; }
  .gh { display: flex; align-items: center; gap: 14px; height: 36px; margin-top: 10px; font-size: 12px; color: var(--faint); border-bottom: 1px solid var(--line); }
  .row { display: flex; align-items: center; gap: 14px; height: 46px; border-bottom: 1px solid var(--line2); font-size: 12.5px; }
  .c-name { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .nm { color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row .mono { color: var(--faint); font-size: 11.5px; }
  .row.off .nm { color: var(--dim); }
  .c-owner { width: 180px; flex-shrink: 0; color: var(--dim); }
  .c-owner.faint { color: var(--faint); }
  .c-state { width: 64px; flex-shrink: 0; color: var(--dim); }
  .c-sw { width: 34px; flex-shrink: 0; display: flex; justify-content: flex-end; }
  .ell { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .sw {
    width: 30px; height: 17px; border-radius: 9px; border: 0; padding: 0; cursor: pointer; position: relative;
    background: var(--cbline); transition: background .15s;
  }
  .sw::after {
    content: ""; position: absolute; top: 2px; left: 2px; width: 13px; height: 13px; border-radius: 50%;
    background: #fff; transition: transform .15s;
  }
  .sw.on { background: var(--accent); }
  .sw.on::after { transform: translateX(13px); }
  .sw:disabled { opacity: .4; cursor: default; }
  .sw.busy { opacity: .6; cursor: progress; }
</style>
