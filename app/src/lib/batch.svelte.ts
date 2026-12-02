// 批量卸载的全局状态：程序列表里勾选后点「卸载所选」开始，「残留」页面显示进度。和单个卸载互斥。
import {
  batchRestorePoint, beginBatch, cleanBatch, endBatch, rebootDelete, runBatch, scanBatchLeftovers, skipBatchItem, stopBatch,
  type BatchGroup, type BatchItem, type Journal, type RpResult,
} from "./api";
import { refresh } from "./inventory.svelte";
import { prefs } from "./prefs.svelte";
import { ui } from "./flow.svelte";

export type BatchPhase =
  | "idle"
  | "preparing" // 记录卸载前快照
  | "confirm"
  | "restoring"
  | "restoreFailed"
  | "running"
  | "scanning"
  | "results"
  | "cleaning"
  | "report";

export const batch = $state({
  phase: "idle" as BatchPhase,
  /** 开始时选的程序数（准备阶段还没有 items 时显示用） */
  count: 0,
  items: [] as BatchItem[],
  makeRestorePoint: true,
  quiet: false,
  restore: null as RpResult | null,
  /** 等了 10 分钟的那一项 */
  longWait: null as number | null,
  /** 已经点了「停止全部」 */
  stopping: false,
  groups: [] as BatchGroup[],
  selected: [] as number[],
  journals: [] as Journal[],
  error: null as string | null,
  busy: false,
});

function fail(e: unknown) {
  batch.error = String(e);
  batch.busy = false;
}

export function batchActive() {
  return batch.phase !== "idle";
}

/** 能开始的项（没有在开始前就失败的） */
export function runnable() {
  return batch.items.filter((i) => i.state === "waiting");
}

export async function startBatch(ids: string[]) {
  ui.view = "leftovers";
  if (batchActive() || ids.length === 0) return;
  Object.assign(batch, {
    phase: "preparing", count: ids.length, items: [], makeRestorePoint: true, quiet: false, restore: null, longWait: null,
    stopping: false, groups: [], selected: [], journals: [], error: null, busy: true,
  });
  try {
    batch.items = await beginBatch(ids);
    batch.phase = "confirm";
    batch.busy = false;
  } catch (e) {
    fail(e);
  }
}

export async function confirmBatch() {
  batch.error = null;
  if (runnable().length === 0) return;
  if (batch.makeRestorePoint) {
    batch.phase = "restoring";
    batch.busy = true;
    try {
      batch.restore = await batchRestorePoint();
    } catch (e) {
      batch.restore = { status: "failed", message: String(e) };
    }
    batch.busy = false;
    const s = batch.restore.status;
    if (s === "disabled" || s === "failed") {
      batch.phase = "restoreFailed";
      return;
    }
  }
  await runAll();
}

/** 还原点那一步结束（或用户选择不建还原点继续） */
export async function runAll() {
  batch.phase = "running";
  batch.busy = true;
  batch.longWait = null;
  try {
    batch.items = await runBatch(
      batch.quiet,
      (items) => {
        // 换到下一项时清掉「等了很久」的提示
        if (batch.longWait != null && items[batch.longWait]?.state !== "running") batch.longWait = null;
        batch.items = items;
      },
      (i) => (batch.longWait = i),
    );
    batch.busy = false;
    batch.longWait = null;
    if (batch.items.some((i) => i.state === "finished")) await scan();
    else batch.phase = "results";
  } catch (e) {
    batch.phase = "results";
    fail(e);
  }
}

export async function skipCurrent() {
  await skipBatchItem().catch(() => {});
}

export async function stopAll() {
  batch.stopping = true;
  await stopBatch().catch(() => {});
}

async function scan() {
  batch.phase = "scanning";
  batch.error = null;
  batch.busy = true;
  try {
    batch.groups = await scanBatchLeftovers();
    batch.selected = batch.groups.flatMap((g) => g.leftovers.filter((l) => l.checked && !l.blocked).map((l) => l.id));
    batch.phase = "results";
    batch.busy = false;
  } catch (e) {
    batch.phase = "results";
    fail(e);
  }
}

export async function cleanSelected() {
  if (batch.selected.length === 0) return;
  batch.phase = "cleaning";
  batch.error = null;
  batch.busy = true;
  try {
    batch.journals = await cleanBatch([...batch.selected], prefs.deleteMode);
    batch.phase = "report";
    batch.busy = false;
  } catch (e) {
    batch.phase = "results";
    fail(e);
  }
}

/** 被占用的文件登记重启后删除（每条历史记录分别登记） */
export async function retryOnRebootAll(targetsOf: (j: Journal) => string[]) {
  batch.busy = true;
  try {
    const out: Journal[] = [];
    for (const j of batch.journals) {
      const t = targetsOf(j);
      out.push(t.length > 0 ? await rebootDelete(j.id, t) : j);
    }
    batch.journals = out;
    batch.busy = false;
  } catch (e) {
    fail(e);
  }
}

/** 关闭批量卸载（取消、跳过或完成），并刷新程序列表 */
export async function finishBatch() {
  try {
    await endBatch();
  } catch (e) {
    batch.error = String(e);
    return;
  }
  const touched = batch.phase !== "preparing" && batch.phase !== "confirm";
  batch.phase = "idle";
  batch.items = [];
  batch.groups = [];
  batch.error = null;
  batch.busy = false;
  if (touched) void refresh();
}
