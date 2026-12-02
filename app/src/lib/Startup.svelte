<script lang="ts">
  import { onMount } from "svelte";
  import type { Autorun, AutorunKind } from "./api";
  import { autoruns, load, toggle } from "./autorunlist.svelte";

  const TABS: { id: AutorunKind; label: string }[] = [
    { id: "startup", label: "开机自启" },
    { id: "service", label: "服务" },
    { id: "task", label: "计划任务" },
  ];

  let tab = $state<AutorunKind>("startup");
  let showBuiltin = $state(false);

  onMount(() => {
    if (!autoruns.loaded && !autoruns.loading) void load();
  });

  const shown = $derived(autoruns.items.filter((a) => showBuiltin || !a.builtin));
  const count = (k: AutorunKind) => shown.filter((a) => a.kind === k).length;
  const rows = $derived(shown.filter((a) => a.kind === tab));
  const enabledCount = $derived(rows.filter((a) => a.enabled).length);
  const serviceChanged = $derived(autoruns.changedServices.length > 0);

  function stateText(a: Autorun): string {
    if (a.kind === "service") return a.note ?? "";
    if (a.note === "仅下次") return "仅下次";
    return a.enabled ? "已启用" : "已禁用";
  }
  function where(a: Autorun): string {
    return `${a.target}\n登记在：${a.location}`;
  }
</script>

<section class="main">
  <header class="head">
    <h1>启动项与服务{#if autoruns.loaded}<span class="cnt">{rows.length} 项，{enabledCount} 项启用</span>{/if}</h1>
    <span class="sp"></span>
    <label class="chk">
      <input type="checkbox" bind:checked={showBuiltin} />
      显示 Windows 自带的
    </label>
    <button class="btn" disabled={autoruns.loading} onclick={load}>{autoruns.loading ? "正在读取…" : "刷新"}</button>
  </header>

  <div class="filters">
    {#each TABS as t (t.id)}
      <button class:on={tab === t.id} onclick={() => (tab = t.id)}>{t.label}{#if autoruns.loaded}&nbsp;{count(t.id)}{/if}</button>
    {/each}
  </div>

  <div class="body">
    {#if autoruns.loading && !autoruns.loaded}
      <div class="state"><p class="dim">正在读取启动项、服务和计划任务…</p></div>
    {:else if autoruns.error && !autoruns.loaded}
      <div class="state">
        <h2>读取失败</h2>
        <p class="err">{autoruns.error}</p>
        <div class="acts"><button class="btn p" onclick={load}>重试</button></div>
      </div>
    {:else}
      <div class="summary">
        {#if tab === "startup"}
          <p>禁用后开机不再运行，和任务管理器里的「启动应用」是同一个开关，随时可以重新启用。</p>
        {:else if tab === "service"}
          <p>禁用会把服务的启动类型改为「已禁用」，重新启用时恢复原来的类型。正在运行的服务不会被停止，重启电脑后生效。</p>
          {#if serviceChanged}<p class="note">已修改服务的启动类型，重启电脑后生效。</p>{/if}
        {:else}
          <p>禁用后任务不再按计划运行，随时可以重新启用。</p>
        {/if}
        {#if autoruns.error}<p class="err">{autoruns.error}</p>{/if}
      </div>
      {#if rows.length === 0}
        <div class="state"><p class="dim">没有{TABS.find((t) => t.id === tab)!.label}{showBuiltin ? "" : "（不含 Windows 自带的）"}。</p></div>
      {:else}
        <div class="group">
          <div class="gh">
            <span class="c-name">名称</span>
            <span class="c-owner">所属程序</span>
            <span class="c-state">{tab === "service" ? "启动类型" : "状态"}</span>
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
              <span class="c-owner ell" class:faint={!a.owner} title={a.owner ?? ""}>{a.builtin ? "Windows" : a.owner ?? "未知"}</span>
              <span class="c-state">{stateText(a)}</span>
              <span class="c-sw">
                <button
                  class="sw"
                  class:on={a.enabled}
                  class:busy
                  role="switch"
                  aria-checked={a.enabled}
                  aria-label={a.enabled ? `禁用 ${a.name}` : `启用 ${a.name}`}
                  disabled={!!a.locked || busy}
                  title={a.locked ?? (a.enabled ? "禁用" : "启用")}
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
