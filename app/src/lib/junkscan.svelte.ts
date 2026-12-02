// 垃圾清理页的状态：切换页面后保留扫描结果
import { cleanJunk, scanJunk, type DeleteMode, type Journal, type JunkCategory, type JunkItem } from "./api";

export const junk = $state({
  /** 用户要清理哪几类（扫描前后都能改） */
  cats: { system: true, software: true, registry: true, shortcut: true, traces: false } as Record<JunkCategory, boolean>,
  items: [] as JunkItem[],
  selected: [] as number[],
  scannedAt: null as number | null,
  scanning: false,
  cleaning: false,
  journal: null as Journal | null,
  error: null as string | null,
});

export async function scan() {
  if (junk.scanning || junk.cleaning) return;
  junk.scanning = true;
  junk.error = null;
  try {
    junk.items = await scanJunk();
    junk.selected = junk.items.filter((x) => x.checked).map((x) => x.id);
    junk.scannedAt = Date.now();
  } catch (e) {
    junk.error = String(e);
  } finally {
    junk.scanning = false;
  }
}

/** 只清理勾选了的分类里勾选了的行 */
export async function clean(mode: DeleteMode) {
  const ids = junk.items.filter((x) => junk.cats[x.category] && junk.selected.includes(x.id)).map((x) => x.id);
  if (junk.cleaning || ids.length === 0) return;
  junk.cleaning = true;
  junk.error = null;
  try {
    junk.journal = await cleanJunk(ids, mode);
    // 后端清理后丢弃了这次的扫描，旧编号不能再用
    junk.items = [];
    junk.selected = [];
    junk.scannedAt = null;
  } catch (e) {
    junk.error = String(e);
  } finally {
    junk.cleaning = false;
  }
}

export function done() {
  junk.journal = null;
}
