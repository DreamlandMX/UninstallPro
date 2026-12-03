<script lang="ts">
  import { t } from "./i18n.svelte";
  import type { NavItem } from "./nav";
  let { item }: { item: NavItem } = $props();
</script>

<section class="main">
  <header class="head"><h1>{t(item.label, item.en)}</h1></header>
  <div class="empty">
    <p>{t(`这个页面在开发阶段 ${item.stage} 实现。`, `This page arrives in stage ${item.stage}.`)}</p>
  </div>
</section>

<style>
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--white); }
  .head { height: 56px; display: flex; align-items: center; padding: 0 20px; border-bottom: 1px solid var(--line); }
  .head h1 { font-size: 15px; font-weight: 600; }
  .empty { flex: 1; display: grid; place-items: center; color: var(--faint); }
</style>
