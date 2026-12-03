<script lang="ts">
  import { t } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { NAV_MAIN, NAV_TOOLS, NAV_FOOT, type NavItem, type ViewId } from "./nav";
  import { store, countBy } from "./inventory.svelte";
  import { reg } from "./regscan.svelte";
  import { orphans } from "./orphanscan.svelte";
  import { hasAppUpdate } from "./appupdate.svelte";

  const COUNT: Partial<Record<ViewId, "program" | "store" | "system">> = {
    programs: "program", store: "store", system: "system",
  };

  let { current = $bindable() }: { current: ViewId } = $props();
</script>

{#snippet item(n: NavItem)}
  <button class="nav" class:on={current === n.id} onclick={() => (current = n.id)}>
    <Icon name={n.icon} />{t(n.label, n.en)}
    {#if store.loaded && COUNT[n.id]}<span class="n">{countBy(COUNT[n.id]!)}</span>{/if}
    {#if n.id === "registry" && reg.scannedAt !== null && !reg.journal}<span class="n">{reg.findings.length}</span>{/if}
    {#if n.id === "orphans" && orphans.scannedAt !== null && !orphans.journal}<span class="n">{orphans.items.length}</span>{/if}
    {#if n.id === "settings" && hasAppUpdate()}<span class="new">{t("新版本", "New")}</span>{/if}
  </button>
{/snippet}

<nav class="side">
  {#each NAV_MAIN as n (n.id)}{@render item(n)}{/each}
  <div class="gap"></div>
  {#each NAV_TOOLS as n (n.id)}{@render item(n)}{/each}
  <div class="foot">
    {#each NAV_FOOT as n (n.id)}{@render item(n)}{/each}
  </div>
</nav>

<style>
  .side {
    width: 200px; flex-shrink: 0; background: var(--side);
    border-right: 1px solid var(--line); padding: 10px 8px;
    display: flex; flex-direction: column; gap: 1px;
  }
  .nav {
    display: flex; align-items: center; gap: 10px; height: 32px; padding: 0 10px;
    border: 0; border-radius: 5px; background: transparent; color: var(--dim);
    cursor: pointer; white-space: nowrap; text-align: left; width: 100%;
  }
  .nav:hover { background: var(--hover); }
  .nav.on { background: var(--navon); color: var(--text); }
  .nav.on :global(svg) { color: var(--accent); }
  .n { margin-left: auto; font-size: 12px; color: var(--faint); font-variant-numeric: tabular-nums; }
  .new { margin-left: auto; font-size: 12px; color: var(--accent); }
  .gap { height: 14px; }
  .foot { margin-top: auto; display: flex; flex-direction: column; gap: 1px; }
</style>
