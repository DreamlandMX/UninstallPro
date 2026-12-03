// 更新检查（winget）的全局状态：程序列表、详情面板、设置页共用。
// 不自动联网：只有用户点「检查更新」或在设置里打开「启动时检查」才会查。
// 第一次需要同意 winget 软件源协议：弹窗让用户同意后才带上同意参数，并记在 localStorage。
import {
  checkUpdates, exportPrograms, upgradePackage, wingetInfo,
  type ExportedList, type Upgradable, type WingetError,
} from "./api";
import { refresh } from "./inventory.svelte";
import { t } from "./i18n.svelte";

const AGREED = "winget.agreed.v1";
const AUTO = "winget.autoCheck.v1";

function loadFlag(k: string): boolean {
  try {
    return localStorage.getItem(k) === "1";
  } catch {
    return false;
  }
}
function saveFlag(k: string, v: boolean) {
  try {
    if (v) localStorage.setItem(k, "1");
    else localStorage.removeItem(k);
  } catch {}
}

export interface UpgradeOutcome {
  ok: boolean;
  programId: string | null;
  /** 更新到的版本 */
  to: string | null;
  code: string;
  tail: string[];
}

export interface Notice {
  ok: boolean;
  text: string;
  detail?: string[];
  path?: string;
}

export const upd = $state({
  /** undefined：还没探测；null：系统里没有 winget */
  version: undefined as string | null | undefined,
  checking: false,
  checked: false,
  items: [] as Upgradable[],
  /** 正在更新的 winget 包 id */
  running: null as string | null,
  /** 正在更新的包最近几行输出 */
  lines: [] as string[],
  results: {} as Record<string, UpgradeOutcome>,
  exporting: null as "csv" | "winget" | null,
  notice: null as Notice | null,
  /** 打开中的协议对话框 */
  agreement: null as { text: string; links: string[] } | null,
  agreed: loadFlag(AGREED),
  autoCheck: loadFlag(AUTO),
});

/** 对话框同意后要继续做的事 */
let afterAgree: (() => void) | null = null;

export function upgradeFor(programId: string): Upgradable | null {
  return upd.items.find((u) => u.programId === programId) ?? null;
}
export function others(): Upgradable[] {
  return upd.items.filter((u) => u.programId == null);
}
export function outcomeFor(programId: string): UpgradeOutcome | null {
  return Object.values(upd.results).find((r) => r.programId === programId) ?? null;
}

let probing: Promise<void> | null = null;
export function probe(): Promise<void> {
  probing ??= wingetInfo()
    .then((v) => {
      upd.version = v;
    })
    .catch(() => {
      upd.version = null;
    });
  return probing;
}

function message(e: unknown): { text: string; detail?: string[] } {
  const w = e as WingetError;
  switch (w?.kind) {
    case "missing": return { text: t("系统里没有 winget", "winget isn't installed on this PC") };
    case "unrecognized": return { text: t("winget 输出格式无法识别", "Couldn't read winget's output"), detail: w.tail };
    case "failed": return { text: t(`winget 出错（0x${hex(w.code)}）`, `winget failed (0x${hex(w.code)})`), detail: w.tail };
    case "other": return { text: w.message };
    default: return { text: String(e) };
  }
}

/** 统一处理 winget 的错误：要同意协议就弹窗，同意后重做 */
function fail(e: unknown, retry: () => void, what: string) {
  const w = e as WingetError;
  if (w?.kind === "needAgreement") {
    upd.agreement = { text: w.text, links: w.links };
    afterAgree = retry;
    return;
  }
  if (w?.kind === "missing") upd.version = null;
  const m = message(e);
  upd.notice = { ok: false, text: `${what}：${m.text}`, detail: m.detail };
}

export async function check(): Promise<void> {
  if (upd.checking) return;
  upd.checking = true;
  upd.notice = null;
  try {
    upd.items = await checkUpdates(upd.agreed);
    upd.checked = true;
  } catch (e) {
    fail(e, () => void check(), t("检查更新失败", "Couldn't check for updates"));
  } finally {
    upd.checking = false;
  }
}

export function agree() {
  upd.agreed = true;
  saveFlag(AGREED, true);
  upd.agreement = null;
  const f = afterAgree;
  afterAgree = null;
  f?.();
}

export function declineAgreement() {
  upd.agreement = null;
  afterAgree = null;
}

export function revokeAgreement() {
  upd.agreed = false;
  saveFlag(AGREED, false);
}

export function setAutoCheck(on: boolean) {
  upd.autoCheck = on;
  saveFlag(AUTO, on);
}

const GENERIC_AGREEMENT = {
  text: "",
  links: ["https://aka.ms/microsoft-store-terms-of-transaction"],
};

/** 更新一个包。没同意过协议时先弹窗 */
export async function upgrade(u: Upgradable): Promise<void> {
  if (upd.running) return;
  if (!upd.agreed) {
    upd.agreement = GENERIC_AGREEMENT;
    afterAgree = () => void upgrade(u);
    return;
  }
  upd.running = u.id;
  upd.lines = [];
  delete upd.results[u.id];
  try {
    const r = await upgradePackage(u.id, u.source ?? null, true, (line) => {
      upd.lines = [...upd.lines.slice(-4), line];
    });
    const ok = r.code === 0;
    upd.results[u.id] = { ok, programId: u.programId, to: u.available, code: r.codeHex, tail: r.tail };
    if (ok) {
      upd.items = upd.items.filter((x) => x.id !== u.id);
      void refresh();
    }
  } catch (e) {
    upd.results[u.id] = { ok: false, programId: u.programId, to: u.available, code: "", tail: [String(e)] };
  } finally {
    upd.running = null;
    upd.lines = [];
  }
}

export async function exportList(format: "csv" | "winget"): Promise<void> {
  if (upd.exporting) return;
  upd.exporting = format;
  upd.notice = null;
  try {
    const r: ExportedList = await exportPrograms(format, upd.agreed);
    upd.notice =
      format === "csv"
        ? { ok: true, text: t(`已导出 ${r.count} 个程序到表格${r.note ? `（${r.note}）` : ""}`, `Exported ${r.count} ${r.count === 1 ? "program" : "programs"} to a spreadsheet${r.note ? ` (${r.note})` : ""}`), path: r.path }
        : {
            ok: true,
            text: t(
              `已导出 ${r.count} 个能用 winget 装回的程序${r.extraCount > 0 ? `，另有 ${r.extraCount} 个需要手动安装（名单在同一文件夹）` : ""}`,
              `Exported ${r.count} ${r.count === 1 ? "program" : "programs"} that winget can reinstall${r.extraCount > 0 ? `; ${r.extraCount} more need manual install (list in the same folder)` : ""}`,
            ),
            path: r.path,
          };
  } catch (e) {
    fail(e, () => void exportList(format), t("导出失败", "Export failed"));
  } finally {
    upd.exporting = null;
  }
}

/** 程序启动时：探测 winget；用户打开了「启动时检查」就查一次 */
export async function startup(): Promise<void> {
  await probe();
  if (upd.version && upd.autoCheck) void check();
}

function hex(code: number): string {
  return (code >>> 0).toString(16).toUpperCase().padStart(8, "0");
}
