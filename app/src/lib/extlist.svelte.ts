// 「浏览器扩展」页的状态：切换页面后保留列表
import { listExtensions, openExtensionPage, removeExtPolicy, type Extension, type Journal, type PolicyEntry } from "./api";
import { t } from "./i18n.svelte";

export const exts = $state({
  items: [] as Extension[],
  loaded: false,
  loading: false,
  error: null as string | null,
  /** uid → 打开管理页失败的原因 */
  openErrors: {} as Record<string, string>,
  /** 正在删除的策略（key|value） */
  removing: null as string | null,
  /** 最近一次删除策略的结果 */
  removed: null as { journal: Journal; ext: string } | null,
  removeError: null as string | null,
});

export const policyKey = (p: PolicyEntry) => `${p.key}|${p.value}`;

export async function load() {
  if (exts.loading) return;
  exts.loading = true;
  exts.error = null;
  try {
    exts.items = await listExtensions();
    exts.loaded = true;
    exts.openErrors = {};
  } catch (e) {
    exts.error = String(e);
  } finally {
    exts.loading = false;
  }
}

export async function openPage(e: Extension) {
  const { [e.uid]: _, ...rest } = exts.openErrors;
  exts.openErrors = rest;
  try {
    await openExtensionPage(e.uid);
  } catch (err) {
    exts.openErrors = { ...exts.openErrors, [e.uid]: String(err) };
  }
}

export async function removePolicy(e: Extension, p: PolicyEntry) {
  if (exts.removing) return;
  exts.removing = policyKey(p);
  exts.removeError = null;
  exts.removed = null;
  try {
    const journal = await removeExtPolicy(p.key, p.value);
    const failed = journal.items.find((i) => i.status !== "done");
    if (failed) exts.removeError = failed.detail ?? t("没有删除成功", "Couldn't remove it");
    else exts.removed = { journal, ext: e.name ?? e.extId };
    exts.removing = null;
    await load();
  } catch (err) {
    exts.removeError = String(err);
  } finally {
    exts.removing = null;
  }
}
