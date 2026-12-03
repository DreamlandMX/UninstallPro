<script lang="ts">
  import { t } from "./i18n.svelte";
  import { onMount } from "svelte";
  import type { Browser, Extension, PolicyEntry } from "./api";
  import { exts, load, openPage, policyKey, removePolicy } from "./extlist.svelte";

  const BROWSERS: { id: Browser; label: string }[] = [
    { id: "chrome", label: "Chrome" },
    { id: "edge", label: "Edge" },
    { id: "brave", label: "Brave" },
    { id: "firefox", label: "Firefox" },
  ];
  const LABEL = Object.fromEntries(BROWSERS.map((b) => [b.id, b.label])) as Record<Browser, string>;

  let tab = $state<Browser | "all">("all");
  let open = $state<string | null>(null);
  let confirm = $state<{ e: Extension; p: PolicyEntry } | null>(null);
  let cancelBtn: HTMLButtonElement | undefined = $state();

  onMount(() => {
    if (!exts.loaded && !exts.loading) void load();
  });

  const present = $derived(BROWSERS.filter((b) => exts.items.some((e) => e.browser === b.id)));
  const rows = $derived(tab === "all" ? exts.items : exts.items.filter((e) => e.browser === tab));
  const forced = $derived(exts.items.filter((e) => e.policies.length > 0).length);

  function sub(e: Extension): string {
    return [LABEL[e.browser], e.profile, e.version ? t(`版本 ${e.version}`, `Version ${e.version}`) : null, e.installDate ? t(`${e.installDate} 安装`, `Installed ${e.installDate}`) : null]
      .filter(Boolean)
      .join(" · ");
  }
  const SOURCE = $derived<Record<string, string | null>>({
    store: null,
    local: t("本地加载", "Loaded unpacked"),
    policy: null,
    external: t("由其他程序添加", "Added by another program"),
    other: null,
  });

  function ask(e: Extension, p: PolicyEntry) {
    confirm = { e, p };
    queueMicrotask(() => cancelBtn?.focus());
  }
  async function doRemove() {
    if (!confirm) return;
    const { e, p } = confirm;
    confirm = null;
    await removePolicy(e, p);
  }
  function onKey(ev: KeyboardEvent) {
    if (confirm && ev.key === "Escape") {
      ev.preventDefault();
      confirm = null;
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<section class="main">
  <header class="head">
    <h1>{t("浏览器扩展", "Browser extensions")}{#if exts.loaded}<span class="cnt">{t(`${exts.items.length} 个`, `${exts.items.length}`)}{#if forced > 0}{t(`，${forced} 个由策略强制安装`, `, ${forced} force-installed by policy`)}{/if}</span>{/if}</h1>
    <span class="sp"></span>
    <button class="btn" disabled={exts.loading} onclick={load}>{exts.loading ? t("正在读取…", "Loading…") : t("刷新", "Refresh")}</button>
  </header>

  {#if present.length > 1}
    <div class="filters" role="tablist">
      <button role="tab" aria-selected={tab === "all"} class:on={tab === "all"} onclick={() => (tab = "all")}>{t("全部", "All")}&nbsp;{exts.items.length}</button>
      {#each present as b (b.id)}
        <button role="tab" aria-selected={tab === b.id} class:on={tab === b.id} onclick={() => (tab = b.id)}>
          {b.label}&nbsp;{exts.items.filter((e) => e.browser === b.id).length}
        </button>
      {/each}
    </div>
  {/if}

  <div class="body">
    {#if exts.loading && !exts.loaded}
      <div class="state"><p class="dim">{t("正在读取 Chrome、Edge、Brave 和 Firefox 的扩展…", "Reading Chrome, Edge, Brave and Firefox extensions…")}</p></div>
    {:else if exts.error && !exts.loaded}
      <div class="state">
        <h2>{t("读取失败", "Couldn't read them")}</h2>
        <p class="err">{exts.error}</p>
        <div class="acts"><button class="btn p" onclick={load}>{t("重试", "Retry")}</button></div>
      </div>
    {:else}
      <div class="summary">
        <p>{t("这里只读取扩展列表，不会改动浏览器。要停用或移除扩展，点「在浏览器中管理」。", "This page only reads the extension list and doesn't change your browsers. To turn off or remove an extension, click Manage in browser.")}</p>
        <p>{t("由策略强制安装的扩展在浏览器里移除不了，可以在这里删除对应的策略（会先备份，可以在「卸载历史」里撤销）。", "Extensions force-installed by policy can't be removed in the browser. You can delete the policy here (it's backed up first and can be undone in the uninstall history).")}</p>
        {#if exts.removed}
          <p class="ok" role="status">{t(`已删除「${exts.removed.ext}」的强制安装策略。重启浏览器后生效；如果是某个程序写进去的，卸载那个程序，否则它可能再写回来。`, `Deleted the force-install policy for "${exts.removed.ext}". Restart the browser for it to take effect. If a program added it, uninstall that program, or it may write it back.`)}</p>
        {/if}
        {#if exts.removeError}<p class="err" role="alert">{t("删除策略失败：", "Couldn't delete the policy: ")}{exts.removeError}</p>{/if}
        {#if exts.error}<p class="err">{exts.error}</p>{/if}
      </div>

      {#if rows.length === 0}
        <div class="state"><p class="dim">{t("没有找到浏览器扩展。", "No browser extensions found.")}</p></div>
      {:else}
        <div class="group">
          {#each rows as e (e.uid)}
            {@const expanded = open === e.uid}
            {@const err = exts.openErrors[e.uid]}
            <div class="row" class:off={!e.enabled}>
              <button class="main-cell" aria-expanded={expanded} onclick={() => (open = expanded ? null : e.uid)}>
                <span class="tw" aria-hidden="true">{expanded ? "−" : "+"}</span>
                <span class="nm-col">
                  <span class="nm-line">
                    <span class="nm">{e.name ?? (e.installed ? e.extId : t("尚未安装的扩展", "Extension not installed yet"))}</span>
                    {#if e.policies.length > 0}<span class="tag strong">{t("策略强制安装", "Forced by policy")}</span>{/if}
                    {#if !e.installed}<span class="tag">{t("未安装", "Not installed")}</span>{/if}
                    {#if e.installed && !e.enabled}<span class="tag">{t("已停用", "Turned off")}</span>{/if}
                    {#if e.allSites}<span class="tag">{t("能访问所有网站", "Can access all sites")}</span>{/if}
                    {#if SOURCE[e.source]}<span class="tag">{SOURCE[e.source]}</span>{/if}
                  </span>
                  {#if err}
                    <span class="err ell">{err}</span>
                  {:else}
                    <span class="meta ell">{sub(e)}</span>
                  {/if}
                </span>
              </button>
              <span class="acts-r">
                {#if e.installed}
                  <button class="btn sm" onclick={() => openPage(e)} title={t(`用 ${LABEL[e.browser]} 打开这个扩展的管理页`, `Open this extension's page in ${LABEL[e.browser]}`)}>{t("在浏览器中管理", "Manage in browser")}</button>
                {/if}
              </span>
            </div>
            {#if expanded}
              <div class="detail">
                {#if e.description}<p class="desc">{e.description}</p>{/if}
                <div class="kv"><span>{t("扩展 ID", "Extension ID")}</span><span class="mono sel">{e.extId}</span></div>
                {#if e.path}<div class="kv"><span>{t("文件夹", "Folder")}</span><span class="mono sel">{e.path}</span></div>{/if}
                <div class="kv">
                  <span>{t("权限", "Permissions")}</span>
                  <span>{#if e.permissions.length === 0}<span class="faint">{t("没有申请权限", "No permissions requested")}</span>{:else}<span class="mono sel">{e.permissions.join(t("、", ", "))}</span>{/if}</span>
                </div>
                {#each e.policies as p (policyKey(p))}
                  <div class="policy">
                    <div class="kv"><span>{t("强制安装策略", "Force-install policy")}</span><span class="mono sel">{p.key}\{p.value}</span></div>
                    <div class="kv"><span>{t("策略内容", "Policy value")}</span><span class="mono sel">{p.data}</span></div>
                    <div class="pa">
                      <button class="btn sm" disabled={!!exts.removing} onclick={() => ask(e, p)}>
                        {exts.removing === policyKey(p) ? t("正在删除…", "Deleting…") : t("删除这条策略", "Delete this policy")}
                      </button>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</section>

{#if confirm}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onclick={(ev) => ev.target === ev.currentTarget && (confirm = null)}>
    <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="xp-t">
      <h2 id="xp-t">{t("删除这条强制安装策略？", "Delete this force-install policy?")}</h2>
      <p class="intro">
        {t(
          `删除后，${LABEL[confirm.p.browser]} 不再强制安装「${confirm.e.name ?? confirm.p.extId}」，重启浏览器后可以在扩展页里自己移除它。删除前会把这条策略备份，可以在「卸载历史」里撤销。`,
          `${LABEL[confirm.p.browser]} will stop force-installing "${confirm.e.name ?? confirm.p.extId}". After restarting the browser you can remove it on its extensions page. The policy is backed up first and can be undone in the uninstall history.`,
        )}
      </p>
      <p class="mono raw">{confirm.p.key}\{confirm.p.value} = {confirm.p.data}</p>
      <p class="note">{t("如果这条策略是公司或学校的管理员设置的，删除可能违反他们的规定，下次同步时也会被写回来。", "If your work or school admin set this policy, deleting it may break their rules, and it will be written back at the next sync.")}</p>
      <div class="dacts">
        <span class="sp"></span>
        <button class="btn" bind:this={cancelBtn} onclick={() => (confirm = null)}>{t("取消", "Cancel")}</button>
        <button class="btn p" onclick={doRemove}>{t("删除策略", "Delete policy")}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--white); }
  .head { height: 56px; display: flex; align-items: center; gap: 12px; padding: 0 20px; border-bottom: 1px solid var(--line); flex-shrink: 0; }
  .head h1 { font-size: 15px; font-weight: 600; white-space: nowrap; }
  .cnt { color: var(--faint); font-weight: 400; margin-left: 8px; font-variant-numeric: tabular-nums; }
  .sp { flex: 1; }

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
  .filters button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

  .body { flex: 1; overflow: auto; padding-bottom: 20px; }
  .state { padding: 28px 20px; max-width: 620px; }
  .state h2 { font-size: 15px; font-weight: 600; margin-bottom: 6px; }
  .state p { font-size: 12.5px; margin-top: 4px; line-height: 1.6; }
  .acts { display: flex; gap: 8px; margin-top: 18px; }
  .err { color: var(--red); font-size: 12px; }
  .summary { padding: 18px 20px 6px; }
  .summary p { color: var(--dim); font-size: 12.5px; margin-top: 2px; line-height: 1.6; }
  .summary .ok { color: var(--green); margin-top: 8px; }
  .summary .err { margin-top: 8px; }

  .group { padding: 10px 20px 0; }
  .row { display: flex; align-items: center; gap: 14px; min-height: 52px; border-bottom: 1px solid var(--line2); font-size: 12.5px; }
  .main-cell {
    flex: 1; min-width: 0; display: flex; align-items: center; gap: 8px; border: 0; background: none; padding: 6px 6px; margin-left: -6px;
    text-align: left; cursor: pointer; color: inherit; font: inherit; border-radius: 4px;
  }
  .main-cell:hover { background: var(--hover); }
  .main-cell:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .tw { width: 10px; color: var(--faint); flex-shrink: 0; text-align: center; }
  .nm-col { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .nm-line { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .nm { color: var(--text); font-size: 13px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .row.off .nm { color: var(--dim); }
  .meta { color: var(--faint); font-size: 12px; }
  .tag { color: var(--dim); background: var(--line2); border-radius: 4px; padding: 1px 6px; font-size: 12px; flex-shrink: 0; white-space: nowrap; }
  .tag.strong { color: var(--accent); background: var(--accent-soft); }
  .acts-r { flex-shrink: 0; display: flex; gap: 8px; }
  .btn.sm { height: 28px; padding: 0 10px; font-size: 12.5px; }
  .ell { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .detail { padding: 10px 0 14px 24px; border-bottom: 1px solid var(--line2); }
  .desc { color: var(--dim); font-size: 12.5px; margin-bottom: 6px; line-height: 1.6; }
  .kv { display: flex; gap: 12px; padding: 3px 0; font-size: 12.5px; }
  .kv > span:first-child { width: 96px; flex-shrink: 0; color: var(--faint); }
  .kv > span:last-child { min-width: 0; word-break: break-all; }
  .faint { color: var(--faint); }
  .sel { user-select: text; -webkit-user-select: text; cursor: text; }
  .policy { margin-top: 8px; padding-top: 8px; border-top: 1px dashed var(--line); }
  .pa { margin-top: 6px; padding-left: 108px; }

  .scrim { position: fixed; inset: 0; background: rgb(0 0 0 / .28); display: grid; place-items: center; z-index: 60; padding: 16px; }
  .dialog { width: min(520px, calc(100vw - 32px)); max-height: calc(100vh - 32px); overflow: auto; background: var(--white); border: 1px solid var(--line); border-radius: 10px; padding: 20px; box-shadow: 0 12px 40px rgb(0 0 0 / .18); }
  .dialog h2 { font-size: 15px; font-weight: 600; margin-bottom: 8px; }
  .intro { font-size: 13px; color: var(--dim); line-height: 1.7; }
  .raw { margin-top: 10px; padding: 10px 12px; background: var(--sunk); border: 1px solid var(--line); border-radius: 6px; font-size: 12.5px; color: var(--dim); word-break: break-all; user-select: text; }
  .note { margin-top: 12px; font-size: 13px; color: var(--faint); line-height: 1.6; }
  .dacts { display: flex; align-items: center; gap: 8px; margin-top: 16px; }

  @media (prefers-reduced-motion: reduce) {
    .main-cell { transition: none; }
  }
</style>
