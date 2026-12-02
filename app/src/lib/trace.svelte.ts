// 安装追踪：对话框开关，以及哪些程序有还没用过的安装记录（详情面板显示「安装记录」）
import { listTraces, type Program, type TraceSummary } from "./api";

export const trace = $state({
  open: false,
  /** 小写的卸载注册表键 → 记录摘要 */
  byKey: {} as Record<string, TraceSummary>,
});

export async function loadTraces() {
  try {
    const list = await listTraces();
    const m: Record<string, TraceSummary> = {};
    for (const t of list) m[t.programKey.toLowerCase()] ??= t;
    trace.byKey = m;
  } catch {
    // 读不到记录不影响别的功能
  }
}

export function traceFor(p: Program): TraceSummary | undefined {
  const k = (p.regKey ?? p.id).toLowerCase();
  return trace.byKey[k];
}
