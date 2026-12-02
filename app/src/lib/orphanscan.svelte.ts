// 孤儿项页的状态：切换页面后保留扫描结果，侧边栏也要读数量
import { cleanOrphanLinks, scanOrphanLinks, type DeleteMode, type Journal, type Leftover } from "./api";

export const orphans = $state({
  items: [] as Leftover[],
  selected: [] as number[],
  /** 上次扫描完成的时间；null = 还没扫过 */
  scannedAt: null as number | null,
  scanning: false,
  cleaning: false,
  journal: null as Journal | null,
  error: null as string | null,
});

export async function scan() {
  if (orphans.scanning || orphans.cleaning) return;
  orphans.scanning = true;
  orphans.error = null;
  orphans.journal = null;
  try {
    orphans.items = await scanOrphanLinks();
    orphans.selected = orphans.items.filter((x) => x.checked && !x.blocked).map((x) => x.id);
    orphans.scannedAt = Date.now();
  } catch (e) {
    orphans.error = String(e);
  } finally {
    orphans.scanning = false;
  }
}

export async function clean(ids: number[], mode: DeleteMode) {
  if (orphans.cleaning || ids.length === 0) return;
  orphans.cleaning = true;
  orphans.error = null;
  try {
    orphans.journal = await cleanOrphanLinks(ids, mode);
    // 后端清理后丢弃了这次扫描结果，旧编号不能再用
    orphans.items = [];
    orphans.selected = [];
  } catch (e) {
    orphans.error = String(e);
  } finally {
    orphans.cleaning = false;
  }
}
