// 卸载流程的全局状态：抽屉里点「卸载」开始，「残留」页面显示进度。同一时间只有一个卸载。
import {
  beginForced, beginUninstall, cleanLeftovers, programProcesses, stopProgramProcesses, createRestorePoint, endUninstall, rebootDelete, runUninstaller,
  scanLeftovers, stillRegistered, stopWaiting,
  type ForceInput, type Journal, type KillResult, type Leftover, type ProcInfo, type Program, type RpResult, type RunResult,
} from "./api";
import { refresh } from "./inventory.svelte";
import { prefs } from "./prefs.svelte";
import type { ViewId } from "./nav";
import { t } from "./i18n.svelte";

export const ui = $state({
  view: "programs" as ViewId,
  /** 程序列表里选中的程序（空间页点某个程序时也会设置它） */
  selectedId: null as string | null,
});

export type Phase =
  | "idle"
  | "preparing" // 记录卸载前快照
  | "confirm"
  | "restoring"
  | "restoreFailed" // 还原点没建成，问继续还是取消
  | "running"
  | "notFinished" // 卸载程序结束了但程序还在已安装列表里 / 用户不再等待
  | "scanning"
  | "results"
  | "cleaning"
  | "report";

export const flow = $state({
  phase: "idle" as Phase,
  programId: null as string | null,
  name: "",
  force: false,
  /** 商店应用：移除应用包而不是运行卸载程序 */
  appx: false,
  commandLine: null as string | null,
  makeRestorePoint: true,
  restore: null as RpResult | null,
  run: null as RunResult | null,
  /** 卸载程序已经运行超过 10 分钟 */
  longWait: false,
  leftovers: [] as Leftover[],
  selected: [] as number[],
  journal: null as Journal | null,
  /** 强制删除：它的安装文件夹里正在运行的程序，扫描前要结束 */
  running: [] as ProcInfo[],
  killed: null as KillResult | null,
  error: null as string | null,
  busy: false,
});

function fail(e: unknown) {
  flow.error = String(e);
  flow.busy = false;
}

export function inProgress() {
  return flow.phase !== "idle";
}

/** 从抽屉开始卸载。已经有一个在进行时只跳到「残留」页面。 */
export async function start(p: Program, force: boolean) {
  ui.view = "leftovers";
  if (inProgress()) return;
  reset(p.id, p.name, force, p.kind === "appx");
  await begin(() => beginUninstall(p.id, force));
}

/** 强制卸载列表外的程序（exe / 快捷方式 / 文件夹 / 进程） */
export async function startForced(input: ForceInput, name: string) {
  ui.view = "leftovers";
  if (inProgress()) return;
  reset(null, name, true, false);
  await begin(() => beginForced(input));
}

function reset(id: string | null, name: string, force: boolean, appx: boolean) {
  Object.assign(flow, {
    phase: "preparing", programId: id, name, force, appx, commandLine: null, makeRestorePoint: true,
    restore: null, run: null, longWait: false, leftovers: [], selected: [], journal: null, running: [], killed: null,
    error: null, busy: true,
  });
}

async function begin(call: () => Promise<{ name: string; commandLine: string | null }>) {
  try {
    const info = await call();
    flow.name = info.name;
    flow.commandLine = info.commandLine;
    if (flow.force) flow.running = await programProcesses().catch(() => []);
    flow.phase = "confirm";
    flow.busy = false;
  } catch (e) {
    fail(e);
  }
}

/** 确认对话框里点「开始」 */
export async function confirm() {
  flow.error = null;
  if (flow.makeRestorePoint) {
    flow.phase = "restoring";
    flow.busy = true;
    try {
      flow.restore = await createRestorePoint();
    } catch (e) {
      flow.restore = { status: "failed", message: String(e) };
    }
    flow.busy = false;
    const s = flow.restore.status;
    if (s === "disabled" || s === "failed") {
      flow.phase = "restoreFailed";
      return;
    }
  }
  await afterRestore();
}

/** 还原点那一步结束（或用户选择不建还原点继续） */
export async function afterRestore() {
  if (flow.force) {
    // 确认框里列出过这些程序，用户点了「结束程序并扫描」
    if (flow.running.length > 0) {
      flow.phase = "scanning";
      flow.busy = true;
      try {
        flow.killed = await stopProgramProcesses();
        flow.running = [];
      } catch (e) {
        flow.killed = { killed: [], failed: [String(e)] };
      }
    }
    return scan();
  }
  flow.phase = "running";
  flow.busy = true;
  flow.longWait = false;
  try {
    flow.run = await runUninstaller(() => (flow.longWait = true));
    flow.busy = false;
    if (flow.run.outcome === "finished") await scan();
    else flow.phase = "notFinished";
  } catch (e) {
    flow.phase = "notFinished";
    fail(e);
  }
}

export async function stop() {
  await stopWaiting().catch(() => {});
}

/** 「再检查一次」：程序已经不在了就扫描 */
export async function recheck() {
  flow.error = null;
  try {
    if (await stillRegistered()) flow.error = t("它还在已安装列表里。", "It's still in the installed programs list.");
    else await scan();
  } catch (e) {
    fail(e);
  }
}

export async function scan() {
  flow.phase = "scanning";
  flow.error = null;
  flow.busy = true;
  try {
    const items = await scanLeftovers();
    flow.leftovers = items;
    flow.selected = items.filter((l) => l.checked && !l.blocked).map((l) => l.id);
    flow.phase = "results";
    flow.busy = false;
  } catch (e) {
    flow.phase = "notFinished";
    fail(e);
  }
}

export async function clean() {
  if (flow.selected.length === 0) return;
  flow.phase = "cleaning";
  flow.error = null;
  flow.busy = true;
  try {
    flow.journal = await cleanLeftovers([...flow.selected], prefs.deleteMode);
    flow.phase = "report";
    flow.busy = false;
  } catch (e) {
    flow.phase = "results";
    fail(e);
  }
}

export async function retryOnReboot(targets: string[]) {
  if (!flow.journal) return;
  flow.busy = true;
  try {
    flow.journal = await rebootDelete(flow.journal.id, targets);
    flow.busy = false;
  } catch (e) {
    fail(e);
  }
}

/** 关闭流程（取消、跳过或完成），并刷新程序列表 */
export async function finish() {
  try {
    await endUninstall();
  } catch (e) {
    flow.error = String(e);
    return;
  }
  const touched = flow.phase !== "preparing" && flow.phase !== "confirm";
  flow.phase = "idle";
  flow.programId = null;
  flow.error = null;
  flow.busy = false;
  if (touched) void refresh();
}

/** 准备失败（多半是卸载程序不见了）后改用强制删除 */
export async function switchToForce(p: Program) {
  flow.phase = "idle";
  await endUninstall().catch(() => {});
  await start(p, true);
}
