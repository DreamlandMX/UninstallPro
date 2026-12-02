<script lang="ts">
  import { onMount } from "svelte";
  import { openLink } from "./api";
  import { agree, declineAgreement } from "./updates.svelte";

  let { text, links }: { text: string; links: string[] } = $props();
  let okBtn: HTMLButtonElement | undefined = $state();
  let showRaw = $state(false);
  onMount(() => okBtn?.focus());

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      declineAgreement();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="scrim" onclick={(e) => e.target === e.currentTarget && declineAgreement()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="ag-t">
    <h2 id="ag-t">使用 winget 前需要同意协议</h2>
    <p class="intro">
      检查和更新程序用的是 Windows 自带的 winget，它会从微软的软件源查询和下载安装包。继续即表示同意 winget 软件源的协议；
      更新某个程序时，也同意该程序自己的许可协议。
    </p>
    {#if links.length > 0}
      <ul class="links">
        {#each links as l (l)}
          <li><button class="link" onclick={() => void openLink(l).catch(() => {})}>{l}</button></li>
        {/each}
      </ul>
    {/if}
    {#if text}
      <button class="link small" aria-expanded={showRaw} onclick={() => (showRaw = !showRaw)}>{showRaw ? "收起 winget 原文" : "查看 winget 原文"}</button>
      {#if showRaw}<pre class="raw">{text}</pre>{/if}
    {/if}
    <p class="note">只会记住你同意过；以后可以在「设置」里撤销。</p>
    <div class="acts">
      <span class="sp"></span>
      <button class="btn" onclick={declineAgreement}>取消</button>
      <button class="btn p" bind:this={okBtn} onclick={agree}>同意并继续</button>
    </div>
  </div>
</div>


<style>
  .scrim { position: fixed; inset: 0; background: rgb(0 0 0 / .28); display: grid; place-items: center; z-index: 60; padding: 16px; }
  .dialog { width: min(520px, calc(100vw - 32px)); max-height: calc(100vh - 32px); overflow: auto; background: var(--white); border: 1px solid var(--line); border-radius: 10px; padding: 20px; box-shadow: 0 12px 40px rgb(0 0 0 / .18); }
  h2 { font-size: 15px; font-weight: 600; margin-bottom: 8px; }
  .intro { font-size: 13px; color: var(--dim); line-height: 1.7; }
  .links { list-style: none; padding: 0; margin: 12px 0 0; display: flex; flex-direction: column; gap: 4px; }
  .link { border: 0; background: none; padding: 2px 0; color: var(--accent); font: inherit; font-size: 13px; cursor: pointer; text-align: left; word-break: break-all; }
  .link:hover { text-decoration: underline; }
  .link:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .small { margin-top: 10px; }
  .raw { margin-top: 6px; padding: 10px 12px; max-height: 160px; overflow: auto; background: var(--sunk); border: 1px solid var(--line); border-radius: 6px; font: 12.5px Consolas, monospace; color: var(--dim); white-space: pre-wrap; word-break: break-word; user-select: text; }
  .note { margin-top: 12px; font-size: 13px; color: var(--faint); }
  .acts { display: flex; align-items: center; gap: 8px; margin-top: 16px; }
  .sp { flex: 1; }
</style>
