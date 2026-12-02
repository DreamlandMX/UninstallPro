// 程序列表的全局状态：三个分类页面共用一份数据
import {
  listPrograms, loadIcons, loadLastUsed, loadLinkSummary, scanFootprints, scanSuspects,
  type Category, type Footprint, type LinkCounts, type Program, type SuspectInfo,
} from "./api";
import { loadTraces } from "./trace.svelte";

export const store = $state({
  programs: [] as Program[],
  icons: {} as Record<string, string>,
  lastUsed: {} as Record<string, number>,
  /** 真实占用，后台逐个算出来后填进来 */
  footprints: {} as Record<string, Footprint>,
  /** 还在计算占用 */
  scanning: false,
  /** 第几轮占用计算；空间页用它判断清理列表是否过时 */
  footprintRun: 0,
  linkCounts: {} as Record<string, LinkCounts>,
  /** 「值得留意」检查结果（含签名信息），后台查完后填进来 */
  suspects: {} as Record<string, SuspectInfo>,
  suspectsLoaded: false,
  loading: false,
  loaded: false,
  error: null as string | null,
});

export function countBy(c: Category): number {
  return store.programs.filter((p) => p.category === c).length;
}

let pending: Promise<void> | null = null;

/** 读取列表；随后在后台补上图标和最近使用时间。重复调用会复用进行中的请求。 */
export function refresh(): Promise<void> {
  pending ??= doRefresh().finally(() => (pending = null));
  return pending;
}

async function doRefresh() {
  store.loading = true;
  store.error = null;
  try {
    store.programs = await listPrograms();
    store.loaded = true;
  } catch (e) {
    store.error = String(e);
    return;
  } finally {
    store.loading = false;
  }
  void loadTraces();
  // 两件事互不依赖，各自失败也不影响列表
  loadLastUsed()
    .then((m) => (store.lastUsed = m))
    .catch(() => {});
  void loadAllIcons(store.programs.map((p) => p.id));
  void startFootprints();
  loadLinkSummary()
    .then((m) => (store.linkCounts = m))
    .catch(() => {});
  store.suspectsLoaded = false;
  scanSuspects()
    .then((list) => (store.suspects = Object.fromEntries(list.map((s) => [s.programId, s]))))
    .catch(() => {})
    .finally(() => (store.suspectsLoaded = true));
}

let stopFootprints: (() => void) | null = null;

async function startFootprints() {
  stopFootprints?.();
  store.footprints = {};
  store.scanning = true;
  store.footprintRun++;
  // 事件一个一个来，攒一小批再写进状态，免得几百次重绘
  let batch: Footprint[] = [];
  let timer: ReturnType<typeof setTimeout> | null = null;
  const flush = () => {
    timer = null;
    if (batch.length === 0) return;
    const next = { ...store.footprints };
    for (const f of batch) next[f.id] = f;
    batch = [];
    store.footprints = next;
  };
  try {
    stopFootprints = await scanFootprints(
      (f) => {
        batch.push(f);
        timer ??= setTimeout(flush, 250);
      },
      () => {
        flush();
        store.scanning = false;
      },
    );
  } catch {
    store.scanning = false;
  }
}

async function loadAllIcons(ids: string[]) {
  const BATCH = 40;
  for (let i = 0; i < ids.length; i += BATCH) {
    try {
      const got = await loadIcons(ids.slice(i, i + BATCH));
      store.icons = { ...store.icons, ...got };
    } catch {
      // 图标只是装饰，失败就显示首字母
    }
  }
}
