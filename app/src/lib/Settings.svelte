<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { theme, setTheme, type ThemeChoice } from "./theme.svelte";
  import { upd, probe, setAutoCheck, revokeAgreement } from "./updates.svelte";
  import { openLogFolder } from "./api";
  import { formatSize } from "./format";
  import { appUpd, setAppAuto, checkApp, installApp } from "./appupdate.svelte";

  void probe();

  const choices: { id: ThemeChoice; label: string }[] = [
    { id: "system", label: "跟随系统" },
    { id: "light", label: "浅色" },
    { id: "dark", label: "深色" },
  ];

  let info = $state<{ version: string; elevated: boolean } | null>(null);
  invoke<{ version: string; elevated: boolean }>("app_info")
    .then((r) => (info = r))
    .catch(() => {});
</script>

<section class="main">
  <header class="head"><h1>设置</h1></header>
  <div class="body">
    <div class="row">
      <div>
        <div>外观</div>
        <div class="sub">深色或浅色，默认跟随 Windows 设置</div>
      </div>
      <div class="seg">
        {#each choices as c (c.id)}
          <button class:on={theme.choice === c.id} onclick={() => setTheme(c.id)}>{c.label}</button>
        {/each}
      </div>
    </div>
    <div class="row">
      <div>
        <div>启动时检查程序更新</div>
        <div class="sub">
          {#if upd.version === null}
            系统里没有 winget（部分 LTSC、Server 版本没有），检查更新和导出 winget 清单不可用
          {:else}
            用 Windows 自带的 winget{upd.version ? `（${upd.version}）` : ""}查哪些程序有新版本。只有 winget 会联网
          {/if}
        </div>
      </div>
      {#if upd.version}
        <div class="seg" role="group" aria-label="启动时检查程序更新">
          <button class:on={!upd.autoCheck} aria-pressed={!upd.autoCheck} onclick={() => setAutoCheck(false)}>关</button>
          <button class:on={upd.autoCheck} aria-pressed={upd.autoCheck} onclick={() => setAutoCheck(true)}>开</button>
        </div>
      {/if}
    </div>
    {#if upd.version && upd.agreed}
      <div class="row">
        <div>
          <div>winget 协议</div>
          <div class="sub">已同意 winget 软件源协议；撤销后，下次检查或更新时会再问你</div>
        </div>
        <button class="btn" onclick={revokeAgreement}>撤销同意</button>
      </div>
    {/if}
    <div class="row">
      <div>
        <div>UninstallPro 新版本</div>
        <div class="sub">
          {#if appUpd.installing}
            正在下载新版本{appUpd.total ? `（${formatSize(appUpd.done)} / ${formatSize(appUpd.total)}）` : appUpd.done ? `（${formatSize(appUpd.done)}）` : ""}，下载完会关闭程序并安装，装好后自动重新打开
          {:else if appUpd.error}
            <span class="warn">检查或下载失败：{appUpd.error}</span>
          {:else if appUpd.result === "latest"}
            已是最新版本
          {:else if appUpd.result}
            有新版本 {appUpd.result.version}{appUpd.result.notes ? `：${appUpd.result.notes}` : ""}
          {:else}
            打开后每次启动访问 GitHub 查一次；关着时只有点「现在检查」才会联网
          {/if}
        </div>
      </div>
      <div class="acts">
        {#if appUpd.result && appUpd.result !== "latest"}
          <button class="btn p" disabled={appUpd.installing} onclick={() => void installApp()}>
            {appUpd.result.portable ? "打开下载页" : appUpd.installing ? "正在更新…" : "更新并重启"}
          </button>
        {:else}
          <button class="btn" disabled={appUpd.checking} onclick={() => void checkApp()}>{appUpd.checking ? "正在检查…" : "现在检查"}</button>
        {/if}
        <div class="seg" role="group" aria-label="启动时检查 UninstallPro 新版本">
          <button class:on={!appUpd.auto} aria-pressed={!appUpd.auto} onclick={() => setAppAuto(false)}>关</button>
          <button class:on={appUpd.auto} aria-pressed={appUpd.auto} onclick={() => setAppAuto(true)}>开</button>
        </div>
      </div>
    </div>
    <div class="row">
      <div>
        <div>运行日志</div>
        <div class="sub">出错时的记录，保留 14 天。里面有文件路径和程序名，发给别人前请自己看一遍</div>
      </div>
      <button class="btn" onclick={() => openLogFolder().catch(() => {})}>打开日志文件夹</button>
    </div>
    <div class="row">
      <div>
        <div>关于</div>
        <div class="sub">UninstallPro {info?.version ?? ""}</div>
      </div>
      {#if info}
        <span class={info.elevated ? "dim" : "warn"}>
          {info.elevated ? "已以管理员身份运行" : "未以管理员身份运行，部分功能不可用"}
        </span>
      {/if}
    </div>
  </div>
</section>

<style>
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--white); }
  .head { height: 56px; display: flex; align-items: center; padding: 0 20px; border-bottom: 1px solid var(--line); }
  .head h1 { font-size: 15px; font-weight: 600; }
  .body { padding: 0 20px; max-width: 760px; }
  .row {
    display: flex; align-items: center; justify-content: space-between; gap: 20px;
    min-height: 64px; border-bottom: 1px solid var(--line2);
  }
  .sub { color: var(--faint); font-size: 12.5px; }
  .warn { color: var(--red); font-size: 12.5px; }
  .acts { display: flex; align-items: center; gap: 10px; flex-shrink: 0; }
  .acts .btn { white-space: nowrap; }
  .seg { display: flex; gap: 2px; background: var(--hover); border-radius: 6px; padding: 2px; }
  .seg button {
    border: 0; background: transparent; color: var(--dim); font-size: 12.5px;
    padding: 4px 12px; border-radius: 4px; cursor: pointer;
  }
  .seg button.on { background: var(--white); color: var(--text); box-shadow: 0 0 0 1px var(--line); }
</style>
