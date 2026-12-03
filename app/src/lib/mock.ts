// 仅用于浏览器预览界面（npm run dev 在普通浏览器打开时）。打包后的 exe 不会用到。
import type { Extension, SuspectInfo, TraceBegin, TraceRun, TraceResult, TraceItem, TraceSummary, Upgradable, UpgradeResult, WingetError, ExportedList, ForceInput, ForcedTarget, KillResult, ProcInfo, Autorun, BatchGroup, BatchItem, BeginInfo, JournalEntry, JunkItem, DeleteMode, Details, DriveUsage, Finding, RegPreview, Footprint, Journal, Leftover, LinkCounts, Program, RpResult, RunResult, SpaceItem, DriveInfo, DiskOverview, DiskRow, DiskChildren, ByType, DiskProgress, RecLevel } from "./api";
import { ML, tt } from "./mock-en";

const base = {
  publisher: null, version: null, kind: "win32", scope: "machine", arch: "x64",
  installDate: null, installLocation: null, locationGuessed: false, declaredSize: null,
  uninstallCmd: null, quietUninstallCmd: null, regKey: null, familyName: null,
} as const;

const U = String.raw`HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall`;

function p(o: Partial<Program> & Pick<Program, "id" | "name" | "category">): Program {
  return { ...base, ...o } as Program;
}

export const MOCK_PROGRAMS: Program[] = [
  p({ id: `${U}\\7-Zip`, name: "7-Zip 24.08 (x64)", category: "program", publisher: "Igor Pavlov", version: "24.08",
      installDate: "2024-12-03", installLocation: String.raw`C:\Program Files\7-Zip`, declaredSize: 5_800_000,
      uninstallCmd: String.raw`"C:\Program Files\7-Zip\Uninstall.exe"`, regKey: `${U}\\7-Zip` }),
  p({ id: `${U}\\Git_is1`, name: "Git", category: "program", publisher: "The Git Development Community", version: "2.47.1",
      installDate: "2025-02-18", installLocation: String.raw`C:\Program Files\Git`, declaredSize: 412_000_000,
      uninstallCmd: String.raw`"C:\Program Files\Git\unins000.exe"`, regKey: `${U}\\Git_is1` }),
  p({ id: `${U}\\{OBS}`, name: "OBS Studio", category: "program", publisher: "OBS Project", version: "31.0.0",
      installDate: "2025-09-30", installLocation: String.raw`C:\Program Files\obs-studio`, declaredSize: 640_000_000,
      uninstallCmd: String.raw`C:\Program Files\obs-studio\uninstall.exe`, regKey: `${U}\\{OBS}` }),
  p({ id: `${U}\\Snipaste`, name: "Snipaste", category: "program", publisher: "Le Liu", version: "2.10.3", scope: "user", arch: null,
      installDate: "2025-04-22", installLocation: String.raw`D:\Tools\Snipaste`, locationGuessed: true,
      uninstallCmd: String.raw`D:\Tools\Snipaste\uninst.exe`, regKey: String.raw`HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Snipaste` }),
  p({ id: `${U}\\{CG}`, name: "Contoso Graphics Center", category: "program", publisher: "Contoso Ltd", version: "11.0.2",
      installDate: new Date().toISOString().slice(0, 10), installLocation: String.raw`C:\Program Files\Contoso\Graphics Center`,
      declaredSize: 2_100_000_000, uninstallCmd: "MsiExec.exe /X{CG}", kind: "msi", regKey: `${U}\\{CG}` }),
  p({ id: `${U}\\Foxit`, name: "Foxit PDF Reader", category: "program", publisher: "Foxit Software Inc.", version: "2025.1",
      arch: "x86", installDate: "2025-01-11", installLocation: String.raw`C:\Program Files (x86)\Foxit Software\Foxit PDF Reader`,
      declaredSize: 380_000_000, uninstallCmd: String.raw`"C:\Program Files (x86)\Foxit Software\Foxit PDF Reader\unins000.exe"`,
      regKey: String.raw`HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Foxit` }),
  p({ id: `${U}\\FabrikamPhoto`, name: ML("Fabrikam 看图"), category: "program", publisher: "Fabrikam, Inc.", version: "10.9",
      installDate: "2025-06-02", installLocation: String.raw`C:\Program Files (x86)\Fabrikam\FabrikamPhoto`, declaredSize: 60_000_000,
      uninstallCmd: String.raw`"C:\Program Files (x86)\Fabrikam\FabrikamPhoto\uninst.exe"`, regKey: `${U}\\FabrikamPhoto` }),
  p({ id: `${U}\\WallBird`, name: ML("壁纸助手"), category: "program", publisher: "Some Studio", version: "1.0",
      installDate: "2025-06-02", installLocation: String.raw`C:\Program Files (x86)\WallBird`, declaredSize: 30_000_000,
      uninstallCmd: String.raw`"C:\Program Files (x86)\WallBird\uninst.exe"`, regKey: `${U}\\WallBird` }),
  p({ id: `${U}\\VC`, name: "Microsoft Visual C++ 2015-2022 Redistributable (x64)", category: "system",
      publisher: "Microsoft Corporation", version: "14.42.34433", installDate: "2024-11-20", declaredSize: 20_000_000,
      uninstallCmd: String.raw`"C:\ProgramData\Package Cache\{x}\VC_redist.x64.exe" /uninstall`, regKey: `${U}\\VC` }),
  p({ id: `${U}\\DotNet`, name: "Microsoft .NET Runtime - 8.0.10 (x64)", category: "system", publisher: "Microsoft Corporation",
      version: "8.0.10", kind: "msi", installDate: "2024-10-09", declaredSize: 70_000_000, regKey: `${U}\\DotNet` }),
  p({ id: "Microsoft.WindowsCalculator_11.2410.0.0_x64__8wekyb3d8bbwe", name: "Windows Calculator", category: "store",
      publisher: "Microsoft Corporation", version: "11.2410.0.0", kind: "appx", scope: "user", arch: null,
      installDate: "2025-11-02", familyName: "Microsoft.WindowsCalculator_8wekyb3d8bbwe",
      installLocation: String.raw`C:\Program Files\WindowsApps\Microsoft.WindowsCalculator_11.2410.0.0_x64__8wekyb3d8bbwe` }),
  p({ id: "Microsoft.WindowsTerminal_1.21.0.0_x64__8wekyb3d8bbwe", name: "Windows Terminal", category: "store",
      publisher: "Microsoft Corporation", version: "1.21.0.0", kind: "appx", scope: "user", arch: null,
      installDate: "2025-06-01", familyName: "Microsoft.WindowsTerminal_8wekyb3d8bbwe",
      installLocation: String.raw`C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.21.0.0_x64__8wekyb3d8bbwe` }),
];

export function mockLastUsed(): Record<string, number> {
  const day = 86_400_000;
  const now = Date.now();
  const ago = [0, 2, 96, 0, 1, 142, -1, -1, 3, 0];
  const out: Record<string, number> = {};
  MOCK_PROGRAMS.forEach((p, i) => {
    if (ago[i] >= 0) out[p.id] = now - ago[i] * day - 3_600_000;
  });
  return out;
}

// ---- 阶段 2 ----

const MB = 1_048_576;

export function mockFootprints(): Footprint[] {
  const local = String.raw`C:\Users\me\AppData\Local`;
  const roaming = String.raw`C:\Users\me\AppData\Roaming`;
  return MOCK_PROGRAMS.filter((p) => p.installLocation).map((p, i) => {
    const install = Math.round((p.declaredSize ?? 30 * MB) * (1 + (i % 3) * 0.4));
    const parts: Footprint["parts"] = [
      { kind: "install", path: p.installLocation!, bytes: install, cacheBytes: 0, files: 120 + i * 37, shared: false },
    ];
    if (i % 2 === 0) {
      const data = Math.round(install * 0.6);
      parts.push({ kind: "local", path: [local, p.name.split(" ")[0]].join("\\"), bytes: data, cacheBytes: Math.round(data * 0.55), files: 900, shared: false });
    }
    if (i % 3 === 0) {
      parts.push({ kind: "roaming", path: [roaming, p.name.split(" ")[0]].join("\\"), bytes: 12 * MB, cacheBytes: 0, files: 40, shared: i === 0 });
    }
    return { id: p.id, total: parts.reduce((s, x) => s + x.bytes, 0), parts, partial: i === 4 };
  });
}

export function mockLinkSummary(): Record<string, LinkCounts> {
  const zero = { services: 0, tasks: 0, startup: 0, contextMenu: 0, fileAssoc: 0 };
  return {
    [MOCK_PROGRAMS[0].id]: { ...zero, contextMenu: 3, fileAssoc: 38 },
    [MOCK_PROGRAMS[1].id]: { ...zero, contextMenu: 4, fileAssoc: 2 },
    [MOCK_PROGRAMS[4].id]: { ...zero, services: 2, tasks: 3, startup: 1 },
    [MOCK_PROGRAMS[3].id]: { ...zero, startup: 1 },
  };
}

export function mockDetails(id: string): Details {
  const p = MOCK_PROGRAMS.find((x) => x.id === id);
  const dir = p?.installLocation ?? String.raw`C:\Program Files\App`;
  const links: Details["links"] = [];
  const c = mockLinkSummary()[id];
  if (c?.services) links.push({ kind: "service", name: "Contoso Display Service", target: `${dir}\ContosoDisplay.exe`, location: String.raw`HKLM\SYSTEM\CurrentControlSet\Services\ContosoDisplaySvc`, note: ML("自动") });
  if (c?.tasks) links.push({ kind: "task", name: String.raw`\Contoso Graphics SelfUpdate`, target: `${dir}\CgUpdater.exe`, location: String.raw`C:\Windows\System32\Tasks\Contoso Graphics SelfUpdate`, note: null });
  if (c?.startup) links.push({ kind: "startup", name: p?.name ?? "App", target: `${dir}\app.exe`, location: String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\App`, note: null });
  for (let i = 0; i < Math.min(c?.contextMenu ?? 0, 3); i++) links.push({ kind: "contextMenu", name: ["7-Zip", "Open Git Bash here", "Open Git GUI here"][i], target: `${dir}\shell.dll`, location: String.raw`HKCR\*\shellex\ContextMenuHandlers\7-Zip`, note: ML("所有文件") });
  for (let i = 0; i < Math.min(c?.fileAssoc ?? 0, 6); i++) links.push({ kind: "fileAssoc", name: `App.${["zip", "7z", "rar", "tar", "gz", "xz"][i]}`, target: `${dir}\app.exe`, location: String.raw`HKCR\App.zip`, note: `.${["zip", "7z", "rar", "tar", "gz", "xz"][i]}` });
  const registry: Details["registry"] = [];
  if (p?.regKey) registry.push({ path: p.regKey, values: 12, capped: false, why: ML("卸载项") });
  const pub = (p?.publisher ?? "App").split(" ")[0];
  const prod = (p?.name ?? "App").split(" ")[0];
  registry.push({ path: ["HKCU", "Software", pub, prod].join("\\"), values: 58, capped: false, why: tt("发布者 \\ 程序名", "Publisher \\ program") });
  for (const l of links) if (l.location.startsWith("HK")) registry.push({ path: l.location, values: 3, capped: false, why: ML("关联项") });
  return { links, registry };
}

// ---------- 阶段 3 ----------

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
let mockName = "";
let mockStop: (() => void) | null = null;
let mockLeftovers: Leftover[] = [];
const mockJournals: Journal[] = [];
let mockAppx = false;

function lo(id: number, o: Partial<Leftover> & Pick<Leftover, "kind" | "target" | "confidence" | "reason">): Leftover {
  return { id, value: null, name: null, bytes: null, checked: o.confidence === "high", blocked: null, ...o };
}

export const mockStage3 = {
  async begin(id: string, force: boolean): Promise<BeginInfo> {
    await wait(600);
    const p = MOCK_PROGRAMS.find((x) => x.id === id)!;
    mockName = p.name;
    mockAppx = p.kind === "appx";
    if (mockAppx && p.category === "system") throw ML("Windows 自带的应用，不能卸载");
    const cmd = mockAppx ? tt(`移除应用包 ${p.id}`, `Remove app package ${p.id}`) : p.uninstallCmd;
    return { name: p.name, commandLine: force ? null : cmd, force };
  },
  async restorePoint(): Promise<RpResult> {
    await wait(1500);
    return { status: "skipped", message: ML("系统 24 小时内已经创建过还原点，这次没有新建") };
  },
  run(onLong: () => void): Promise<RunResult> {
    return new Promise((resolve) => {
      const t1 = setTimeout(onLong, 2500);
      const t2 = setTimeout(() => resolve({ outcome: "finished", exitCode: 0 }), 5000);
      mockStop = () => {
        clearTimeout(t1);
        clearTimeout(t2);
        resolve({ outcome: "stopped", exitCode: null });
      };
    });
  },
  async stop() {
    mockStop?.();
  },
  async scan(): Promise<Leftover[]> {
    await wait(1200);
    const L = String.raw`C:\Users\me\AppData`;
    mockLeftovers = [
      lo(0, { kind: "dir", target: String.raw`C:\Program Files\obs-studio`, bytes: 18_400_000, confidence: "high", reason: ML("安装目录") }),
      lo(1, { kind: "dir", target: String.raw`${L}\Roaming\obs-studio`, bytes: 212_000_000, confidence: "high", reason: ML("卸载前记录的用户数据") }),
      lo(2, { kind: "dir", target: String.raw`${L}\Local\obs-studio\cache`, bytes: 96_000_000, confidence: "high", reason: ML("卸载前记录的缓存") }),
      lo(3, { kind: "dir", target: String.raw`C:\ProgramData\Microsoft\Windows\Start Menu\Programs\OBS Studio`, bytes: 4_000, confidence: "high", reason: ML("开始菜单文件夹") }),
      lo(4, { kind: "dir", target: String.raw`C:\Users\me\Documents\OBS`, bytes: 1_300_000_000, confidence: "medium", reason: ML("名称相同，可能含有你的录像") }),
      lo(5, { kind: "dir", target: String.raw`C:\Program Files\Common Files\VST3`, bytes: 52_000_000, confidence: "low", reason: ML("多个程序共用"), blocked: null }),
      lo(6, { kind: "regKey", target: String.raw`HKLM\SOFTWARE\OBS Studio`, confidence: "high", reason: ML("卸载前记录的注册表键") }),
      lo(7, { kind: "regKey", target: String.raw`HKCU\Software\OBS Studio`, confidence: "high", reason: ML("卸载前记录的注册表键") }),
      lo(8, { kind: "regValue", target: String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value: "OBS Virtual Camera", confidence: "high", reason: ML("开机自启") }),
      lo(9, { kind: "regKey", target: String.raw`HKCR\CLSID\{A3FCE0F5-3493-419F-958A-ABA1250EC20B}`, confidence: "medium", reason: ML("COM 组件，可能被其它程序使用") }),
      lo(10, { kind: "regKey", target: String.raw`HKLM\SOFTWARE\Microsoft`, confidence: "low", reason: ML("上级键"), blocked: ML("系统使用的注册表位置") }),
      lo(11, { kind: "service", target: String.raw`HKLM\SYSTEM\CurrentControlSet\Services\OBSVirtualCam`, name: "OBSVirtualCam", confidence: "high", reason: ML("服务的程序文件已不存在") }),
      lo(12, { kind: "task", target: String.raw`\OBS\Updater`, confidence: "medium", reason: ML("名称匹配") }),
    ];
    return mockLeftovers;
  },
  async clean(ids: number[], mode: DeleteMode): Promise<Journal> {
    await wait(1500);
    const items = mockLeftovers.filter((l) => ids.includes(l.id)).map((l, i) => {
      const file = l.kind === "file" || l.kind === "dir";
      return {
        kind: l.kind, target: l.target, value: l.value, name: l.name, bytes: l.bytes,
        status: i === 1 ? ("failed" as const) : ("done" as const),
        detail: i === 1 ? ML("文件被其他程序占用") : null,
        backup: file ? null : "x.reg", recycled: file && mode === "recycle" ? "x" : null,
        purged: file && mode === "permanent" && i !== 1, restored: null,
      };
    });
    const j: Journal = {
      id: String(Date.now()), program: mockName, publisher: null, version: null, created: Date.now(),
      ranUninstaller: true, restorePoint: null, items, restoredAt: null, appx: mockAppx,
    };
    mockJournals.unshift(j);
    return structuredClone(j);
  },
  async history(): Promise<Journal[]> {
    await wait(300);
    if (mockJournals.length === 0) {
      mockJournals.push({
        id: "1730000000000", program: "Notepad++", publisher: "Notepad++ Team", version: "8.6", created: Date.now() - 3 * 86_400_000,
        ranUninstaller: true, restorePoint: ML("卸载 Notepad++ 之前"), restoredAt: null,
        items: [
          { kind: "dir", target: String.raw`C:\Users\me\AppData\Roaming\Notepad++`, value: null, name: null, bytes: 2_400_000, status: "done", detail: null, backup: null, recycled: "x", restored: null },
          { kind: "regKey", target: String.raw`HKCU\Software\Notepad++`, value: null, name: null, bytes: null, status: "done", detail: null, backup: "1.reg", recycled: null, restored: null },
          { kind: "file", target: String.raw`C:\Program Files\Notepad++\plugins\x.dll`, value: null, name: null, bytes: 80_000, status: "failed", detail: ML("文件被其他程序占用"), backup: null, recycled: null, restored: null },
        ],
      });
      mockJournals.unshift({
        id: "1730100000000", program: "7-Zip 24.08 (x64)", publisher: "Igor Pavlov", version: "24.08", created: Date.now() - 2 * 3_600_000,
        ranUninstaller: true, restorePoint: null, restoredAt: null, source: "cli", items: [],
      });
    }
    return structuredClone(mockJournals);
  },
  async undo(id: string): Promise<Journal> {
    await wait(800);
    const j = mockJournals.find((x) => x.id === id)!;
    j.restoredAt = Date.now();
    for (const e of j.items) if (e.status === "done" && !e.purged) e.restored = { Ok: null };
    return structuredClone(j);
  },
  async rebootDelete(id: string, targets: string[]): Promise<Journal> {
    await wait(400);
    const j = mockJournals.find((x) => x.id === id)!;
    for (const e of j.items) if (targets.includes(e.target)) e.status = "rebootPending";
    return structuredClone(j);
  },
};

// ---- 批量卸载 ----

let mockBatchItems: BatchItem[] = [];
let mockBatchGroups: BatchGroup[] = [];
let mockSkip: (() => void) | null = null;
let mockAbort = false;

export const mockBatch = {
  async begin(ids: string[]): Promise<BatchItem[]> {
    await wait(700);
    mockAbort = false;
    mockBatchItems = ids.map((id) => {
      const p = MOCK_PROGRAMS.find((x) => x.id === id)!;
      const bad = !p.uninstallCmd && p.kind !== "appx" && p.kind !== "msi";
      return {
        id, name: p.name, state: bad ? "failed" : "waiting", error: bad ? ML("注册表里没有卸载命令") : null, exitCode: null,
        canQuiet: p.kind === "appx" || p.kind === "msi" || !!p.quietUninstallCmd || p.name.startsWith("OBS"), ranQuiet: false, appx: p.kind === "appx",
      };
    });
    return structuredClone(mockBatchItems);
  },
  async run(quiet: boolean, onProgress: (items: BatchItem[]) => void): Promise<BatchItem[]> {
    for (let i = 0; i < mockBatchItems.length; i++) {
      const it = mockBatchItems[i];
      if (it.state !== "waiting") continue;
      if (mockAbort) { it.state = "skipped"; onProgress(structuredClone(mockBatchItems)); continue; }
      it.state = "running";
      it.ranQuiet = quiet && it.canQuiet;
      onProgress(structuredClone(mockBatchItems));
      const skipped = await new Promise<boolean>((resolve) => {
        const t = setTimeout(() => resolve(false), it.ranQuiet ? 1500 : 3000);
        mockSkip = () => { clearTimeout(t); resolve(true); };
      });
      mockSkip = null;
      if (skipped) { it.state = "skipped"; it.error = ML("已停止等待，它的卸载程序可能还在运行"); }
      else if (i === 2) { it.state = "stillRegistered"; it.exitCode = 1602; }
      else { it.state = "finished"; it.exitCode = 0; }
      onProgress(structuredClone(mockBatchItems));
    }
    return structuredClone(mockBatchItems);
  },
  async skip() { mockSkip?.(); },
  async stopAll() { mockAbort = true; mockSkip?.(); },
  async scan(): Promise<BatchGroup[]> {
    await wait(1200);
    const L = String.raw`C:\Users\me\AppData`;
    let n = 0;
    mockBatchGroups = mockBatchItems
      .map((it, i) => ({ it, i }))
      .filter(({ it }) => it.state === "finished")
      .map(({ it, i }) => {
        const dir = it.name.split(" ")[0];
        const B = "\\";
        const ls: Leftover[] = [
          lo(n++, { kind: "dir", target: [L, "Roaming", dir].join(B), bytes: 40_000_000 + i * 9_000_000, confidence: "high", reason: ML("卸载前记录的用户数据") }),
          lo(n++, { kind: "dir", target: [L, "Local", dir, "cache"].join(B), bytes: 12_000_000, confidence: "high", reason: ML("卸载前记录的缓存") }),
          lo(n++, { kind: "regKey", target: ["HKCU", "Software", dir].join(B), confidence: "high", reason: ML("卸载前记录的注册表键") }),
          lo(n++, { kind: "dir", target: ["C:", "Users", "me", "Documents", dir].join(B), bytes: 300_000_000, confidence: "medium", reason: ML("名称相同，可能含有你的文件") }),
        ];
        if (i === 0) ls.push(lo(n++, { kind: "task", target: ["", dir, "Updater"].join(B), confidence: "medium", reason: ML("名称匹配") }));
        return { item: i, id: it.id, name: it.name, leftovers: ls };
      });
    return structuredClone(mockBatchGroups);
  },
  async clean(ids: number[], mode: DeleteMode): Promise<Journal[]> {
    await wait(1500);
    const out: Journal[] = [];
    for (const g of mockBatchGroups) {
      const items = g.leftovers.filter((l) => ids.includes(l.id)).map((l, i) => {
        const file = l.kind === "file" || l.kind === "dir";
        const fail = g.item === 0 && i === 1;
        return {
          kind: l.kind, target: l.target, value: l.value, name: l.name, bytes: l.bytes,
          status: fail ? ("failed" as const) : ("done" as const), detail: fail ? ML("文件被其他程序占用") : null,
          backup: file ? null : "x.reg", recycled: file && mode === "recycle" ? "x" : null,
          purged: file && mode === "permanent" && !fail, restored: null,
        };
      });
      if (items.length === 0) continue;
      const j: Journal = {
        id: String(Date.now() + out.length), program: g.name, publisher: null, version: null, created: Date.now(),
        ranUninstaller: true, restorePoint: null, items, restoredAt: null, batch: "1",
      };
      mockJournals.unshift(j);
      out.push(structuredClone(j));
    }
    return out;
  },
};

// ---- 阶段 4：注册表 ----

let mockFindings: Finding[] = [];

function fd(id: number, o: Partial<Finding> & Pick<Finding, "group" | "tag" | "kind" | "target" | "confidence" | "reason">): Finding {
  return {
    id, value: null, name: null, bytes: null, checked: o.confidence === "high", blocked: null, detail: null, values: null, ...o,
  };
}

export const mockStage4 = {
  async scan(): Promise<Finding[]> {
    await wait(1300);
    const U = String.raw`HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall`;
    mockFindings = [
      fd(0, { group: "orphan", tag: ML("键"), kind: "regKey", target: String.raw`HKCU\Software\Dropbox`, confidence: "high", reason: ML("Dropbox · 2026-08-02 已卸载"), values: 34 }),
      fd(1, { group: "orphan", tag: ML("键"), kind: "regKey", target: String.raw`HKLM\SOFTWARE\WOW6432Node\Dropbox`, confidence: "high", reason: ML("Dropbox · 2026-08-02 已卸载"), values: 12 }),
      fd(2, { group: "orphan", tag: ML("值"), kind: "regValue", target: String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value: "FoxitUpdater", confidence: "high", reason: ML("Foxit Reader · 2026-05-19 已卸载") }),
      fd(3, { group: "orphan", tag: ML("键"), kind: "regKey", target: String.raw`HKLM\SOFTWARE\Old Editor\Demo 3`, confidence: "medium", reason: ML("安装目录已不存在，没有对应的已安装程序"), detail: String.raw`D:\Old Editor 3`, values: 3 }),
      fd(4, { group: "uninstall", tag: ML("卸载项"), kind: "regKey", target: String.raw`${U}\{4F1E2B7A-0C11-4D5E-9A3B-7F21C8D0E6A1}`, confidence: "high", reason: ML("「Foxit Reader」的程序目录和卸载程序都已不存在"), detail: String.raw`C:\Program Files (x86)\Foxit Software\unins000.exe` + "\n" + String.raw`C:\Program Files (x86)\Foxit Software` }),
      fd(5, { group: "brokenRef", tag: ML("关联"), kind: "regValue", target: String.raw`HKLM\SOFTWARE\Classes\.pdf\OpenWithProgids`, value: "FoxitReader.Document", confidence: "high", reason: ML("文件关联 → 程序已删除") }),
      fd(6, { group: "brokenRef", tag: ML("关联"), kind: "regKey", target: String.raw`HKLM\SOFTWARE\Classes\FoxitReader.Document`, confidence: "high", reason: ML("打开方式 → 文件不存在"), detail: String.raw`C:\Program Files (x86)\Foxit Software\FoxitReader.exe` }),
      fd(7, { group: "brokenRef", tag: ML("自启"), kind: "regValue", target: String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value: "DropboxUpdate", confidence: "high", reason: ML("开机自启 → 文件不存在"), detail: String.raw`C:\Program Files\Dropbox\Update\DropboxUpdate.exe` }),
      fd(8, { group: "brokenRef", tag: ML("右键"), kind: "regKey", target: String.raw`HKLM\SOFTWARE\Classes\Directory\shell\FoxitPDF`, confidence: "high", reason: ML("右键菜单 → 文件不存在"), detail: String.raw`C:\Program Files (x86)\Foxit Software\FoxitReader.exe` }),
      fd(9, { group: "brokenRef", tag: ML("路径"), kind: "regKey", target: String.raw`HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\Dropbox.exe`, confidence: "high", reason: ML("程序路径 → 文件不存在"), detail: String.raw`C:\Program Files\Dropbox\Client\Dropbox.exe` }),
      fd(10, { group: "brokenRef", tag: ML("关联"), kind: "regKey", target: String.raw`HKLM\SOFTWARE\Classes\VisualStudio.sln.17`, confidence: "medium", reason: ML("打开方式 → 文件不存在（所属程序还装着，默认不选）"), detail: String.raw`C:\Program Files\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\devenv.exe` }),
      fd(11, { group: "brokenRef", tag: "COM", kind: "regKey", target: String.raw`HKLM\SOFTWARE\Classes\CLSID\{9C2B5E31-6F0A-4B8C-A1D2-3E4F5A6B7C8D}`, confidence: "low", reason: ML("COM 组件 → 文件不存在"), detail: String.raw`C:\Program Files\Foxit Software\FoxitShell.dll` }),
      fd(12, { group: "brokenRef", tag: "COM", kind: "regKey", target: String.raw`HKLM\SOFTWARE\Classes\CLSID\{0A1B2C3D-4E5F-6071-8293-A4B5C6D7E8F9}`, confidence: "low", reason: ML("COM 组件 → 文件不存在（在 Windows 目录下，默认不选）"), detail: String.raw`C:\Windows\System32\oldcodec.dll` }),
    ];
    return structuredClone(mockFindings);
  },
  async clean(ids: number[]): Promise<Journal> {
    await wait(1200);
    const items = mockFindings.filter((f) => ids.includes(f.id)).map((f, i) => ({
      kind: f.kind, target: f.target, value: f.value, name: f.name, bytes: null,
      status: i === 2 ? ("skipped" as const) : ("done" as const),
      detail: i === 2 ? ML("扫描后又恢复正常了，没有删除") : null,
      backup: "x.reg", recycled: null, restored: null,
    }));
    const j: Journal = {
      id: String(Date.now()), program: ML("注册表清理"), publisher: null, version: null, created: Date.now(),
      ranUninstaller: false, restorePoint: null, items, restoredAt: null, source: "registry",
    };
    mockJournals.unshift(j);
    mockFindings = [];
    return structuredClone(j);
  },
  async export(ids: number[]): Promise<{ path: string; count: number }> {
    await wait(500);
    return { path: tt(String.raw`C:\Users\me\Documents\UninstallPro\注册表备份-20261106-1530.reg`, String.raw`C:\Users\me\Documents\UninstallPro\registry-backup-20261106-1530.reg`), count: ids.length };
  },
  async preview(path: string, value: string | null): Promise<RegPreview> {
    await wait(200);
    if (value) return { values: [[value, String.raw`"C:\Program Files\Dropbox\Update\DropboxUpdate.exe" /silent`]], total: 1, subkeys: 0 };
    const vals: [string, string][] = [
      [ML("(默认)"), path.split("\\").pop() ?? ""],
      ["InstallDir", String.raw`C:\Program Files\Dropbox`],
      ["Version", "212.4.5767"],
      ["Flags", "0x00000001 (1)"],
    ];
    return { values: vals, total: 34, subkeys: 2 };
  },
};

// ---- 阶段 5：空间 ----

let mockSpace: SpaceItem[] = [];

export const mockStage5 = {
  async summary(): Promise<DriveUsage> {
    await wait(100);
    return { drive: "C:", used: 386 * 1024 ** 3, total: 476 * 1024 ** 3 };
  },
  async list(): Promise<SpaceItem[]> {
    await wait(900);
    const L = String.raw`C:\Users\me\AppData\Local`;
    const R = String.raw`C:\Users\me\AppData\Roaming`;
    const P = MOCK_PROGRAMS;
    let id = 0;
    const cache = (prog: Program, path: string, bytes: number, busy = false): SpaceItem => ({
      id: id++, kind: "dir", target: path, value: null, name: prog.name, bytes, confidence: "high",
      reason: busy ? ML("程序正在运行") : ML("缓存，程序需要时会重新生成"), checked: !busy, blocked: null,
      group: "cache", programId: prog.id,
    });
    const orphan = (path: string, bytes: number, confidence: SpaceItem["confidence"], reason: string): SpaceItem => ({
      id: id++, kind: "dir", target: path, value: null, name: null, bytes, confidence, reason,
      checked: confidence === "high", blocked: null, group: "orphan", programId: null,
    });
    mockSpace = [
      cache(P[2], String.raw`${L}\obs-studio\cache`, 412 * MB),
      cache(P[4], String.raw`${L}\Contoso\Graphics Center\CefCache`, 268 * MB, true),
      cache(P[0], String.raw`${L}\7-Zip\Cache`, 96 * MB),
      cache(P[1], String.raw`${L}\Git\GPUCache`, 22 * MB),
      cache(P[5], String.raw`${R}\Foxit Software\Code Cache`, 9 * MB),
      orphan(String.raw`${R}\Dropbox`, 1_240 * MB, "high", ML("Dropbox · 2026-08-02 已卸载")),
      orphan(String.raw`C:\ProgramData\Foxit Reader`, 186 * MB, "high", ML("Foxit Reader · 2026-05-19 已卸载")),
      orphan(String.raw`${L}\OldGame Launcher`, 820 * MB, "medium", ML("没有已安装的程序认领，30 天以上没有改动")),
      orphan(String.raw`C:\Program Files\SomeTool`, 64 * MB, "medium", ML("没有已安装的程序认领，30 天以上没有改动")),
      orphan(String.raw`${L}\node-gyp`, 140 * MB, "low", ML("没有已安装的程序认领，但最近还在被使用")),
    ];
    return structuredClone(mockSpace);
  },
  async clean(ids: number[], mode: DeleteMode): Promise<Journal> {
    await wait(1400);
    const items = mockSpace.filter((x) => ids.includes(x.id)).map((x, i) => ({
      kind: x.kind, target: x.target, value: null, name: x.name, bytes: x.bytes,
      status: i === 1 ? ("failed" as const) : ("done" as const),
      detail: i === 1 ? ML("3 个文件被占用或没有权限，其余已删除") : null,
      backup: null, recycled: mode === "recycle" ? "x" : null, purged: mode === "permanent" && i !== 1, restored: null,
    }));
    const j: Journal = {
      id: String(Date.now()), program: ML("缓存清理"), publisher: null, version: null, created: Date.now(),
      ranUninstaller: false, restorePoint: null, items, restoredAt: null, source: "space",
    };
    mockJournals.unshift(j);
    mockSpace = [];
    return structuredClone(j);
  },
};

// ---- 第二期 B：整盘扫描 ----

const GB = 1024 ** 3;

interface MockNode {
  name: string;
  size: number;
  files: number;
  modified: number;
  kids?: MockNode[];
  file?: boolean;
  note?: string;
  rec?: RecLevel;
  block?: string;
  programId?: string;
  cleanableId?: number;
}

const day = (d: number) => Date.now() - d * 86_400_000;
const dir = (name: string, gb: number, files: number, d: number, extra: Partial<MockNode> = {}, kids?: MockNode[]): MockNode => ({
  name, size: gb * GB, files, modified: day(d), kids: kids ?? [], ...extra,
});
const file = (name: string, gb: number, d: number, extra: Partial<MockNode> = {}): MockNode => ({
  name, size: gb * GB, files: 1, modified: day(d), file: true, ...extra,
});

function mockTree(): MockNode {
  const sys = ML("Windows 的一部分，不能在这里删");
  const shell = ML("系统文件夹本身不能删，可以删里面的东西");
  const users = dir("Users", 205.6, 2_861_440, 0, { note: ML("所有用户的文件夹"), rec: "no", block: shell }, [
    dir("me", 205.3, 2_861_002, 0, { note: ML("你的用户文件夹"), block: shell }, [
      dir("AppData", 98.4, 1_532_118, 0, { note: ML("程序的数据和设置"), block: shell }, [
        dir("Local", 71.2, 1_101_220, 0, { note: ML("程序的本地数据和缓存"), block: shell }, [
          dir("Temp", 6.4, 48_211, 0, { note: ML("临时文件，可在「垃圾清理」里清"), rec: "ok" }),
          dir("obs-studio", 2.1, 3_102, 3, {}, [dir("cache", 0.4, 2_210, 3, { note: ML("缓存，删了会自己重新生成"), rec: "ok", cleanableId: 0 })]),
          dir("Packages", 9.8, 210_334, 1, { note: ML("商店应用的数据"), rec: "no" }),
          dir("OldGame Launcher", 0.8, 1_204, 210, { note: ML("已卸载软件留下的文件夹"), rec: "ok", cleanableId: 7 }),
        ]),
        dir("Roaming", 26.9, 430_211, 0, { note: ML("程序的设置和数据"), block: shell }, [
          dir("Dropbox", 1.2, 8_120, 120, { note: ML("已卸载软件留下的文件夹"), rec: "ok", cleanableId: 5 }),
        ]),
        dir("LocalLow", 0.3, 5_099, 8, { note: ML("低权限程序的数据（多为游戏和浏览器插件）"), block: shell }),
      ]),
      dir("Downloads", 48.7, 2_224, 2, { note: ML("下载的文件，常有装完就没用的安装包"), block: shell }, [
        file("Windows11_24H2.iso", 5.8, 108, { note: ML("系统或软件镜像，装完通常可以删"), rec: "ok" }),
        file("VSCodeUserSetup-x64.exe", 0.1, 30, { note: ML("安装包，装完通常可以删"), rec: "ok" }),
        dir("photos-backup-2025", 12.4, 2_011, 200),
      ]),
      dir("Documents", 22.1, 98_120, 1, { note: ML("文档"), block: shell }),
      dir("Videos", 31.4, 312, 14, { note: ML("视频"), block: shell }, [file("recording-0912.mkv", 8.2, 79), file("recording-0815.mkv", 6.9, 106)]),
      dir("code", 4.7, 230_000, 0, {}, [dir("node_modules", 2.3, 180_211, 6, { note: ML("Node.js 依赖，在项目里重新 npm install 就能恢复"), rec: "ok" })]),
    ]),
  ]);
  const win = dir("Windows", 39.2, 202_889, 0, { note: ML("Windows 系统文件，不能删"), rec: "no", block: ML("在 Windows 目录下") }, [
    dir("WinSxS", 11.8, 81_022, 1, { note: ML("系统组件备份，只能用系统自带的「磁盘清理」瘦身"), rec: "no", block: ML("在 Windows 目录下") }),
    dir("System32", 9.1, 22_110, 1, { note: ML("系统核心，不能删"), rec: "no", block: ML("在 Windows 目录下") }),
    dir("Installer", 4.6, 1_120, 30, { note: ML("已安装程序的安装缓存，删了会导致程序无法卸载或修复"), rec: "no", block: ML("在 Windows 目录下") }),
    dir("SoftwareDistribution", 3.9, 9_002, 2, { note: ML("Windows 更新的下载缓存，用「磁盘清理」清理"), rec: "mid", block: ML("在 Windows 目录下") }),
    dir("Temp", 0.6, 3_811, 0, { note: ML("系统临时文件，可在「垃圾清理」里清"), rec: "ok", block: ML("在 Windows 目录下") }),
  ]);
  const pf = ML("已安装的程序请在「所有程序」里卸载");
  return dir("C:", 345.2, 3_212_384, 0, { block: ML("整个盘") }, [
    users,
    win,
    dir("Program Files", 11.2, 27_467, 1, { note: ML("已安装的程序，到「所有程序」里卸载"), rec: "mid", block: pf }, [
      dir("OBS Studio", 0.6, 2_310, 40, { note: ML("「OBS Studio」的安装目录，到「所有程序」里卸载"), rec: "mid", block: ML("属于已安装的「OBS Studio」，请在「所有程序」里卸载"), programId: MOCK_PROGRAMS[2]?.id }),
      dir("WindowsApps", 6.1, 18_220, 2, { note: ML("商店应用，由 Windows 管理，到「所有程序」里卸载"), rec: "no", block: pf }),
    ]),
    dir("Program Files (x86)", 13.6, 29_672, 1, { note: ML("已安装的32 位程序，到「所有程序」里卸载"), rec: "mid", block: pf }),
    dir("ProgramData", 8.9, 57_473, 0, { note: ML("程序的共享数据，删之前先确认是哪个程序的"), rec: "mid", block: shell }),
    dir("VendorTools", 5.4, 5_948, 230),
    file("pagefile.sys", 16, 0, { note: ML("虚拟内存文件，由 Windows 管理"), rec: "no", block: ML("Windows 正在使用") }),
    file("hiberfil.sys", 12.7, 0, { note: ML("休眠文件；不用休眠的话可以用 powercfg /h off 关掉休眠去掉它"), rec: "mid", block: ML("Windows 正在使用") }),
    dir("$Recycle.Bin", 3.2, 410, 1, { note: ML("回收站；在桌面上清空回收站即可"), rec: "mid", block: ML("系统文件夹") }),
  ]);
}

let diskTree: MockNode | null = null;
let diskIds: MockNode[] = [];
let diskParent = new Map<MockNode, MockNode>();
let diskScanAt = 0;
let diskCancel = false;

function indexTree(root: MockNode) {
  diskIds = [];
  diskParent = new Map();
  const walk = (n: MockNode) => {
    if (!n.file) diskIds.push(n);
    for (const k of n.kids ?? []) {
      diskParent.set(k, n);
      walk(k);
    }
  };
  walk(root);
}

function pathOfNode(n: MockNode): string {
  const parts: string[] = [];
  for (let x: MockNode | undefined = n; x; x = diskParent.get(x)) parts.unshift(x.name);
  return parts.join("\\").replace(/^C:$/, "C:\\");
}

function rowOf(n: MockNode): DiskRow {
  return {
    id: n.file ? null : diskIds.indexOf(n), name: n.name, path: pathOfNode(n), size: n.size, files: n.files,
    dirs: (n.kids ?? []).filter((k) => !k.file).length, modified: n.modified, isFile: !!n.file, rest: 0, denied: false,
    note: n.note ?? null, rec: n.rec ?? null, programId: n.programId ?? null, cleanableId: n.cleanableId ?? null, block: n.block ?? null,
  };
}

const MOCK_DRIVES: DriveInfo[] = [
  { drive: "C:", label: "", total: 476 * GB, free: 130.8 * GB, system: true, removable: false },
  { drive: "D:", label: ML("数据"), total: 931 * GB, free: 594 * GB, system: false, removable: false },
];

export const mockDisk = {
  async drives(): Promise<DriveInfo[]> {
    await wait(60);
    return structuredClone(MOCK_DRIVES);
  },
  async scan(drive: string, onProgress: (p: DiskProgress) => void, onDone: (c: boolean) => void): Promise<() => void> {
    diskCancel = false;
    let stopped = false;
    const t0 = Date.now();
    const tick = setInterval(() => {
      if (stopped) return;
      const f = Math.min(1, (Date.now() - t0) / 2400);
      onProgress({ drive, files: Math.round(3_212_384 * f), bytes: 345 * GB * f, dirs: Math.round(410_000 * f), current: String.raw`C:\Users\me\AppData\Local\Packages\Microsoft.Windows` });
      if (diskCancel || f >= 1) {
        clearInterval(tick);
        if (!diskCancel) {
          diskTree = mockTree();
          indexTree(diskTree);
          diskScanAt = Date.now();
        }
        onDone(diskCancel);
      }
    }, 200);
    return () => {
      stopped = true;
      clearInterval(tick);
    };
  },
  async cancel() {
    diskCancel = true;
  },
  async overview(): Promise<DiskOverview | null> {
    await wait(80);
    if (!diskTree) return null;
    const d = MOCK_DRIVES[0];
    const used = d.total - d.free;
    const seg = { program: 75.6 * GB, user: 118.3 * GB, other: 56.6 * GB, cleanable: 18.6 * GB };
    const system = used - seg.program - seg.user - seg.other - seg.cleanable;
    return {
      drive: "C:", total: d.total, used, free: d.free,
      segments: [
        { key: "program", label: ML("程序"), bytes: seg.program },
        { key: "user", label: ML("用户文件"), bytes: seg.user },
        { key: "system", label: ML("系统"), bytes: system },
        { key: "other", label: ML("其他"), bytes: seg.other },
        { key: "cleanable", label: ML("可以清理"), bytes: seg.cleanable },
      ],
      programsEstimated: false, files: diskTree.files, dirs: 410_212, unreadable: 37, elapsedMs: 9_800, finishedAt: diskScanAt,
    };
  },
  async children(id: number): Promise<DiskChildren> {
    await wait(120);
    const n = diskIds[id];
    if (!n) throw ML("这个文件夹已经不在了");
    const crumbs: [number, string][] = [];
    for (let x: MockNode | undefined = n; x; x = diskParent.get(x)) crumbs.unshift([diskIds.indexOf(x), x.name]);
    const rows = (n.kids ?? []).map(rowOf).sort((a, b) => b.size - a.size);
    const known = rows.reduce((a, r) => a + r.size, 0);
    if (n.size - known > 0.05 * GB)
      rows.push({ ...rowOf({ name: "", size: 0, files: 0, modified: 0 }), name: tt(`其他 ${n.kids?.length ? 312 : 1_204} 个文件`, `${n.kids?.length ? 312 : 1_204} other files`), size: n.size - known, files: Math.max(0, n.files - 10), rest: 312, path: "" });
    return { crumbs, me: rowOf(n), rows };
  },
  async top(): Promise<DiskRow[]> {
    await wait(150);
    const out: DiskRow[] = [];
    const walk = (n: MockNode) => {
      if (n.file) out.push(rowOf(n));
      for (const k of n.kids ?? []) walk(k);
    };
    if (diskTree) walk(diskTree);
    return out.sort((a, b) => b.size - a.size);
  },
  async byType(): Promise<ByType> {
    await wait(100);
    const t = (ext: string, group: string, label: string, gb: number, files: number) => ({ ext, group, label, bytes: gb * GB, files });
    const exts = [
      t(".dll", "program", ML("程序组件"), 62.9, 64_586), t(".sys", "system", ML("系统文件"), 38.5, 4_019), t(".mkv", "video", ML("视频"), 24.6, 41),
      t(".exe", "program", ML("程序组件"), 24.2, 13_908), t(".iso", "disk", ML("磁盘镜像"), 18.4, 4), t(".pak", "game", ML("游戏和程序资源"), 17.0, 1_204),
      t("", "other", ML("其他文件"), 15.8, 160_351), t(".jpg", "image", ML("图片"), 12.1, 58_220), t(".pyd", "program", ML("程序组件"), 9.5, 19_733),
      t(".py", "code", ML("代码和开发文件"), 9.0, 811_134), t(".log", "data", ML("数据库和日志"), 3.1, 22_014), t("*", "other", ML("其他扩展名"), 41.2, 1_820_330),
    ];
    const groups: Record<string, ReturnType<typeof t>> = {};
    for (const e of exts) {
      const g = (groups[e.group] ??= { ...e, ext: "", bytes: 0, files: 0 });
      g.bytes += e.bytes;
      g.files += e.files;
    }
    return { groups: Object.values(groups).sort((a, b) => b.bytes - a.bytes), exts };
  },
  async recycle(path: string): Promise<Journal> {
    await wait(700);
    const n = diskIds.find((x) => pathOfNode(x) === path) ?? (() => {
      let hit: MockNode | null = null;
      const walk = (x: MockNode) => {
        if (pathOfNode(x) === path) hit = x;
        for (const k of x.kids ?? []) walk(k);
      };
      if (diskTree) walk(diskTree);
      return hit;
    })();
    if (!n) throw ML("已经不存在了");
    if (n.block) throw tt(`不能删除：${n.block}`, `Can't delete: ${n.block}`);
    for (let p = diskParent.get(n); p; p = diskParent.get(p)) {
      p.size -= n.size;
      p.files -= n.files;
    }
    const parent = diskParent.get(n);
    if (parent) parent.kids = parent.kids?.filter((k) => k !== n);
    indexTree(diskTree!);
    const j: Journal = {
      id: String(Date.now()), program: n.name, publisher: null, version: null, created: Date.now(), ranUninstaller: false,
      restorePoint: null, restoredAt: null, source: "space",
      items: [{ kind: n.file ? "file" : "dir", target: path, value: null, name: null, bytes: n.size, status: "done", detail: null, backup: null, recycled: "x", purged: false, restored: null }],
    };
    mockJournals.unshift(j);
    return structuredClone(j);
  },
};

// ---- 阶段 6：启动项与服务、孤儿项 ----

const PF = String.raw`C:\Program Files`;
const PF86 = String.raw`C:\Program Files (x86)`;
const W = String.raw`C:\Windows\System32`;
const RUN = String.raw`HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run`;
const SVC = String.raw`HKLM\SYSTEM\CurrentControlSet\Services`;
const BUILTIN = ML("Windows 自带的，不能在这里修改");

function ar(o: Partial<Autorun> & Pick<Autorun, "kind" | "name" | "target" | "location">): Autorun {
  return { id: `${o.kind}:${o.location}`.toLowerCase(), enabled: true, owner: null, ownerId: null, builtin: false, note: null, locked: null, ...o };
}

let mockAutoruns: Autorun[] = [
  ar({ kind: "startup", name: "GameHub", target: String.raw`${PF86}\GameHub\gamehub.exe`, location: String.raw`${RUN}\GameHub`, owner: "GameHub" }),
  ar({ kind: "startup", name: "Chatly", target: String.raw`C:\Users\me\AppData\Local\Chatly\Update.exe`, location: String.raw`${RUN}\Chatly`, enabled: false }),
  ar({ kind: "startup", name: "OneDrive", target: String.raw`${PF}\Microsoft OneDrive\OneDrive.exe`, location: String.raw`C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\OneDrive.lnk`, owner: "Microsoft OneDrive", note: ML("启动文件夹") }),
  ar({ kind: "startup", name: "Setup", target: String.raw`C:\Temp\setup.exe`, location: String.raw`HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce\Setup`, note: ML("仅下次"), once: true, locked: ML("只在下次开机运行一次，不能禁用") }),
  ar({ kind: "startup", name: "SecurityHealth", target: String.raw`${W}\SecurityHealthSystray.exe`, location: String.raw`HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run\SecurityHealth`, builtin: true, locked: BUILTIN }),
  ar({ kind: "service", name: "GameHub Service", target: String.raw`${PF86}\Common Files\GameHub\hubservice.exe`, location: String.raw`${SVC}\GameHub Service`, note: ML("手动") }),
  ar({ kind: "service", name: "Google Updater Service", target: String.raw`${PF86}\Google\GoogleUpdater\updater.exe`, location: String.raw`${SVC}\GoogleUpdaterService`, note: ML("自动"), owner: "Google Chrome" }),
  ar({ kind: "service", name: "Adobe Acrobat Update Service", target: String.raw`${PF86}\Common Files\Adobe\ARM\armsvc.exe`, location: String.raw`${SVC}\AdobeARMservice`, note: ML("已禁用"), enabled: false }),
  ar({ kind: "service", name: "Windows Update", target: String.raw`${W}\svchost.exe`, location: String.raw`${SVC}\wuauserv`, note: ML("手动"), builtin: true, locked: BUILTIN }),
  ar({ kind: "task", name: String.raw`\GoogleSystem\GoogleUpdater\GoogleUpdaterTaskSystem`, target: String.raw`${PF86}\Google\GoogleUpdater\updater.exe`, location: tt(String.raw`计划任务 \GoogleSystem\GoogleUpdater\GoogleUpdaterTaskSystem`, String.raw`Scheduled task \GoogleSystem\GoogleUpdater\GoogleUpdaterTaskSystem`), owner: "Google Chrome" }),
  ar({ kind: "task", name: String.raw`\ContosoCrashReport`, target: String.raw`${PF}\Contoso Ltd\CrashReport.exe`, location: tt(String.raw`计划任务 \ContosoCrashReport`, String.raw`Scheduled task \ContosoCrashReport`), enabled: false }),
  ar({ kind: "task", name: String.raw`\Microsoft\Windows\Defrag\ScheduledDefrag`, target: String.raw`${W}\defrag.exe`, location: tt(String.raw`计划任务 \Microsoft\Windows\Defrag\ScheduledDefrag`, String.raw`Scheduled task \Microsoft\Windows\Defrag\ScheduledDefrag`), builtin: true, locked: BUILTIN }),
];

let mockOrphans: Leftover[] = [];

export const mockStage6 = {
  async list(): Promise<Autorun[]> {
    await wait(700);
    return structuredClone(mockAutoruns);
  },
  async toggle(id: string, enabled: boolean): Promise<Autorun> {
    await wait(400);
    const a = mockAutoruns.find((x) => x.id === id);
    if (!a) throw ML("找不到这一项，请刷新");
    if (a.locked) throw a.locked;
    if (a.name.startsWith("Adobe") && enabled) throw ML("拒绝访问。");
    a.enabled = enabled;
    if (a.kind === "service") a.note = enabled ? ML("手动") : ML("已禁用");
    return structuredClone(a);
  },
  async scan(): Promise<Leftover[]> {
    await wait(900);
    const why = ML("指向的文件和所在的文件夹都已不存在");
    mockOrphans = [
      lo(0, { kind: "service", target: String.raw`${SVC}\OldVpnSvc`, name: "OldVpnSvc", confidence: "high", reason: tt(`服务「OldVPN Service」${why}（原属于「OldVPN」）`, `Service "OldVPN Service": ${why} (belonged to "OldVPN")`) }),
      lo(1, { kind: "task", target: String.raw`\OldVendor\Updater`, name: String.raw`\OldVendor\Updater`, confidence: "high", reason: tt(String.raw`计划任务「\OldVendor\Updater」`, String.raw`Scheduled task "\OldVendor\Updater": `) + why }),
      lo(2, { kind: "regValue", target: RUN, value: "OldTray", name: "OldTray", confidence: "high", reason: tt(`开机自启「OldTray」${why}`, `Startup item "OldTray": ${why}`) }),
      lo(3, { kind: "file", target: String.raw`C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\Helper.lnk`, name: "Helper", confidence: "high", reason: tt(`开机自启「Helper」${why}`, `Startup item "Helper": ${why}`) }),
      lo(4, { kind: "regValue", target: RUN, value: "Updater", name: "Updater", confidence: "medium", reason: ML("开机自启「Updater」指向的文件已不存在，所在的文件夹还在") }),
      lo(5, { kind: "service", target: String.raw`${SVC}\OldFilter`, name: "OldFilter", confidence: "low", reason: tt(`驱动「OldFilter」${why}`, `Driver "OldFilter": ${why}`) }),
      lo(6, { kind: "service", target: String.raw`${SVC}\DemoMonDrv`, name: "DemoMonDrv", confidence: "low", reason: ML("驱动「DemoMonDrv」指向的文件已不存在，但在 Windows 目录下，可能是系统重定向造成的"), blocked: ML("开机时就加载的驱动，删掉可能无法启动") }),
    ];
    return structuredClone(mockOrphans);
  },
  async clean(ids: number[], mode: DeleteMode): Promise<Journal> {
    await wait(1200);
    const items = mockOrphans.filter((l) => ids.includes(l.id)).map((l, i) => {
      const file = l.kind === "file";
      return {
        kind: l.kind, target: l.target, value: l.value, name: l.name, bytes: null,
        status: i === 3 ? ("failed" as const) : ("done" as const),
        detail: i === 3 ? ML("文件被其他程序占用") : null,
        backup: file ? null : "x.reg", recycled: file && mode === "recycle" ? "x" : null,
        purged: file && mode === "permanent" && i !== 3, restored: null,
      };
    });
    const j: Journal = {
      id: String(Date.now()), program: ML("孤儿项清理"), publisher: null, version: null, created: Date.now(),
      ranUninstaller: false, restorePoint: null, items, restoredAt: null, source: "orphans",
    };
    mockJournals.unshift(j);
    mockOrphans = [];
    return structuredClone(j);
  },
};

// ---- 垃圾清理 ----

let mockJunkItems: JunkItem[] = [];
export const mockJunk = {
  async scan(): Promise<JunkItem[]> {
    await wait(1600);
    const L = String.raw`C:\Users\me\AppData\Local`;
    const GEN = ML("软件临时存的网页图片、显卡着色器、更新包等，删掉后会按需重新生成，不影响设置和文档。");
    let id = 0;
    const it = (category: JunkItem["category"], label: string, target: string, bytes: number | null, count: number, checked: boolean, reason: string): JunkItem =>
      ({ id: id++, category, label, target, bytes, count, checked, reason, details: [], more: 0, programId: null });
    mockJunkItems = [
      it("system", ML("用户临时文件"), String.raw`${L}\Temp`, 1_820 * MB, 412, true, ML("软件安装、解压、运行时临时放的文件，用完常常忘了删。只删 24 小时以前的。")),
      it("system", ML("Windows 临时文件"), String.raw`C:\Windows\Temp`, 310 * MB, 58, true, ML("系统和以管理员身份运行的程序留下的临时文件。只删 24 小时以前的。")),
      it("system", ML("Windows 更新下载缓存"), String.raw`C:\Windows\SoftwareDistribution\Download`, 2_640 * MB, 23, true, ML("Windows 更新下载的安装包，装完后就用不上了；如果还需要，Windows 会重新下载。只删 24 小时以前的。")),
      it("system", ML("错误报告"), String.raw`C:\ProgramData\Microsoft\Windows\WER\ReportArchive`, 48 * MB, 17, true, ML("程序崩溃时 Windows 生成的错误报告，发给微软之后就没用了。")),
      it("system", ML("缩略图缓存"), String.raw`${L}\Microsoft\Windows\Explorer\thumbcache_256.db`, 96 * MB, 9, true, ML("资源管理器为图片、视频预先生成的小图。删掉后打开文件夹时会重新生成，第一次会稍慢。")),
      it("software", ML("OBS Studio 的缓存"), String.raw`${L}\obs-studio\cache`, 412 * MB, 1, true, GEN),
      it("software", ML("Contoso Graphics Center 的缓存"), String.raw`${L}\Contoso\Graphics Center\CefCache`, 268 * MB, 1, false, ML("程序正在运行，默认不勾。")),
      it("software", ML("OBS Studio 的缓存"), String.raw`${L}\obs-studio\GPUCache`, 38 * MB, 1, true, GEN),
      it("software", ML("Git 的缓存"), String.raw`${L}\Git\GPUCache`, 22 * MB, 1, true, GEN),
      it("registry", ML("已卸载软件留下的注册表项"), "", null, 14, true, ML("软件卸载后留在注册表里的设置，没有程序会再用到。")),
      it("registry", ML("指向不存在文件的注册表项"), "", null, 6, true, ML("失效的右键菜单、文件关联、程序路径等，指向的文件已经不存在。")),
      it("shortcut", "Dropbox", String.raw`C:\Users\me\Desktop\Dropbox.lnk`, 1_200, 1, true, tt(String.raw`指向的 C:\Program Files\Dropbox\Client\Dropbox.exe 已经不存在`, String.raw`Target C:\Program Files\Dropbox\Client\Dropbox.exe no longer exists`)),
      it("traces", ML("最近打开的文件列表"), String.raw`C:\Users\me\AppData\Roaming\Microsoft\Windows\Recent`, 420_000, 186, false, ML("资源管理器「快速访问」和开始菜单里「最近使用」的记录（只是快捷方式，不会删到文件本身）。")),
      it("traces", ML("「运行」框历史"), String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\RunMRU`, null, 9, false, ML("按 Win+R 打开的「运行」框里输入过的命令。")),
    ];
    const d = (x: JunkItem, rows: [string, string, number | null][], more = 0) => {
      x.details = rows.map(([path, note, bytes]) => ({ path, note, bytes }));
      x.more = more;
    };
    d(mockJunkItems[0], [
      [String.raw`${L}\Temp\chrome_installer_2025`, ML("文件夹"), 640 * MB],
      [String.raw`${L}\Temp\obs-update.zip`, ML("文件"), 410 * MB],
      [String.raw`${L}\Temp\7zO8A1F.tmp`, ML("文件夹"), 220 * MB],
      [String.raw`${L}\Temp\Contoso Ltd`, ML("文件夹"), 96 * MB],
    ], 408);
    d(mockJunkItems[1], [[String.raw`C:\Windows\Temp\MpCmdRun.log`, ML("文件"), 12 * MB]], 57);
    d(mockJunkItems[9], [
      [String.raw`HKCU\Software\Dropbox`, ML("Dropbox · 键"), null],
      [String.raw`HKLM\SOFTWARE\WOW6432Node\Dropbox`, ML("Dropbox · 键"), null],
    ], 12);
    d(mockJunkItems[13], [["cmd", "", null], ["regedit", "", null], [String.raw`notepad C:\hosts`, "", null]], 6);
    return structuredClone(mockJunkItems);
  },
  async clean(ids: number[], mode: DeleteMode): Promise<Journal> {
    await wait(1400);
    const items: JournalEntry[] = mockJunkItems.filter((x) => ids.includes(x.id)).map((x, i) => ({
      kind: x.category === "registry" || x.target.startsWith("HKCU") ? "regValue" : "dir",
      target: x.target || x.label, value: null, name: x.label, bytes: x.bytes,
      status: i === 0 ? "skipped" : "done",
      detail: i === 0 ? ML("正在使用或没有权限，跳过") : null,
      backup: null, recycled: mode === "recycle" ? "x" : null, purged: mode === "permanent" && i !== 0, restored: null,
    }));
    const j: Journal = {
      id: String(Date.now()), program: ML("垃圾清理"), publisher: null, version: null, created: Date.now(),
      ranUninstaller: false, restorePoint: null, items, restoredAt: null, source: "junk",
    };
    mockJournals.unshift(j);
    mockJunkItems = [];
    return structuredClone(j);
  },
};

// ───────────── 强制卸载 ─────────────

const MOCK_PROCS: ProcInfo[] = [
  { pids: [4120], name: "Gone Player", path: String.raw`D:\Apps\GonePlayer\gone.exe`, icon: null },
  { pids: [5532, 5540], name: "Gone Player Helper", path: String.raw`D:\Apps\GonePlayer\helper.exe`, icon: null },
  { pids: [7781], name: "7-Zip File Manager", path: String.raw`C:\Program Files\7-Zip\7zFM.exe`, icon: null },
  { pids: [9012], name: "Snipaste", path: String.raw`D:\Tools\Snipaste\Snipaste.exe`, icon: null },
];
let mockForcedRunning: ProcInfo[] = [];

function mockResolve(input: ForceInput): ForcedTarget {
  const path = input.kind === "process" ? (MOCK_PROCS.find((p) => p.pids.includes(input.pid))?.path ?? "") : input.path;
  const low = path.toLowerCase();
  if (!path) throw ML("读不到这个进程的文件位置（可能已经退出，或者是系统进程）");
  if (low.startsWith("c:\\windows")) throw ML("这是 Windows 系统里的文件，不能强制卸载");
  const owner = MOCK_PROGRAMS.find((p) => p.installLocation && (low + "\\").startsWith(p.installLocation.toLowerCase() + "\\"));
  if (owner) return { dir: path, name: owner.name, publisher: null, version: null, exe: null, matched: { id: owner.id, name: owner.name }, running: [] };
  const dir = input.kind === "folder" ? path : path.slice(0, path.lastIndexOf("\\"));
  if (/^[a-z]:\\?(program files( \(x86\))?)?$/i.test(dir)) throw tt(`${dir} 是系统或公共文件夹，不能整个清理。请选程序自己的文件夹或 exe`, `${dir} is a system or shared folder and can't be cleaned as a whole. Choose the program's own folder or exe`);
  const running = MOCK_PROCS.filter((p) => p.path.toLowerCase().startsWith(dir.toLowerCase() + "\\"));
  return { dir, name: dir.endsWith("GonePlayer") ? "Gone Player" : dir.slice(dir.lastIndexOf("\\") + 1), publisher: dir.endsWith("GonePlayer") ? "Gone Software Ltd." : null, version: dir.endsWith("GonePlayer") ? "3.2.1" : null, exe: null, matched: null, running };
}

export const mockForced = {
  async pick(folder: boolean): Promise<string | null> {
    await wait(300);
    return folder ? String.raw`D:\Apps\GonePlayer` : String.raw`D:\Apps\GonePlayer\gone.exe`;
  },
  async processes(): Promise<ProcInfo[]> {
    await wait(500);
    return structuredClone(MOCK_PROCS);
  },
  async resolve(input: ForceInput): Promise<ForcedTarget> {
    await wait(400);
    return mockResolve(input);
  },
  async begin(input: ForceInput): Promise<BeginInfo> {
    await wait(600);
    const t = mockResolve(input);
    if (t.matched) throw tt(`这是「${t.matched.name}」的文件，请用它的正常卸载`, `These are "${t.matched.name}"'s files; use its normal uninstall`);
    mockForcedRunning = t.running;
    mockName = t.name;
    mockAppx = false;
    return { name: t.name, commandLine: null, force: true };
  },
  async running(): Promise<ProcInfo[]> {
    await wait(200);
    return structuredClone(mockForcedRunning);
  },
  async kill(): Promise<KillResult> {
    await wait(700);
    const r = { killed: mockForcedRunning.map((p) => `${p.path}（${p.pids.join(", ")}）`), failed: [] };
    mockForcedRunning = [];
    return r;
  },
};

// ───────────── winget ─────────────

let mockWingetAgreed = false;
const mockUpgrades = (): Upgradable[] => [
  { name: "7-Zip 24.08 (x64)", id: "7zip.7zip", version: "24.08", available: "25.01", source: "winget", programId: `${U}\\7-Zip` },
  { name: "Git", id: "Git.Git", version: "2.47.1", available: "2.56.1", source: "winget", programId: `${U}\\Git_is1` },
  { name: "Snipaste", id: "liule.Snipaste", version: "2.10.3", available: "2.10.8", source: "winget", programId: `${U}\\Snipaste` },
  { name: "Microsoft .NET Runtime - 8.0.10 (x64)", id: "Microsoft.DotNet.Runtime.8", version: "8.0.10", available: "8.0.34", source: "winget", programId: null },
  { name: "Microsoft Visual C++ v14 Redistributable (x64) - 14.40.33810", id: "Microsoft.VCRedist.2015+.x64", version: "14.40.33810.0", available: "14.42.34433.0", source: "winget", programId: null },
];
let mockUpgradeList = mockUpgrades();

export const mockWinget = {
  async info(): Promise<string | null> {
    await wait(200);
    return "v1.29.380";
  },
  async check(accept: boolean): Promise<Upgradable[]> {
    await wait(1200);
    if (!accept && !mockWingetAgreed) {
      throw {
        kind: "needAgreement",
        text: "The `msstore` source requires that you view the following agreements before using.\nTerms of Transaction: https://aka.ms/microsoft-store-terms-of-transaction\nThe source requires the current machine's 2-letter geographic region to be sent to the backend service to function properly (ex. \"US\").",
        links: ["https://aka.ms/microsoft-store-terms-of-transaction"],
      } satisfies WingetError;
    }
    mockWingetAgreed = true;
    return structuredClone(mockUpgradeList);
  },
  async upgrade(id: string, onLine: (l: string) => void): Promise<UpgradeResult> {
    const steps = ["Found " + id, "This application is licensed to you by its owner.", "Downloading https://example.invalid/setup.exe", "  ██████████          50%", "  ████████████████████  100%", "Successfully verified installer hash", "Starting package install..."];
    for (const s of steps) {
      onLine(s);
      await wait(450);
    }
    if (id === "liule.Snipaste") {
      onLine("Installer failed with exit code: 1603");
      return { code: -1978335226, codeHex: "0x8A150006", tail: ["Starting package install...", "Installer failed with exit code: 1603"] };
    }
    onLine("Successfully installed");
    mockUpgradeList = mockUpgradeList.filter((u) => u.id !== id);
    return { code: 0, codeHex: "0x00000000", tail: ["Successfully installed"] };
  },
  async export(format: "csv" | "winget", accept: boolean): Promise<ExportedList> {
    await wait(900);
    if (format === "winget" && !accept && !mockWingetAgreed) throw { kind: "needAgreement", text: "Terms of Transaction: https://aka.ms/microsoft-store-terms-of-transaction", links: ["https://aka.ms/microsoft-store-terms-of-transaction"] } satisfies WingetError;
    const dir = String.raw`C:\Users\me\Documents\UninstallPro`;
    return format === "csv"
      ? { path: tt(`${dir}\\程序列表-20261130-101500.csv`, `${dir}\\programs-20261130-101500.csv`), count: MOCK_PROGRAMS.length, extra: null, extraCount: 0, note: mockWingetAgreed ? null : ML("没有同意 winget 软件源协议，winget id 一栏留空") }
      : { path: tt(`${dir}\\程序列表-20261130-101500.winget.json`, `${dir}\\programs-20261130-101500.winget.json`), count: 6, extra: tt(`${dir}\\程序列表-20261130-101500-需要手动安装.txt`, `${dir}\\programs-20261130-101500-install-manually.txt`), extraCount: 3, note: null };
  },
};

// ---- 浏览器扩展 ----

const POL = String.raw`HKLM\SOFTWARE\Policies\Google\Chrome\ExtensionInstallForcelist`;
let mockExtensions: Extension[] = [
  { uid: "chrome|Default|cjpalhdlnbpafiamejdnhcphjbkeiagm", extId: "cjpalhdlnbpafiamejdnhcphjbkeiagm", browser: "chrome", profile: ML("我的资料"), profileDir: "Default",
    name: "uBlock Origin", version: "1.62.0", description: ML("一款高效的网络请求过滤工具"), enabled: true, installed: true, source: "store",
    permissions: ["storage", "tabs", "webRequest", "<all_urls>"], allSites: true, installDate: "2024-03-11", path: null, policies: [] },
  { uid: "chrome|Default|hgfedcbaponmlkjihgfedcbaponmlkji", extId: "hgfedcbaponmlkjihgfedcbaponmlkji", browser: "chrome", profile: ML("我的资料"), profileDir: "Default",
    name: ML("示例密码助手"), version: "3.2.0", description: null, enabled: false, installed: true, source: "store",
    permissions: ["storage", "contextMenus"], allSites: false, installDate: "2024-08-01", path: null, policies: [] },
  { uid: "chrome|Default|abcdefghijklmnopabcdefghijklmnop", extId: "abcdefghijklmnopabcdefghijklmnop", browser: "chrome", profile: ML("我的资料"), profileDir: "Default",
    name: ML("比价助手"), version: "3.2.1", description: ML("购物比价"), enabled: true, installed: true, source: "policy",
    permissions: ["tabs", "cookies", "<all_urls>"], allSites: true, installDate: "2025-06-02", path: null,
    policies: [{ browser: "chrome", extId: "abcdefghijklmnopabcdefghijklmnop", key: POL, value: "1", data: "abcdefghijklmnopabcdefghijklmnop;file:///C:/Program%20Files%20(x86)/WallBird/ext/update.xml" }] },
  { uid: "edge|policy|ppppoooonnnnmmmmllllkkkkjjjjiiii", extId: "ppppoooonnnnmmmmllllkkkkjjjjiiii", browser: "edge", profile: null, profileDir: null,
    name: null, version: null, description: null, enabled: false, installed: false, source: "policy", permissions: [], allSites: false, installDate: null, path: null,
    policies: [{ browser: "edge", extId: "ppppoooonnnnmmmmllllkkkkjjjjiiii", key: String.raw`HKCU\SOFTWARE\Policies\Microsoft\Edge\ExtensionInstallForcelist`, value: "1", data: "ppppoooonnnnmmmmllllkkkkjjjjiiii;https://edge.microsoft.com/extensionwebstorebase/v1/crx" }] },
  { uid: "edge|Default|odfafepnkmbhccpbejgmiehpchacaeak", extId: "odfafepnkmbhccpbejgmiehpchacaeak", browser: "edge", profile: ML("个人"), profileDir: "Default",
    name: ML("沉浸式翻译"), version: "1.15.2", description: null, enabled: true, installed: true, source: "store",
    permissions: ["storage", "contextMenus", "<all_urls>"], allSites: true, installDate: "2025-02-20", path: null, policies: [] },
  { uid: "edge|Default|kkkkjjjjiiiihhhhggggffffeeeedddd", extId: "kkkkjjjjiiiihhhhggggffffeeeedddd", browser: "edge", profile: ML("个人"), profileDir: "Default",
    name: "My Dev Tool", version: "0.1.0", description: null, enabled: true, installed: true, source: "local",
    permissions: ["activeTab"], allSites: false, installDate: "2025-10-08", path: String.raw`D:\code\my-ext`, policies: [] },
  { uid: "firefox|default-release|uBlock0@raymondhill.net", extId: "uBlock0@raymondhill.net", browser: "firefox", profile: "default-release", profileDir: "x.default-release",
    name: "uBlock Origin", version: "1.62.0", description: null, enabled: true, installed: true, source: "store",
    permissions: ["storage", "<all_urls>"], allSites: true, installDate: "2023-11-14", path: null, policies: [] },
];

export const mockExt = {
  async list(): Promise<Extension[]> {
    await wait(600);
    return structuredClone(mockExtensions);
  },
  async open(uid: string): Promise<void> {
    await wait(300);
    if (uid.startsWith("firefox")) throw ML("无法以普通权限启动：找不到 Firefox");
  },
  async removePolicy(key: string, value: string): Promise<Journal> {
    await wait(800);
    const e = mockExtensions.find((x) => x.policies.some((p) => p.key === key && p.value === value));
    if (!e) throw ML("这条策略已经不在了，请刷新列表");
    e.policies = e.policies.filter((p) => !(p.key === key && p.value === value));
    if (!e.installed) mockExtensions = mockExtensions.filter((x) => x !== e);
    const j: Journal = {
      id: String(Date.now()), program: ML("浏览器扩展策略"), publisher: null, version: null, created: Date.now(),
      ranUninstaller: false, restorePoint: null, restoredAt: null, source: "extensions",
      items: [{ kind: "regValue", target: key, value, name: tt(`扩展 ${e.extId}`, `Extension ${e.extId}`), bytes: null, status: "done", detail: null, backup: "0.reg", recycled: null, restored: null }],
    };
    mockJournals.unshift(j);
    return structuredClone(j);
  },
  async suspects(): Promise<SuspectInfo[]> {
    await wait(2500);
    return [
      { programId: `${U}\\FabrikamPhoto`, flagged: true, signer: "Fabrikam, Inc.",
        reasons: [{ kind: "known", why: ML("这个系列软件的安装包默认勾选捆绑其他软件，并有修改浏览器主页的记录") }] },
      { programId: `${U}\\WallBird`, flagged: true, signer: null,
        reasons: [
          { kind: "forcedExtension", browser: "Chrome", extId: "abcdefghijklmnopabcdefghijklmnop", file: String.raw`C:\Program Files (x86)\WallBird\ext\update.xml` },
          { kind: "installedAlongside", other: ML("Fabrikam 看图"), otherId: `${U}\\FabrikamPhoto` },
          { kind: "unsigned" },
        ] },
      { programId: `${U}\\Snipaste`, flagged: false, signer: null, reasons: [{ kind: "unsigned" }] },
      { programId: `${U}\\Foxit`, flagged: false, signer: "Foxit Software Incorporated", reasons: [] },
      { programId: `${U}\\7-Zip`, flagged: false, signer: "Igor Pavlov", reasons: [] },
    ];
  },
};

// ───────────── 安装追踪 ─────────────

const traceState = { early: false, cancel: false, saved: [] as TraceSummary[] };

export const mockTrace = {
  async pick(): Promise<string | null> {
    await wait(300);
    return String.raw`C:\Users\me\Downloads\PicView-Setup-3.2.exe`;
  },
  async begin(path: string): Promise<TraceBegin> {
    await wait(1800);
    return { installer: path, commandLine: `"${path}"` };
  },
  async run(_onLong: () => void): Promise<TraceRun> {
    traceState.early = false;
    traceState.cancel = false;
    for (let i = 0; i < 40; i++) {
      await wait(150);
      if (traceState.cancel) return { outcome: "cancelled", exitCode: null };
      if (traceState.early) return { outcome: "early", exitCode: null };
    }
    return { outcome: "exited", exitCode: 0 };
  },
  async early(): Promise<void> {
    traceState.early = true;
  },
  async cancel(): Promise<void> {
    traceState.cancel = true;
  },
  async finish(): Promise<TraceResult> {
    await wait(1500);
    const pv = p({ id: String.raw`${U}\PicView`, name: "PicView 3.2", category: "program", publisher: "PicView Ltd", version: "3.2",
      installLocation: String.raw`C:\Program Files\PicView`, regKey: String.raw`${U}\PicView` });
    const qb = p({ id: String.raw`${U}\QuickBar`, name: ML("QuickBar 搜索工具条"), category: "program", publisher: "QB Media",
      installLocation: String.raw`C:\Program Files (x86)\QuickBar`, regKey: String.raw`${U}\QuickBar` });
    const it = (id: number, kind: TraceItem["kind"], target: string, extra: Partial<TraceItem> = {}): TraceItem =>
      ({ id, kind, target, value: null, name: null, driver: false, owner: null, ...extra });
    return {
      programs: [pv, qb],
      suggested: pv.id,
      items: [
        it(0, "dir", String.raw`C:\Program Files\PicView`, { owner: pv.id }),
        it(1, "dir", String.raw`C:\Program Files (x86)\QuickBar`, { owner: qb.id }),
        it(2, "dir", String.raw`C:\ProgramData\PicView`),
        it(3, "dir", String.raw`C:\Users\me\AppData\Roaming\PicView`),
        it(4, "dir", String.raw`C:\ProgramData\Microsoft\Windows\Start Menu\Programs\PicView`),
        it(5, "file", String.raw`C:\Users\Public\Desktop\PicView.lnk`),
        it(6, "regKey", String.raw`HKLM\SOFTWARE\PicView`),
        it(7, "regKey", String.raw`HKCU\Software\PicView`),
        it(8, "regKey", String.raw`HKCU\Software\QuickBar`, { owner: qb.id }),
        it(9, "regKey", String.raw`HKCR\PicView.Image`),
        it(10, "regKey", String.raw`HKCR\CLSID\{4E1D0C6A-2B7F-4C59-9E1A-5D3F0B7A6C21}`),
        it(11, "service", String.raw`HKLM\SYSTEM\CurrentControlSet\Services\PicViewUpdate`, { name: "PicViewUpdate" }),
        it(12, "task", String.raw`\PicView\Update`, { name: String.raw`\PicView\Update` }),
        it(13, "regValue", String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, { value: "PicView Tray", name: "PicView Tray" }),
      ],
    };
  },
  async save(programId: string, unchecked: number[]): Promise<string> {
    await wait(400);
    traceState.saved.push({ programKey: programId, at: Date.now(), items: 14 - unchecked.length });
    return String(Date.now());
  },
  async list(): Promise<TraceSummary[]> {
    await wait(100);
    return [{ programKey: String.raw`HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Foxit`, at: Date.parse("2025-01-11T10:20:00"), items: 14 }, ...traceState.saved];
  },
};
