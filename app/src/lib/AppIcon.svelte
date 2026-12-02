<script lang="ts">
  import { initials } from "./format";
  let { name, src, size = 22 }: { name: string; src?: string; size?: number } = $props();
</script>

{#if src}
  <img class="icon img" {src} alt="" style:width="{size}px" style:height="{size}px" draggable="false" />
{:else}
  <span class="icon" style:width="{size}px" style:height="{size}px" style:font-size="{Math.round(size * 0.46)}px"
    >{initials(name)}</span
  >
{/if}

<style>
  .icon {
    border-radius: 5px; background: var(--track); color: var(--dim);
    display: grid; place-items: center; font-weight: 600; flex-shrink: 0; line-height: 1;
  }
  .img { background: transparent; object-fit: contain; border-radius: 0; }
</style>
