<script lang="ts">
  import { t } from "./i18n.svelte";
  // 删除方式：永久删除（默认）/ 移到回收站。选择会记住，各清理页共用。
  import { prefs, setDeleteMode } from "./prefs.svelte";

  let { disabled = false }: { disabled?: boolean } = $props();
</script>

<div class="seg" role="radiogroup" aria-label={t("删除方式", "How to delete")}>
  <button role="radio" aria-checked={prefs.deleteMode === "permanent"} class:on={prefs.deleteMode === "permanent"} {disabled} onclick={() => setDeleteMode("permanent")}>{t("永久删除", "Delete permanently")}</button>
  <button role="radio" aria-checked={prefs.deleteMode === "recycle"} class:on={prefs.deleteMode === "recycle"} {disabled} onclick={() => setDeleteMode("recycle")}>{t("移到回收站", "Move to Recycle Bin")}</button>
</div>

<style>
  .seg { display: inline-flex; border: 1px solid var(--line); border-radius: 6px; overflow: hidden; flex-shrink: 0; }
  .seg button { height: 28px; padding: 0 10px; border: 0; background: var(--white); color: var(--dim); font: inherit; font-size: 12px; cursor: pointer; white-space: nowrap; }
  .seg button + button { border-left: 1px solid var(--line); }
  .seg button:hover:not(:disabled) { color: var(--text); }
  .seg button.on { background: var(--navon); color: var(--text); font-weight: 600; }
  .seg button:disabled { cursor: default; opacity: .6; }
</style>
