<script lang="ts">
  import { i18n, t, setLang, type LangChoice } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { theme, setTheme, type ThemeChoice } from "./theme.svelte";
  import { upd, probe, setAutoCheck, revokeAgreement } from "./updates.svelte";
  import { openLogFolder } from "./api";
  import { formatSize } from "./format";
  import { appUpd, setAppAuto, checkApp, installApp } from "./appupdate.svelte";

  void probe();

  const choices = $derived<{ id: ThemeChoice; label: string }[]>([
    { id: "system", label: t("跟随系统", "System") },
    { id: "light", label: t("浅色", "Light") },
    { id: "dark", label: t("深色", "Dark") },
  ]);
  const langs = $derived<{ id: LangChoice; label: string }[]>([
    { id: "system", label: t("跟随系统", "System") },
    { id: "zh", label: "中文" },
    { id: "en", label: "English" },
  ]);

  const progress = $derived(appUpd.total ? `${formatSize(appUpd.done)} / ${formatSize(appUpd.total)}` : appUpd.done ? formatSize(appUpd.done) : "");

  let info = $state<{ version: string; elevated: boolean } | null>(null);
  invoke<{ version: string; elevated: boolean }>("app_info")
    .then((r) => (info = r))
    .catch(() => {});
</script>

<section class="main">
  <header class="head"><h1>{t("设置", "Settings")}</h1></header>
  <div class="body">
    <div class="row">
      <div>
        <div>语言 / Language</div>
        <div class="sub">{t("默认跟随 Windows 显示语言", "Follows the Windows display language by default")}</div>
      </div>
      <div class="seg" role="radiogroup" aria-label="语言 / Language">
        {#each langs as l (l.id)}
          <button role="radio" aria-checked={i18n.choice === l.id} class:on={i18n.choice === l.id} onclick={() => setLang(l.id)}>{l.label}</button>
        {/each}
      </div>
    </div>
    <div class="row">
      <div>
        <div>{t("外观", "Appearance")}</div>
        <div class="sub">{t("深色或浅色，默认跟随 Windows 设置", "Dark or light; follows Windows by default")}</div>
      </div>
      <div class="seg">
        {#each choices as c (c.id)}
          <button class:on={theme.choice === c.id} onclick={() => setTheme(c.id)}>{c.label}</button>
        {/each}
      </div>
    </div>
    <div class="row">
      <div>
        <div>{t("启动时检查程序更新", "Check for program updates at startup")}</div>
        <div class="sub">
          {#if upd.version === null}
            {t("系统里没有 winget（部分 LTSC、Server 版本没有），检查更新和导出 winget 清单不可用", "winget isn't installed (some LTSC and Server editions lack it), so update checks and winget list export are unavailable")}
          {:else}
            {t(
              `用 Windows 自带的 winget${upd.version ? `（${upd.version}）` : ""}查哪些程序有新版本。只有 winget 会联网`,
              `Uses winget, which comes with Windows${upd.version ? ` (${upd.version})` : ""}, to see which programs have new versions. Only winget goes online`,
            )}
          {/if}
        </div>
      </div>
      {#if upd.version}
        <div class="seg" role="group" aria-label={t("启动时检查程序更新", "Check for program updates at startup")}>
          <button class:on={!upd.autoCheck} aria-pressed={!upd.autoCheck} onclick={() => setAutoCheck(false)}>{t("关", "Off")}</button>
          <button class:on={upd.autoCheck} aria-pressed={upd.autoCheck} onclick={() => setAutoCheck(true)}>{t("开", "On")}</button>
        </div>
      {/if}
    </div>
    {#if upd.version && upd.agreed}
      <div class="row">
        <div>
          <div>{t("winget 协议", "winget terms")}</div>
          <div class="sub">{t("已同意 winget 软件源协议；撤销后，下次检查或更新时会再问你", "You agreed to the winget source terms. If you withdraw, you'll be asked again on the next check or update")}</div>
        </div>
        <button class="btn" onclick={revokeAgreement}>{t("撤销同意", "Withdraw")}</button>
      </div>
    {/if}
    <div class="row">
      <div>
        <div>{t("UninstallPro 新版本", "UninstallPro updates")}</div>
        <div class="sub">
          {#if appUpd.installing}
            {t(
              `正在下载新版本${progress ? `（${progress}）` : ""}，下载完会关闭程序并安装，装好后自动重新打开`,
              `Downloading the new version${progress ? ` (${progress})` : ""}. When it finishes, UninstallPro closes, installs it and reopens`,
            )}
          {:else if appUpd.error}
            <span class="warn">{t("检查或下载失败：", "Check or download failed: ")}{appUpd.error}</span>
          {:else if appUpd.result === "latest"}
            {t("已是最新版本", "You're up to date")}
          {:else if appUpd.result}
            {t("有新版本 ", "New version ")}{appUpd.result.version}{appUpd.result.notes ? t(`：${appUpd.result.notes}`, `: ${appUpd.result.notes}`) : ""}
          {:else}
            {t("打开后每次启动访问 GitHub 查一次；关着时只有点「现在检查」才会联网", "When on, checks GitHub at every startup. When off, it only goes online when you click Check now")}
          {/if}
        </div>
      </div>
      <div class="acts">
        {#if appUpd.result && appUpd.result !== "latest"}
          <button class="btn p" disabled={appUpd.installing} onclick={() => void installApp()}>
            {appUpd.result.portable ? t("打开下载页", "Open download page") : appUpd.installing ? t("正在更新…", "Updating…") : t("更新并重启", "Update and restart")}
          </button>
        {:else}
          <button class="btn" disabled={appUpd.checking} onclick={() => void checkApp()}>{appUpd.checking ? t("正在检查…", "Checking…") : t("现在检查", "Check now")}</button>
        {/if}
        <div class="seg" role="group" aria-label={t("启动时检查 UninstallPro 新版本", "Check for UninstallPro updates at startup")}>
          <button class:on={!appUpd.auto} aria-pressed={!appUpd.auto} onclick={() => setAppAuto(false)}>{t("关", "Off")}</button>
          <button class:on={appUpd.auto} aria-pressed={appUpd.auto} onclick={() => setAppAuto(true)}>{t("开", "On")}</button>
        </div>
      </div>
    </div>
    <div class="row">
      <div>
        <div>{t("运行日志", "Logs")}</div>
        <div class="sub">{t("出错时的记录，保留 14 天。里面有文件路径和程序名，发给别人前请自己看一遍", "Error records, kept for 14 days. They include file paths and program names, so look them over before sending them to anyone")}</div>
      </div>
      <button class="btn" onclick={() => openLogFolder().catch(() => {})}>{t("打开日志文件夹", "Open log folder")}</button>
    </div>
    <div class="row">
      <div>
        <div>{t("关于", "About")}</div>
        <div class="sub">UninstallPro {info?.version ?? ""}</div>
      </div>
      {#if info}
        <span class={info.elevated ? "dim" : "warn"}>
          {info.elevated ? t("已以管理员身份运行", "Running as administrator") : t("未以管理员身份运行，部分功能不可用", "Not running as administrator; some features are unavailable")}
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
