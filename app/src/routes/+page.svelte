<script lang="ts">
  import "$lib/theme.css";
  import { onMount } from "svelte";
  import Sidebar from "$lib/Sidebar.svelte";
  import Placeholder from "$lib/Placeholder.svelte";
  import Settings from "$lib/Settings.svelte";
  import Programs from "$lib/Programs.svelte";
  import Uninstall from "$lib/Uninstall.svelte";
  import BatchPage from "$lib/BatchPage.svelte";
  import { batch } from "$lib/batch.svelte";
  import History from "$lib/History.svelte";
  import Registry from "$lib/Registry.svelte";
  import Space from "$lib/Space.svelte";
  import Startup from "$lib/Startup.svelte";
  import Orphans from "$lib/Orphans.svelte";
  import Extensions from "$lib/Extensions.svelte";
  import Junk from "$lib/Junk.svelte";
  import { ui } from "$lib/flow.svelte";
  import { refresh } from "$lib/inventory.svelte";
  import AgreeDialog from "$lib/AgreeDialog.svelte";
  import { upd, startup } from "$lib/updates.svelte";
  import { ALL_NAV, navLabel } from "$lib/nav";
  import { theme, setTheme } from "$lib/theme.svelte";
  import { syncLang } from "$lib/i18n.svelte";

  const item = $derived(ALL_NAV.find((n) => n.id === ui.view)!);

  onMount(() => {
    // 让原生标题栏与保存的主题一致
    setTheme(theme.choice);
    // 先把界面语言告诉后端，后端生成的说明文字才会是同一种语言
    void syncLang().then(() => {
      void refresh();
      void startup();
    });
  });

  const CATEGORY = { programs: "program", store: "store", system: "system" } as const;
</script>

<div class="app">
  <Sidebar bind:current={ui.view} />
  {#if ui.view === "settings"}
    <Settings />
  {:else if ui.view === "programs" || ui.view === "store" || ui.view === "system"}
    {#key ui.view}<Programs category={CATEGORY[ui.view]} title={navLabel(item.id)} />{/key}
  {:else if ui.view === "junk"}
    <Junk />
  {:else if ui.view === "leftovers"}
    {#if batch.phase !== "idle"}<BatchPage />{:else}<Uninstall />{/if}
  {:else if ui.view === "registry"}
    <Registry />
  {:else if ui.view === "space"}
    <Space />
  {:else if ui.view === "startup"}
    <Startup />
  {:else if ui.view === "extensions"}
    <Extensions />
  {:else if ui.view === "orphans"}
    <Orphans />
  {:else if ui.view === "history"}
    {#key ui.view}<History />{/key}
  {:else}
    {#key ui.view}<Placeholder {item} />{/key}
  {/if}
</div>

{#if upd.agreement}
  <AgreeDialog text={upd.agreement.text} links={upd.agreement.links} />
{/if}

<svelte:window oncontextmenu={(e) => e.preventDefault()} />

<style>
  .app { display: flex; height: 100vh; }
</style>
