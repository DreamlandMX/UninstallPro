<script lang="ts">
  import { t } from "./i18n.svelte";
  // 清理建议标签，让不熟悉的人一眼知道哪些放心删
  let { level }: { level: "ok" | "mid" | "no" } = $props();
  const TEXT = $derived({ ok: t("推荐清理", "Safe to clean"), mid: t("看情况", "Your call"), no: t("不建议", "Not advised") });
</script>

<span class="rec {level}">{TEXT[level]}</span>
