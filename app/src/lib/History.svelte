<script lang="ts">
  import { t } from "./i18n.svelte";
  import { listHistory, undoHistory, type Journal, type JournalEntry } from "./api";
  import { formatSize } from "./format";
  import { refresh } from "./inventory.svelte";

  let list = $state<Journal[] | null>(null);
  let error = $state<string | null>(null);
  let open = $state<string | null>(null);
  /** 正在确认还原的记录 */
  let asking = $state<string | null>(null);
  let working = $state<string | null>(null);
  let undoError = $state<Record<string, string>>({});

  $effect(() => {
    listHistory()
      .then((l) => (list = l))
      .catch((e) => (error = String(e)));
  });

  const KIND = $derived<Record<JournalEntry["kind"], string>>({
    file: t("文件", "File"), dir: t("文件夹", "Folder"), regKey: t("注册表键", "Registry key"), regValue: t("注册表值", "Registry value"),
    service: t("服务", "Service"), task: t("计划任务", "Task"),
  });

  function when(ms: number) {
    const d = new Date(ms);
    const pad = (n: number) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }
  const done = (j: Journal) => j.items.filter((e) => e.status === "done");
  /** 能还原的：永久删除的文件不算 */
  const restorable = (j: Journal) => done(j).filter((e) => !e.purged);
  const bytes = (j: Journal) =>
    done(j).reduce((a, e) => a + (e.kind === "file" || e.kind === "dir" ? (e.bytes ?? 0) : 0), 0);
  const failedRestores = (j: Journal) => j.items.filter((e) => e.restored && "Err" in e.restored).length;

  function status(e: JournalEntry): string {
    if (e.restored) return "Ok" in e.restored ? t("已还原", "Restored") : t("还原失败", "Restore failed");
    if (e.purged && e.status === "done") return t("永久删除，不能还原", "Deleted permanently; can't restore");
    return {
      done: t("已清理", "Cleaned"), skipped: t("跳过", "Skipped"), failed: t("失败", "Failed"), rebootPending: t("重启后删除", "Deleted after restart"),
    }[e.status];
  }

  async function undo(j: Journal) {
    asking = null;
    working = j.id;
    delete undoError[j.id];
    try {
      const nj = await undoHistory(j.id);
      list = list!.map((x) => (x.id === j.id ? nj : x));
      open = j.id;
      void refresh();
    } catch (e) {
      undoError[j.id] = String(e);
    }
    working = null;
  }
</script>

<section class="main">
  <header class="head"><h1>{t("卸载历史", "Uninstall history")}</h1></header>
  <div class="body">
    {#if error}
      <div class="empty err">{error}</div>
    {:else if list === null}
      <div class="empty">{t("正在读取…", "Loading…")}</div>
    {:else if list.length === 0}
      <div class="empty">{t("还没有卸载记录。", "No uninstalls yet.")}</div>
    {:else}
      <p class="hint">{t("移到回收站的文件，以及注册表、服务和计划任务都有备份，还原会把它们放回原处；回收站被清空后，文件就找不回来了。永久删除的文件不能还原。", "Files moved to the Recycle Bin, and registry entries, services and tasks, are backed up; restoring puts them back where they were. Once the Recycle Bin is emptied, those files are gone. Permanently deleted files can't be restored.")}</p>
      {#each list as j (j.id)}
        {@const n = done(j).length}
        {@const r = restorable(j).length}
        <div class="hrec" class:open={open === j.id}>
          <div class="rh">
            <button class="name" onclick={() => (open = open === j.id ? null : j.id)}>
              <span class="caret">{open === j.id ? "▾" : "▸"}</span>
              <span class="t">{j.program}</span>
              {#if !j.ranUninstaller && !j.source}<span class="tag">{t("强制删除", "Forced")}</span>{/if}
              {#if j.appx}<span class="tag">{t("商店应用", "Store app")}</span>{/if}
              {#if j.source === "cli"}<span class="tag">{t("命令行", "Command line")}</span>{/if}
            </button>
            <span class="dim num">{when(j.created)}</span>
            <span class="dim cnt">{t(`${n} 项`, `${n} ${n === 1 ? "item" : "items"}`)}{bytes(j) > 0 ? ` · ${formatSize(bytes(j))}` : ""}</span>
            <span class="act">
              {#if j.restoredAt}
                <span class="dim">{failedRestores(j) > 0 ? t(`已还原，${failedRestores(j)} 项失败`, `Restored; ${failedRestores(j)} failed`) : t("已还原", "Restored")}</span>
              {:else if r === 0}
                <span class="faint">{t("没有可还原的", "Nothing to restore")}</span>
              {:else if asking === j.id}
                <button class="btn" onclick={() => (asking = null)}>{t("取消", "Cancel")}</button>
                <button class="btn p" onclick={() => undo(j)}>{t("确认还原", "Confirm restore")}</button>
              {:else}
                <button class="btn" disabled={working !== null} onclick={() => (asking = j.id)}>
                  {working === j.id ? t("正在还原…", "Restoring…") : t("还原", "Restore")}
                </button>
              {/if}
            </span>
          </div>
          {#if undoError[j.id]}<p class="err pad">{undoError[j.id]}</p>{/if}
          {#if open === j.id}
            <div class="items">
              {#if j.source === "cli"}<p class="faint pad">{t("命令行卸载，未清理残留。", "Uninstalled from the command line; leftovers weren't cleaned.")}</p>{/if}
              {#if j.restorePoint}<p class="faint pad">{t("系统还原点：", "Restore point: ")}{j.restorePoint}</p>{/if}
              {#if j.appx}<p class="faint pad">{t("应用包本身不能从这里还原，需要时请从商店重新安装；下面的残留可以还原。", "The app package itself can't be restored here; reinstall it from the Store if needed. The leftovers below can be restored.")}</p>{/if}
              {#each j.items as e}
                <div class="row" title={e.detail ?? (e.restored && "Err" in e.restored ? e.restored.Err : "")}>
                  <span class="k faint">{KIND[e.kind]}</span>
                  <span class="mono" title={e.name ?? ""}>{e.value ? `${e.target}  →  ${e.value}` : e.kind === "service" ? (e.name ?? e.target) : e.target}</span>
                  <span class="s" class:wide={e.purged && !e.restored} class:bad={e.status === "failed" || (e.restored && "Err" in e.restored)}>{status(e)}</span>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {/each}
    {/if}
  </div>
</section>

<style>
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--white); }
  .head { height: 56px; display: flex; align-items: center; padding: 0 20px; border-bottom: 1px solid var(--line); flex-shrink: 0; }
  .head h1 { font-size: 15px; font-weight: 600; }
  .body { flex: 1; overflow: auto; padding: 0 20px 20px; }
  .empty { padding: 60px 0; text-align: center; color: var(--faint); }
  .hint { color: var(--dim); font-size: 12.5px; padding: 16px 0 6px; line-height: 1.6; }
  .err { color: var(--red); font-size: 12.5px; }
  .pad { padding: 6px 0 6px 22px; font-size: 12.5px; }

  .hrec { border-bottom: 1px solid var(--line); }
  .rh { display: flex; align-items: center; gap: 16px; height: 48px; font-size: 12.5px; }
  .name { flex: 1; min-width: 0; display: flex; align-items: center; gap: 8px; background: none; border: 0; padding: 0; text-align: left; cursor: pointer; color: var(--text); font: inherit; height: 100%; }
  .name .t { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .caret { width: 12px; color: var(--faint); font-size: 10px; }
  .tag { white-space: nowrap; flex-shrink: 0; font-size: 11px; color: var(--dim); border: 1px solid var(--line); border-radius: 4px; padding: 0 5px; }
  .cnt { width: 120px; text-align: right; }
  .act { width: 190px; display: flex; justify-content: flex-end; gap: 6px; }

  .items { padding-bottom: 10px; }
  .row { display: flex; align-items: center; gap: 12px; height: 32px; padding-left: 22px; border-top: 1px solid var(--line2); font-size: 12.5px; }
  .row .k { width: 64px; flex-shrink: 0; }
  .row .mono { flex: 1; min-width: 0; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row .s { width: 80px; text-align: right; color: var(--dim); }
  .row .s.bad { color: var(--red); }
  .row .s.wide { width: 130px; color: var(--faint); }
</style>
