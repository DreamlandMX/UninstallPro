// 注册表页的状态：切换页面后保留扫描结果，侧边栏也要读数量
import { cleanRegistry, exportRegistry, scanRegistry, type Finding, type Journal } from "./api";
import { refresh } from "./inventory.svelte";
import { t } from "./i18n.svelte";

export const reg = $state({
  findings: [] as Finding[],
  selected: [] as number[],
  /** 上次扫描完成的时间；null = 还没扫过 */
  scannedAt: null as number | null,
  scanning: false,
  cleaning: false,
  exporting: false,
  journal: null as Journal | null,
  /** 导出成功后的提示 */
  exported: null as string | null,
  error: null as string | null,
});

export async function scan() {
  if (reg.scanning || reg.cleaning) return;
  reg.scanning = true;
  reg.error = null;
  reg.exported = null;
  reg.journal = null;
  try {
    reg.findings = await scanRegistry();
    reg.selected = reg.findings.filter((f) => f.checked && !f.blocked).map((f) => f.id);
    reg.scannedAt = Date.now();
  } catch (e) {
    reg.error = String(e);
  } finally {
    reg.scanning = false;
  }
}

export async function clean(ids: number[]) {
  if (reg.cleaning || ids.length === 0) return;
  reg.cleaning = true;
  reg.error = null;
  reg.exported = null;
  try {
    const removedUninstall = reg.findings.some((f) => ids.includes(f.id) && f.group === "uninstall");
    reg.journal = await cleanRegistry(ids);
    // 后端清理后会丢弃这次扫描结果，旧 id 不能再用
    reg.findings = [];
    reg.selected = [];
    if (removedUninstall) void refresh();
  } catch (e) {
    reg.error = String(e);
  } finally {
    reg.cleaning = false;
  }
}

export async function exportSelected(ids: number[]) {
  if (reg.exporting || ids.length === 0) return;
  reg.exporting = true;
  reg.error = null;
  reg.exported = null;
  try {
    const r = await exportRegistry(ids);
    reg.exported = t(`已导出 ${r.count} 项到 ${r.path}`, `Exported ${r.count} ${r.count === 1 ? "item" : "items"} to ${r.path}`);
  } catch (e) {
    reg.error = String(e);
  } finally {
    reg.exporting = false;
  }
}
