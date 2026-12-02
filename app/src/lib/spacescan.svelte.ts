// 空间页的状态：切换页面后保留扫描结果
import { cleanSpace, listSpaceItems, spaceSummary, type DeleteMode, type DriveUsage, type Journal, type SpaceItem } from "./api";
import { refresh, store } from "./inventory.svelte";

export const space = $state({
  drive: null as DriveUsage | null,
  items: [] as SpaceItem[],
  selected: [] as number[],
  /** 清理列表是根据第几轮占用计算算的；跟 store.footprintRun 不同就要重算 */
  loadedRun: -1,
  loading: false,
  cleaning: false,
  /** "overview" = 概览条形图；"list" = 清理列表 */
  view: "overview" as "overview" | "list",
  journal: null as Journal | null,
  error: null as string | null,
});

export async function loadDrive() {
  try {
    space.drive = await spaceSummary();
  } catch (e) {
    space.error = String(e);
  }
}

/** 算清理列表（要等程序占用都算完再调用） */
export async function loadItems() {
  if (space.loading || space.cleaning) return;
  space.loading = true;
  space.error = null;
  const run = store.footprintRun;
  try {
    space.items = await listSpaceItems();
    space.selected = space.items.filter((x) => x.checked && !x.blocked).map((x) => x.id);
    space.loadedRun = run;
  } catch (e) {
    space.error = String(e);
  } finally {
    space.loading = false;
  }
}

export async function clean(ids: number[], mode: DeleteMode) {
  if (space.cleaning || ids.length === 0) return;
  space.cleaning = true;
  space.error = null;
  try {
    space.journal = await cleanSpace(ids, mode);
    // 后端清理后丢弃了这次的列表，旧编号不能再用
    space.items = [];
    space.selected = [];
  } catch (e) {
    space.error = String(e);
  } finally {
    space.cleaning = false;
  }
}

/** 清理列表需要（重新）计算：占用已经算完，但列表是旧的 */
export function needsLoad(): boolean {
  return store.loaded && !store.scanning && space.loadedRun !== store.footprintRun && !space.loading && !space.cleaning;
}

/** 看完清理结果：回到概览，重新算占用和清理列表 */
export function done() {
  space.journal = null;
  space.view = "overview";
  void loadDrive();
  void refresh();
}
