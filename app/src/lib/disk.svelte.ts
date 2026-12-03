// 空间页 · 整盘扫描的状态：切换页面后保留
import { t } from "./i18n.svelte";
import {
  cancelDiskScan, diskByType, diskChildren, diskOverview, diskTopFiles, listDrives, recyclePath, startDiskScan,
  type ByType, type DiskOverview, type DiskProgress, type DiskRow, type DriveInfo, type Journal,
} from "./api";

export type DiskView = "prog" | "fold" | "type" | "big";

export const disk = $state({
  drives: [] as DriveInfo[],
  /** 当前选中的盘，如 "C:" */
  drive: "",
  /** 正在扫描的盘；没有在扫是 "" */
  scanning: "",
  progress: null as DiskProgress | null,
  /** 最近一次扫描完成的盘的概况（后端只保留一次扫描） */
  overview: null as DiskOverview | null,
  view: "prog" as DiskView,
  /** 按文件夹：当前所在的文件夹编号 */
  cur: 0,
  crumbs: [] as [number, string][],
  me: null as DiskRow | null,
  /** 文件夹编号 → 下面的行；展开过的才有 */
  kids: {} as Record<number, DiskRow[]>,
  /** 展开着的文件夹编号 */
  open: [] as number[],
  top: null as DiskRow[] | null,
  /** 最大的文件：只看某个扩展名 */
  topExt: null as string | null,
  types: null as ByType | null,
  /** 选中的行：按各视图自己的键 */
  sel: null as string | null,
  loading: false,
  /** 放进回收站：正在处理的路径 */
  recycling: null as string | null,
  /** 最近一次放进回收站的结果 */
  lastJournal: null as Journal | null,
  error: null as string | null,
  /** 已自动扫过（每次启动只自动扫一次系统盘） */
  autoScanned: false,
});

/** 当前盘有扫描结果吗 */
export function scanned(): boolean {
  return !!disk.overview && disk.overview.drive === disk.drive;
}

export async function loadDrives() {
  try {
    disk.drives = await listDrives();
    if (!disk.drive) disk.drive = disk.drives.find((d) => d.system)?.drive ?? disk.drives[0]?.drive ?? "";
  } catch (e) {
    disk.error = String(e);
  }
}

let unlisten: (() => void) | null = null;

export async function scan(drive = disk.drive) {
  if (!drive) return;
  unlisten?.();
  unlisten = null;
  disk.scanning = drive;
  disk.progress = null;
  disk.error = null;
  try {
    unlisten = await startDiskScan(
      drive,
      (p) => {
        if (p.drive === disk.scanning) disk.progress = p;
      },
      (cancelled) => {
        unlisten?.();
        unlisten = null;
        disk.scanning = "";
        disk.progress = null;
        if (!cancelled) void afterScan();
      },
    );
  } catch (e) {
    disk.scanning = "";
    disk.error = String(e);
  }
}

export async function cancel() {
  await cancelDiskScan().catch(() => {});
}

function resetResults() {
  disk.cur = 0;
  disk.crumbs = [];
  disk.me = null;
  disk.kids = {};
  disk.open = [];
  disk.top = null;
  disk.types = null;
  disk.sel = null;
}

async function afterScan() {
  resetResults();
  await refreshOverview();
  await loadView();
}

export async function refreshOverview() {
  try {
    disk.overview = await diskOverview();
  } catch (e) {
    disk.error = String(e);
  }
}

/** 当前视图需要的数据（只在有扫描结果时读） */
export async function loadView() {
  if (!scanned()) return;
  disk.loading = true;
  disk.error = null;
  try {
    if (disk.view === "fold" && !disk.kids[disk.cur]) await enter(disk.cur);
    if (disk.view === "big" && !disk.top) disk.top = await diskTopFiles();
    if (disk.view === "type" && !disk.types) disk.types = await diskByType();
  } catch (e) {
    disk.error = String(e);
  } finally {
    disk.loading = false;
  }
}

/** 进入一个文件夹（按文件夹视图的根换成它） */
export async function enter(id: number) {
  const r = await diskChildren(id);
  disk.cur = id;
  disk.crumbs = r.crumbs;
  disk.me = r.me;
  disk.kids = { ...disk.kids, [id]: r.rows };
  disk.open = [];
  disk.sel = r.rows[0] ? rowKey(r.rows[0]) : null;
}

/** 展开 / 收起一个文件夹 */
export async function toggle(id: number) {
  if (disk.open.includes(id)) {
    disk.open = disk.open.filter((x) => x !== id);
    return;
  }
  if (!disk.kids[id]) {
    try {
      const r = await diskChildren(id);
      disk.kids = { ...disk.kids, [id]: r.rows };
    } catch (e) {
      disk.error = String(e);
      return;
    }
  }
  disk.open = [...disk.open, id];
}

export function rowKey(r: DiskRow): string {
  return r.rest ? `rest:${r.name}` : r.path;
}

/** 放进回收站；成功后重新读概况和当前视图 */
export async function recycle(row: DiskRow): Promise<boolean> {
  if (disk.recycling) return false;
  disk.recycling = row.path;
  disk.error = null;
  try {
    const j = await recyclePath(row.path);
    disk.lastJournal = j;
    const ok = j.items.some((e) => e.status === "done");
    if (!ok) disk.error = j.items[0]?.detail ?? t("没有删掉", "Not deleted");
    // 结构变了：清掉缓存的行，按原来的位置重新读
    const cur = disk.cur;
    const open = disk.open;
    disk.kids = {};
    disk.top = null;
    disk.types = null;
    await refreshOverview();
    if (disk.view === "fold") {
      try {
        await enter(cur);
      } catch {
        await enter(0);
      }
      for (const id of open) await toggle(id).catch(() => {});
    } else await loadView();
    return ok;
  } catch (e) {
    disk.error = String(e);
    return false;
  } finally {
    disk.recycling = null;
  }
}

export function setView(v: DiskView) {
  disk.view = v;
  disk.sel = null;
  void loadView();
}

export function setDrive(d: string) {
  if (d === disk.drive) return;
  disk.drive = d;
  disk.sel = null;
  if (!scanned()) resetResults();
}
