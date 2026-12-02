<script lang="ts">
  // 清理建议标签，让不熟悉的人一眼知道哪些放心删
  let { level }: { level: "ok" | "mid" | "no" } = $props();
  const TEXT = { ok: "推荐清理", mid: "看情况", no: "不建议" };
</script>

<span class="rec {level}">{TEXT[level]}</span>
