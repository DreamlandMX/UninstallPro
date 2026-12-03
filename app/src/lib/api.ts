// 与 Rust 后端的接口。浏览器里预览（不在 Tauri 中）时使用 mock 数据。
import { invoke as rawInvoke, type InvokeArgs } from "@tauri-apps/api/core";
import { t } from "./i18n.svelte";

// 所有命令都从这里调用：失败时把命令名和错误记进运行日志（%LOCALAPPDATA%/UninstallPro/logs），再照常抛给调用方。
// 同一个错误 10 秒内只记一次，免得轮询类的命令刷屏。
let lastLogged = { text: "", at: 0 };
async function invoke<T>(cmd: string, args?: InvokeArgs): Promise<T> {
  try {
    return await rawInvoke<T>(cmd, args);
  } catch (e) {
    const text = t(`${cmd} 失败：`, `${cmd} failed: `) + (e instanceof Error ? e.message : String(e));
    const now = Date.now();
    if (text !== lastLogged.text || now - lastLogged.at > 10_000) {
      lastLogged = { text, at: now };
      rawInvoke("log_frontend", { level: "error", message: text }).catch(() => {});
    }
    throw e;
  }
}

// ---- UninstallPro 自己的更新 ----

export interface AppUpdate {
  version: string;
  notes: string | null;
  /** 单文件版：不能自动替换，只打开下载页 */
  portable: boolean;
  /** 发布页 */
  page: string;
}

/** 浏览器预览：?appupdate 模拟有新版本（=portable 模拟单文件版） */
function mockAppUpdate(): AppUpdate | null {
  const q = new URLSearchParams(location.search).get("appupdate");
  if (q === null) return null;
  return {
    version: "1.1.0",
    notes: t("修复了几个问题。", "Fixed a few issues."),
    portable: q === "portable",
    page: "https://github.com/DreamlandMX/UninstallPro/releases/latest",
  };
}

/** 访问 GitHub 查新版本；没有新版本时返回 null */
export async function appUpdateCheck(): Promise<AppUpdate | null> {
  if (!inTauri) {
    await new Promise((r) => setTimeout(r, 600));
    return mockAppUpdate();
  }
  return invoke<AppUpdate | null>("app_update_check");
}

/** 下载、校验签名并运行安装包；成功后程序会退出 */
export async function appUpdateInstall(): Promise<void> {
  if (!inTauri) {
    await new Promise((r) => setTimeout(r, 1500));
    throw new Error(t("浏览器预览里不能安装", "Can't install in the browser preview"));
  }
  return invoke<void>("app_update_install");
}

export async function onAppUpdateProgress(f: (p: { done: number; total: number | null }) => void): Promise<() => void> {
  if (!inTauri) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<{ done: number; total: number | null }>("app-update-progress", (e) => f(e.payload));
}

/** 在资源管理器里打开日志文件夹（选中今天的日志） */
export async function openLogFolder(): Promise<void> {
  if (!inTauri) return;
  await revealInFolder(await invoke<string>("log_file"));
}

export type Category = "program" | "store" | "system";

export interface Program {
  id: string;
  name: string;
  publisher: string | null;
  version: string | null;
  category: Category;
  kind: "win32" | "msi" | "appx";
  scope: "machine" | "user";
  arch: "x64" | "x86" | null;
  /** YYYY-MM-DD */
  installDate: string | null;
  installLocation: string | null;
  locationGuessed: boolean;
  /** 字节；注册表 EstimatedSize，常常不准 */
  declaredSize: number | null;
  uninstallCmd: string | null;
  quietUninstallCmd: string | null;
  regKey: string | null;
  familyName: string | null;
  /** 正在运行的 UninstallPro 自己：不能在这里卸载 */
  isSelf?: boolean;
}

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

// 界面代码自己出的错（没被捕获的异常）也记进日志
if (inTauri) {
  const report = (what: string) =>
    rawInvoke("log_frontend", { level: "error", message: t(`界面出错：${what}`, `UI error: ${what}`) }).catch(() => {});
  window.addEventListener("error", (e) => report(`${e.message}（${e.filename}:${e.lineno}）`));
  window.addEventListener("unhandledrejection", (e) => {
    const r = e.reason;
    report(r instanceof Error ? `${r.message}\n${r.stack ?? ""}` : String(r));
  });
}

export async function listPrograms(): Promise<Program[]> {
  if (!inTauri) return (await import("./mock")).MOCK_PROGRAMS;
  return invoke<Program[]>("list_programs");
}

/** id → PNG data URL；没有图标的 id 不在结果里 */
export async function loadIcons(ids: string[]): Promise<Record<string, string>> {
  if (!inTauri) return {};
  return invoke<Record<string, string>>("load_icons", { ids });
}

/** id → 最近运行（Unix 毫秒） */
export async function loadLastUsed(): Promise<Record<string, number>> {
  if (!inTauri) return (await import("./mock")).mockLastUsed();
  return invoke<Record<string, number>>("load_last_used");
}

export async function revealInFolder(path: string): Promise<void> {
  if (!inTauri) return;
  const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
  await revealItemInDir(path);
}

// ---- 阶段 2：真实占用、关联项、注册表 ----

export type PartKind = "install" | "roaming" | "local" | "localLow" | "programData" | "package";

export interface Part {
  kind: PartKind;
  path: string;
  bytes: number;
  /** 其中缓存 / 日志 / 临时文件 */
  cacheBytes: number;
  files: number;
  /** 这个文件夹也被别的程序认领 */
  shared: boolean;
}

export interface Footprint {
  id: string;
  total: number;
  parts: Part[];
  /** 有文件夹读不了，结果偏小 */
  partial: boolean;
}

export type LinkKind = "service" | "driver" | "task" | "startup" | "contextMenu" | "fileAssoc" | "appPath";

export interface LinkItem {
  kind: LinkKind;
  name: string;
  target: string;
  location: string;
  note: string | null;
}

export interface LinkCounts {
  services: number;
  tasks: number;
  startup: number;
  contextMenu: number;
  fileAssoc: number;
}

export interface RegKeyItem {
  path: string;
  values: number;
  capped: boolean;
  why: string;
}

export interface Details {
  links: LinkItem[];
  registry: RegKeyItem[];
}

/**
 * 开始在后台计算全部程序的真实占用。每算完一个调用 onOne，全部完成调用 onDone。
 * 返回取消监听的函数。
 */
export async function scanFootprints(onOne: (f: Footprint) => void, onDone: () => void): Promise<() => void> {
  if (!inTauri) {
    const { mockFootprints } = await import("./mock");
    let stopped = false;
    const all = mockFootprints();
    all.forEach((f, i) => setTimeout(() => !stopped && onOne(f), 150 + i * 120));
    setTimeout(() => !stopped && onDone(), 200 + all.length * 120);
    return () => (stopped = true);
  }
  const { listen } = await import("@tauri-apps/api/event");
  const un1 = await listen<Footprint>("footprint", (e) => onOne(e.payload));
  const un2 = await listen("footprint-done", () => onDone());
  await invoke("scan_footprints");
  return () => {
    un1();
    un2();
  };
}

export async function loadLinkSummary(): Promise<Record<string, LinkCounts>> {
  if (!inTauri) return (await import("./mock")).mockLinkSummary();
  return invoke<Record<string, LinkCounts>>("load_link_summary");
}

export async function getDetails(id: string): Promise<Details> {
  if (!inTauri) return (await import("./mock")).mockDetails(id);
  return invoke<Details>("get_details", { id });
}

// ---------- 阶段 3：卸载与残留 ----------

export type LeftoverKind = "file" | "dir" | "regKey" | "regValue" | "service" | "task";
export type Confidence = "high" | "medium" | "low";

export interface Leftover {
  id: number;
  kind: LeftoverKind;
  target: string;
  value: string | null;
  name: string | null;
  bytes: number | null;
  confidence: Confidence;
  reason: string;
  checked: boolean;
  /** 不能删的原因（受保护、含有其他程序……） */
  blocked: string | null;
  /** 孤儿项里的驱动 */
  driver?: boolean;
}

export type EntryStatus = "done" | "skipped" | "failed" | "rebootPending";

export interface JournalEntry {
  kind: LeftoverKind;
  target: string;
  value: string | null;
  name: string | null;
  bytes: number | null;
  status: EntryStatus;
  detail: string | null;
  backup: string | null;
  recycled: string | null;
  /** 用户选了永久删除：已经删掉，不能还原 */
  purged?: boolean;
  restored: { Ok: null } | { Err: string } | null;
}

export interface Journal {
  id: string;
  program: string;
  publisher: string | null;
  version: string | null;
  created: number;
  ranUninstaller: boolean;
  restorePoint: string | null;
  items: JournalEntry[];
  restoredAt: number | null;
  /** "registry" = 注册表页；"space" = 空间页；"orphans" = 孤儿项页；"junk" = 垃圾清理页；"extensions" = 浏览器扩展页；没有 = 卸载流程 */
  source?: string | null;
  /** 卸载的是商店应用：应用包本身已移除，不能还原 */
  appx?: boolean;
  /** 批量卸载：同一批的记录共用这个编号 */
  batch?: string | null;
}

export type RpResult =
  | { status: "created"; note: string | null }
  | { status: "disabled"; message: string }
  | { status: "skipped"; message: string }
  | { status: "failed"; message: string };

export interface RunResult {
  outcome: "finished" | "stillRegistered" | "stopped";
  exitCode: number | null;
}

export interface BeginInfo {
  name: string;
  commandLine: string | null;
  force: boolean;
}

async function mock() {
  return (await import("./mock")).mockStage3;
}

export async function beginUninstall(id: string, force: boolean): Promise<BeginInfo> {
  if (!inTauri) return (await mock()).begin(id, force);
  return invoke<BeginInfo>("begin_uninstall", { id, force });
}

export async function createRestorePoint(): Promise<RpResult> {
  if (!inTauri) return (await mock()).restorePoint();
  return invoke<RpResult>("create_restore_point");
}

/** 运行卸载程序并等待结束；超过 10 分钟调用 onLong */
export async function runUninstaller(onLong: () => void): Promise<RunResult> {
  if (!inTauri) return (await mock()).run(onLong);
  const { listen } = await import("@tauri-apps/api/event");
  const un = await listen("uninstall-long", () => onLong());
  try {
    return await invoke<RunResult>("run_uninstaller");
  } finally {
    un();
  }
}

export async function stopWaiting(): Promise<void> {
  if (!inTauri) return (await mock()).stop();
  return invoke("stop_waiting");
}

export async function stillRegistered(): Promise<boolean> {
  if (!inTauri) return false;
  return invoke<boolean>("still_registered");
}

export async function scanLeftovers(): Promise<Leftover[]> {
  if (!inTauri) return (await mock()).scan();
  return invoke<Leftover[]>("scan_leftovers");
}

/** 文件怎么删：移到回收站，或永久删除。注册表总是先备份再删 */
export type DeleteMode = "recycle" | "permanent";

export async function cleanLeftovers(ids: number[], mode: DeleteMode): Promise<Journal> {
  if (!inTauri) return (await mock()).clean(ids, mode);
  return invoke<Journal>("clean_leftovers", { ids, mode });
}

export async function endUninstall(): Promise<void> {
  if (!inTauri) return;
  return invoke("end_uninstall");
}

// ---------- 批量卸载 ----------

export type BatchState = "waiting" | "running" | "finished" | "stillRegistered" | "skipped" | "failed";

export interface BatchItem {
  id: string;
  name: string;
  state: BatchState;
  error: string | null;
  exitCode: number | null;
  /** 有不弹界面的卸载方式 */
  canQuiet: boolean;
  /** 这次用的是静默卸载 */
  ranQuiet: boolean;
  appx: boolean;
}

export interface BatchGroup {
  /** 在批次里的位置 */
  item: number;
  id: string;
  name: string;
  /** 编号整批唯一 */
  leftovers: Leftover[];
}

async function mockB() {
  return (await import("./mock")).mockBatch;
}

export async function beginBatch(ids: string[]): Promise<BatchItem[]> {
  if (!inTauri) return (await mockB()).begin(ids);
  return invoke<BatchItem[]>("begin_batch", { ids });
}

export async function batchRestorePoint(): Promise<RpResult> {
  if (!inTauri) return (await mock()).restorePoint();
  return invoke<RpResult>("batch_restore_point");
}

/** 一个接一个运行卸载程序；onProgress 收到全部项的最新状态，onLong 收到等了 10 分钟的那一项的位置 */
export async function runBatch(quiet: boolean, onProgress: (items: BatchItem[]) => void, onLong: (i: number) => void): Promise<BatchItem[]> {
  if (!inTauri) return (await mockB()).run(quiet, onProgress);
  const { listen } = await import("@tauri-apps/api/event");
  const un1 = await listen<BatchItem[]>("batch-progress", (e) => onProgress(e.payload));
  const un2 = await listen<number>("batch-long", (e) => onLong(e.payload));
  try {
    return await invoke<BatchItem[]>("run_batch", { quiet });
  } finally {
    un1();
    un2();
  }
}

/** 跳过当前这一个（不再等它的卸载程序） */
export async function skipBatchItem(): Promise<void> {
  if (!inTauri) return (await mockB()).skip();
  return invoke("stop_waiting");
}

/** 停止全部：当前的不再等，后面的都跳过 */
export async function stopBatch(): Promise<void> {
  if (!inTauri) return (await mockB()).stopAll();
  return invoke("stop_batch");
}

export async function scanBatchLeftovers(): Promise<BatchGroup[]> {
  if (!inTauri) return (await mockB()).scan();
  return invoke<BatchGroup[]>("scan_batch_leftovers");
}

export async function cleanBatch(ids: number[], mode: DeleteMode): Promise<Journal[]> {
  if (!inTauri) return (await mockB()).clean(ids, mode);
  return invoke<Journal[]>("clean_batch", { ids, mode });
}

export async function endBatch(): Promise<void> {
  if (!inTauri) return;
  return invoke("end_batch");
}

export async function listHistory(): Promise<Journal[]> {
  if (!inTauri) return (await mock()).history();
  return invoke<Journal[]>("list_history");
}

export async function undoHistory(id: string): Promise<Journal> {
  if (!inTauri) return (await mock()).undo(id);
  return invoke<Journal>("undo_history", { id });
}

export async function rebootDelete(id: string, targets: string[]): Promise<Journal> {
  if (!inTauri) return (await mock()).rebootDelete(id, targets);
  return invoke<Journal>("reboot_delete", { id, targets });
}

// ---- 阶段 4：注册表 ----

export type FindingGroup = "orphan" | "uninstall" | "brokenRef";

export interface Finding extends Leftover {
  group: FindingGroup;
  /** 右侧短标签：键 / 值 / 卸载项 / 关联 / 自启 / 右键 / 路径 / COM */
  tag: string;
  /** 确实不存在的路径，多条用换行分隔 */
  detail: string | null;
  /** 键里的值数量（只对已卸载软件留下的键） */
  values: number | null;
}

export interface RegPreview {
  values: [string, string][];
  total: number;
  subkeys: number;
}

async function mock4() {
  return (await import("./mock")).mockStage4;
}

export async function scanRegistry(): Promise<Finding[]> {
  if (!inTauri) return (await mock4()).scan();
  return invoke<Finding[]>("scan_registry");
}

export async function cleanRegistry(ids: number[]): Promise<Journal> {
  if (!inTauri) return (await mock4()).clean(ids);
  return invoke<Journal>("clean_registry", { ids });
}

/** 把所选项导出成一个 .reg，放在「文档/UninstallPro」并在资源管理器里显示 */
export async function exportRegistry(ids: number[]): Promise<{ path: string; count: number }> {
  if (!inTauri) return (await mock4()).export(ids);
  return invoke("export_registry", { ids });
}

export async function regPreview(path: string, value: string | null): Promise<RegPreview> {
  if (!inTauri) return (await mock4()).preview(path, value);
  return invoke<RegPreview>("reg_preview", { path, value });
}

// ---- 阶段 5：空间页 ----

export interface DriveUsage {
  /** "C:" */
  drive: string;
  used: number;
  total: number;
}

export type SpaceGroup = "cache" | "orphan";

export interface SpaceItem extends Leftover {
  group: SpaceGroup;
  /** 缓存属于哪个程序 */
  programId: string | null;
}

async function mock5() {
  return (await import("./mock")).mockStage5;
}

export async function spaceSummary(): Promise<DriveUsage> {
  if (!inTauri) return (await mock5()).summary();
  return invoke<DriveUsage>("space_summary");
}

/** 可清理的缓存 + 已卸载软件留下的文件夹。占用算完后再调用 */
export async function listSpaceItems(): Promise<SpaceItem[]> {
  if (!inTauri) return (await mock5()).list();
  return invoke<SpaceItem[]>("list_space_items");
}

/** 只接受最近一次 listSpaceItems 给出的编号 */
export async function cleanSpace(ids: number[], mode: DeleteMode): Promise<Journal> {
  if (!inTauri) return (await mock5()).clean(ids, mode);
  return invoke<Journal>("clean_space", { ids, mode });
}

// ---- 第二期 B：空间页 · 整盘扫描 ----

export interface DriveInfo {
  /** "C:" */
  drive: string;
  /** 卷标，可能是空的 */
  label: string;
  total: number;
  free: number;
  system: boolean;
  removable: boolean;
}

export type SegmentKey = "program" | "user" | "system" | "other" | "cleanable";

export interface Segment {
  key: SegmentKey;
  label: string;
  bytes: number;
}

export interface DiskOverview {
  drive: string;
  total: number;
  used: number;
  free: number;
  segments: Segment[];
  /** 程序占用还没算完，「程序」是估的 */
  programsEstimated: boolean;
  files: number;
  dirs: number;
  unreadable: number;
  elapsedMs: number;
  finishedAt: number;
}

export type RecLevel = "ok" | "mid" | "no";

export interface DiskRow {
  /** 文件夹的编号；文件和合并行是 null */
  id: number | null;
  name: string;
  path: string;
  size: number;
  files: number;
  /** 子文件夹数 */
  dirs: number;
  /** 子树里最新的修改时间（毫秒），0 = 不知道 */
  modified: number;
  isFile: boolean;
  /** 合并行合并了几项；普通行是 0 */
  rest: number;
  denied: boolean;
  /** 「这是什么」 */
  note: string | null;
  rec: RecLevel | null;
  /** 是这个程序的安装目录 */
  programId: string | null;
  /** 是「可以清理」里的这一项 */
  cleanableId: number | null;
  /** 不能在这里删的原因 */
  block: string | null;
}

export interface DiskChildren {
  /** [编号, 名字]，从盘根到当前文件夹 */
  crumbs: [number, string][];
  me: DiskRow;
  rows: DiskRow[];
}

export interface TypeRow {
  /** ".mp4"；没有扩展名是 ""；合并的剩余项是 "*" */
  ext: string;
  group: string;
  label: string;
  bytes: number;
  files: number;
}

export interface ByType {
  groups: TypeRow[];
  exts: TypeRow[];
}

export interface DiskProgress {
  drive: string;
  files: number;
  bytes: number;
  dirs: number;
  current: string;
}

async function mockDisk() {
  return (await import("./mock")).mockDisk;
}

export async function listDrives(): Promise<DriveInfo[]> {
  if (!inTauri) return (await mockDisk()).drives();
  return invoke<DriveInfo[]>("list_drives");
}

/** 开始扫描一个盘；返回取消监听的函数。onDone 的参数：是不是被取消了 */
export async function startDiskScan(
  drive: string,
  onProgress: (p: DiskProgress) => void,
  onDone: (cancelled: boolean) => void,
): Promise<() => void> {
  if (!inTauri) return (await mockDisk()).scan(drive, onProgress, onDone);
  const { listen } = await import("@tauri-apps/api/event");
  const un1 = await listen<DiskProgress>("disk-scan-progress", (e) => onProgress(e.payload));
  const un2 = await listen<{ drive: string; cancelled: boolean }>("disk-scan-done", (e) => {
    if (e.payload.drive === drive) onDone(e.payload.cancelled);
  });
  try {
    await invoke("start_disk_scan", { drive });
  } catch (e) {
    un1();
    un2();
    throw e;
  }
  return () => {
    un1();
    un2();
  };
}

export async function cancelDiskScan(): Promise<void> {
  if (!inTauri) return (await mockDisk()).cancel();
  return invoke("cancel_disk_scan");
}

/** 最近一次扫描的概况；还没扫过是 null */
export async function diskOverview(): Promise<DiskOverview | null> {
  if (!inTauri) return (await mockDisk()).overview();
  return invoke<DiskOverview | null>("disk_overview");
}

/** 一个文件夹下面的东西；盘根是 0 */
export async function diskChildren(dir: number): Promise<DiskChildren> {
  if (!inTauri) return (await mockDisk()).children(dir);
  return invoke<DiskChildren>("disk_children", { dir });
}

export async function diskTopFiles(): Promise<DiskRow[]> {
  if (!inTauri) return (await mockDisk()).top();
  return invoke<DiskRow[]>("disk_top_files");
}

export async function diskByType(): Promise<ByType> {
  if (!inTauri) return (await mockDisk()).byType();
  return invoke<ByType>("disk_by_type");
}

/** 放进回收站（只有这一种删法），记进卸载历史 */
export async function recyclePath(path: string): Promise<Journal> {
  if (!inTauri) return (await mockDisk()).recycle(path);
  return invoke<Journal>("recycle_path", { path });
}

// ---- 阶段 6：启动项与服务、孤儿项 ----

export type AutorunKind = "startup" | "service" | "task";

export interface Autorun {
  /** 稳定的标识：种类 + 登记位置 */
  id: string;
  kind: AutorunKind;
  name: string;
  /** 它会运行的文件 */
  target: string;
  /** 登记在哪里 */
  location: string;
  enabled: boolean;
  owner: string | null;
  ownerId: string | null;
  /** Windows 自带的：只读 */
  builtin: boolean;
  /** 服务的启动类型、「启动文件夹」、「仅下次」 */
  note: string | null;
  /** 不能切换的原因 */
  locked: string | null;
  /** 只在下次开机运行一次（RunOnce） */
  once?: boolean;
}

async function mock6() {
  return (await import("./mock")).mockStage6;
}

export async function listAutoruns(): Promise<Autorun[]> {
  if (!inTauri) return (await mock6()).list();
  return invoke<Autorun[]>("list_autoruns");
}

/** 返回改完后重新读到的这一项 */
export async function setAutorunEnabled(id: string, enabled: boolean): Promise<Autorun> {
  if (!inTauri) return (await mock6()).toggle(id, enabled);
  return invoke<Autorun>("set_autorun_enabled", { id, enabled });
}

/** 指向的文件已经不存在的服务、驱动、计划任务、开机自启 */
export async function scanOrphanLinks(): Promise<Leftover[]> {
  if (!inTauri) return (await mock6()).scan();
  return invoke<Leftover[]>("scan_orphan_links");
}

/** 只接受最近一次 scanOrphanLinks 给出的编号 */
export async function cleanOrphanLinks(ids: number[], mode: DeleteMode): Promise<Journal> {
  if (!inTauri) return (await mock6()).clean(ids, mode);
  return invoke<Journal>("clean_orphan_links", { ids, mode });
}

// ---- 垃圾清理 ----

export type JunkCategory = "system" | "software" | "registry" | "shortcut" | "traces";

export interface JunkItem {
  id: number;
  category: JunkCategory;
  label: string;
  /** 位置（文件夹、快捷方式、注册表键），只用来显示 */
  target: string;
  bytes: number | null;
  /** 包含多少个文件 / 注册表项 */
  count: number;
  checked: boolean;
  reason: string;
  /** 具体会删掉哪些东西（按大小排，最多 100 条） */
  details: JunkDetail[];
  /** details 之外还有多少条 */
  more: number;
  /** 软件缓存属于哪个程序，用来显示图标 */
  programId: string | null;
}

export interface JunkDetail {
  path: string;
  note: string;
  bytes: number | null;
}

async function mockJ() {
  return (await import("./mock")).mockJunk;
}

/** 扫描垃圾（只读）。程序占用算完后再调用，否则没有软件缓存 */
export async function scanJunk(): Promise<JunkItem[]> {
  if (!inTauri) return (await mockJ()).scan();
  return invoke<JunkItem[]>("scan_junk");
}

/** 只接受最近一次 scanJunk 给出的编号 */
export async function cleanJunk(ids: number[], mode: DeleteMode): Promise<Journal> {
  if (!inTauri) return (await mockJ()).clean(ids, mode);
  return invoke<Journal>("clean_junk", { ids, mode });
}

// ───────────── 强制卸载（列表外的程序） ─────────────

export type ForceInput =
  | { kind: "file"; path: string }
  | { kind: "folder"; path: string }
  | { kind: "process"; pid: number };

export interface ProcInfo {
  pids: number[];
  /** 文件说明或文件名 */
  name: string;
  path: string;
  icon: string | null;
}

export interface ForcedTarget {
  dir: string;
  name: string;
  publisher: string | null;
  version: string | null;
  exe: string | null;
  /** 其实属于这个已安装的程序 */
  matched: { id: string; name: string } | null;
  running: ProcInfo[];
}

export interface KillResult {
  killed: string[];
  failed: string[];
}

async function mockF() {
  return (await import("./mock")).mockForced;
}

/** 选 exe / 快捷方式或文件夹；取消返回 null */
export async function pickPath(folder: boolean): Promise<string | null> {
  if (!inTauri) return (await mockF()).pick(folder);
  return invoke<string | null>("pick_path", { folder });
}

export async function listProcesses(): Promise<ProcInfo[]> {
  if (!inTauri) return (await mockF()).processes();
  return invoke<ProcInfo[]>("list_processes");
}

export async function resolveForced(input: ForceInput): Promise<ForcedTarget> {
  if (!inTauri) return (await mockF()).resolve(input);
  return invoke<ForcedTarget>("resolve_forced", { input });
}

export async function beginForced(input: ForceInput): Promise<BeginInfo> {
  if (!inTauri) return (await mockF()).begin(input);
  return invoke<BeginInfo>("begin_forced", { input });
}

/** 当前卸载的程序在安装文件夹里正在运行的进程 */
export async function programProcesses(): Promise<ProcInfo[]> {
  if (!inTauri) return (await mockF()).running();
  return invoke<ProcInfo[]>("program_processes");
}

/** 结束它们（只在强制删除时允许） */
export async function stopProgramProcesses(): Promise<KillResult> {
  if (!inTauri) return (await mockF()).kill();
  return invoke<KillResult>("stop_program_processes");
}

// ───────────── 更新检查（winget）+ 导出清单 ─────────────

export interface WingetRow {
  name: string;
  /** winget 包 id */
  id: string;
  version: string;
  available: string | null;
  source: string | null;
}

export interface Upgradable extends WingetRow {
  /** 对上了程序列表里的哪个程序；null 的列在「其他可更新」 */
  programId: string | null;
}

export type WingetError =
  | { kind: "missing" }
  | { kind: "needAgreement"; text: string; links: string[] }
  | { kind: "unrecognized"; tail: string[] }
  | { kind: "failed"; code: number; tail: string[] }
  | { kind: "other"; message: string };

export interface UpgradeResult {
  code: number;
  codeHex: string;
  tail: string[];
}

export interface ExportedList {
  path: string;
  count: number;
  extra: string | null;
  extraCount: number;
  note: string | null;
}

async function mockW() {
  return (await import("./mock")).mockWinget;
}

/** winget 版本；系统里没有 winget 时为 null */
export async function wingetInfo(): Promise<string | null> {
  if (!inTauri) return (await mockW()).info();
  return invoke<string | null>("winget_info");
}

/** 查可更新的程序。出错时 reject 一个 WingetError */
export async function checkUpdates(accept: boolean): Promise<Upgradable[]> {
  if (!inTauri) return (await mockW()).check(accept);
  return invoke<Upgradable[]>("check_updates", { accept });
}

/** 更新一个包；onLine 收到 winget 的输出 */
export async function upgradePackage(id: string, source: string | null, accept: boolean, onLine: (line: string) => void): Promise<UpgradeResult> {
  if (!inTauri) return (await mockW()).upgrade(id, onLine);
  const { listen } = await import("@tauri-apps/api/event");
  const un = await listen<{ id: string; line: string }>("winget-line", (e) => {
    if (e.payload.id === id) onLine(e.payload.line);
  });
  try {
    return await invoke<UpgradeResult>("upgrade_package", { id, source, accept });
  } finally {
    un();
  }
}

/** 导出已安装程序：表格（csv）或 winget 清单 */
export async function exportPrograms(format: "csv" | "winget", accept: boolean): Promise<ExportedList> {
  if (!inTauri) return (await mockW()).export(format, accept);
  return invoke<ExportedList>("export_programs", { format, accept });
}

export async function openLink(url: string): Promise<void> {
  if (!inTauri) {
    window.open(url, "_blank", "noopener");
    return;
  }
  // 本程序以管理员身份运行：经由桌面 Explorer 用普通权限打开浏览器
  await invoke<void>("open_url_as_user", { url });
}

// ---- 浏览器扩展 + 「值得留意」 ----

export type Browser = "chrome" | "edge" | "brave" | "firefox";
export type ExtSource = "store" | "local" | "policy" | "external" | "other";

export interface PolicyEntry {
  browser: Browser;
  extId: string;
  /** HKLM\SOFTWARE\Policies\…\ExtensionInstallForcelist */
  key: string;
  value: string;
  /** "扩展 id;更新地址" */
  data: string;
}

export interface Extension {
  uid: string;
  extId: string;
  browser: Browser;
  profile: string | null;
  profileDir: string | null;
  name: string | null;
  version: string | null;
  description: string | null;
  enabled: boolean;
  /** false = 策略里有，但浏览器里还没装上 */
  installed: boolean;
  source: ExtSource;
  permissions: string[];
  /** 能读取和修改所有网站的数据 */
  allSites: boolean;
  installDate: string | null;
  path: string | null;
  policies: PolicyEntry[];
}

export type SuspectReason =
  | { kind: "known"; why: string }
  | { kind: "forcedExtension"; browser: string; extId: string; file: string }
  | { kind: "installedAlongside"; other: string; otherId: string }
  | { kind: "addsExtension"; browser: string; extId: string; file: string }
  | { kind: "unsigned" }
  | { kind: "invalidSignature"; file: string }
  | { kind: "signerMismatch"; signer: string; publisher: string };

export interface SuspectInfo {
  programId: string;
  /** 打「值得留意」标签 */
  flagged: boolean;
  reasons: SuspectReason[];
  signer: string | null;
}

async function mockE() {
  return (await import("./mock")).mockExt;
}

export async function listExtensions(): Promise<Extension[]> {
  if (!inTauri) return (await mockE()).list();
  return invoke<Extension[]>("list_extensions");
}

/** 用对应浏览器（普通权限）打开扩展管理页 */
export async function openExtensionPage(uid: string): Promise<void> {
  if (!inTauri) return (await mockE()).open(uid);
  return invoke<void>("open_extension_page", { uid });
}

/** 删除一条强制安装策略（先备份，可在卸载历史里撤销） */
export async function removeExtPolicy(key: string, value: string): Promise<Journal> {
  if (!inTauri) return (await mockE()).removePolicy(key, value);
  return invoke<Journal>("remove_ext_policy", { key, value });
}

/** 后台检查哪些程序「值得留意」（要查数字签名，需要一点时间） */
export async function scanSuspects(): Promise<SuspectInfo[]> {
  if (!inTauri) return (await mockE()).suspects();
  return invoke<SuspectInfo[]>("scan_suspects");
}

// ───────────── 安装追踪 ─────────────

export interface TraceItem {
  id: number;
  kind: LeftoverKind;
  target: string;
  /** 开机自启的值名 */
  value: string | null;
  /** 服务名 / 任务名 */
  name: string | null;
  /** 服务其实是驱动 */
  driver: boolean;
  /** 在这次一起装上的哪个程序的安装目录里 */
  owner?: string | null;
}

export interface TraceBegin {
  installer: string;
  commandLine: string;
}

export interface TraceRun {
  /** exited：安装包结束了；early：用户点了「已经装完了」；cancelled：取消了追踪 */
  outcome: "exited" | "early" | "cancelled";
  exitCode: number | null;
}

export interface TraceResult {
  items: TraceItem[];
  /** 安装后新出现的程序 */
  programs: Program[];
  suggested: string | null;
}

export interface TraceSummary {
  programKey: string;
  at: number;
  items: number;
}

async function mockT() {
  return (await import("./mock")).mockTrace;
}

export async function pickInstaller(): Promise<string | null> {
  if (!inTauri) return (await mockT()).pick();
  return invoke<string | null>("pick_installer");
}

/** 检查安装包并记录安装前状态 */
export async function traceBegin(path: string): Promise<TraceBegin> {
  if (!inTauri) return (await mockT()).begin(path);
  return invoke<TraceBegin>("trace_begin", { path });
}

/** 运行安装包并等它结束；超过 10 分钟调用 onLong */
export async function traceRun(onLong: () => void): Promise<TraceRun> {
  if (!inTauri) return (await mockT()).run(onLong);
  const { listen } = await import("@tauri-apps/api/event");
  const un = await listen("trace-long", () => onLong());
  try {
    return await invoke<TraceRun>("trace_run");
  } finally {
    un();
  }
}

export async function traceDoneEarly(): Promise<void> {
  if (!inTauri) return (await mockT()).early();
  return invoke<void>("trace_done_early");
}

export async function traceCancel(): Promise<void> {
  if (!inTauri) return (await mockT()).cancel();
  return invoke<void>("trace_cancel");
}

/** 记录安装后状态并对比 */
export async function traceFinish(): Promise<TraceResult> {
  if (!inTauri) return (await mockT()).finish();
  return invoke<TraceResult>("trace_finish");
}

/** 保存记录，返回记录编号 */
export async function traceSave(programId: string, unchecked: number[]): Promise<string> {
  if (!inTauri) return (await mockT()).save(programId, unchecked);
  return invoke<string>("trace_save", { programId, unchecked });
}

export async function listTraces(): Promise<TraceSummary[]> {
  if (!inTauri) return (await mockT()).list();
  return invoke<TraceSummary[]>("list_traces");
}

// ───────────── 命令行卸载后的提醒 ─────────────

export interface CliHint {
  /** 最近一次命令行卸载的历史记录编号 */
  id: string;
  /** 上次「知道了」之后命令行卸载的程序，最新的在前 */
  programs: string[];
}

/** 浏览器预览：用 ?clihint 打开时显示一条示例提醒 */
let mockHintShown = typeof location !== "undefined" && new URLSearchParams(location.search).has("clihint");

export async function cliHint(): Promise<CliHint | null> {
  if (!inTauri) return mockHintShown ? { id: "1", programs: ["Notepad++ (64-bit x64)", "7-Zip 24.08"] } : null;
  return invoke<CliHint | null>("cli_hint");
}

export async function dismissCliHint(id: string): Promise<void> {
  if (!inTauri) {
    mockHintShown = false;
    return;
  }
  await invoke("dismiss_cli_hint", { id });
}
