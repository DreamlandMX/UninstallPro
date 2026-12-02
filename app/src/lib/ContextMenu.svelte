<script lang="ts">
  // 右键菜单：点菜单外、按 Esc、滚动或窗口失焦都会关掉
  import { onMount, tick } from "svelte";

  export interface MenuItem {
    label: string;
    disabled?: boolean;
    title?: string;
    primary?: boolean;
    run: () => void;
  }

  let { x, y, items, onclose }: { x: number; y: number; items: (MenuItem | "sep")[]; onclose: () => void } = $props();

  let el: HTMLDivElement | undefined = $state();
  let pos = $state({ left: 0, top: 0 });

  onMount(async () => {
    pos = { left: x, top: y };
    await tick();
    if (!el) return;
    // 贴着窗口边时往回挪，别出界
    const r = el.getBoundingClientRect();
    pos = {
      left: Math.max(4, Math.min(x, window.innerWidth - r.width - 4)),
      top: Math.max(4, Math.min(y, window.innerHeight - r.height - 4)),
    };
    el.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
  });

  function onDown(e: MouseEvent) {
    if (el && !el.contains(e.target as Node)) onclose();
  }
  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      onclose();
    }
  }
  function pick(it: MenuItem) {
    if (it.disabled) return;
    onclose();
    it.run();
  }
</script>

<svelte:window onmousedown={onDown} onkeydown={onKey} onblur={onclose} onresize={onclose} onwheel={onclose} />

<div class="menu" role="menu" bind:this={el} style:left="{pos.left}px" style:top="{pos.top}px">
  {#each items as it, i (i)}
    {#if it === "sep"}
      <div class="sep"></div>
    {:else}
      <button role="menuitem" class:primary={it.primary} disabled={it.disabled} title={it.title || null} onclick={() => pick(it)}>{it.label}</button>
    {/if}
  {/each}
</div>

<style>
  .menu {
    position: fixed; z-index: 50; min-width: 168px; padding: 4px; display: flex; flex-direction: column;
    background: var(--white); border: 1px solid var(--line); border-radius: 8px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, .12);
  }
  button {
    height: 30px; padding: 0 10px; border: 0; border-radius: 5px; background: none; color: var(--text);
    font: inherit; font-size: 13px; text-align: left; cursor: pointer; white-space: nowrap;
  }
  button:hover:not(:disabled), button:focus-visible { background: var(--hover); outline: 0; }
  button.primary { color: var(--accent); font-weight: 600; }
  button:disabled { color: var(--faint); cursor: default; }
  .sep { height: 1px; background: var(--line); margin: 4px 2px; }
</style>
