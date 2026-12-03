// 把一个程序的占用拆成详情里那四段：安装目录 / 缓存 / 数据 / 共享
import type { Footprint, LinkItem, LinkKind, Part, PartKind } from "./api";
import { t } from "./i18n.svelte";

export interface Breakdown {
  install: number;
  cache: number;
  data: number;
  shared: number;
}

export function breakdown(f: Footprint): Breakdown {
  const b: Breakdown = { install: 0, cache: 0, data: 0, shared: 0 };
  for (const p of f.parts) {
    if (p.shared) b.shared += p.bytes;
    else if (p.kind === "install") b.install += p.bytes - p.cacheBytes;
    else b.data += p.bytes - p.cacheBytes;
    if (!p.shared) b.cache += p.cacheBytes;
  }
  return b;
}

const PART_LABEL: Record<PartKind, string> = {
  install: "安装目录",
  roaming: "AppData\\Roaming",
  local: "AppData\\Local",
  localLow: "AppData\\LocalLow",
  programData: "ProgramData",
  package: "应用数据（Packages）",
};

export function partLabel(p: Part): string {
  if (p.kind === "install") return t("安装目录", "Install folder");
  if (p.kind === "package") return t("应用数据（Packages）", "App data (Packages)");
  return PART_LABEL[p.kind];
}

/** 详情里关联项的分组顺序和名称；驱动并入服务，App Paths 单列 */
const LINK_GROUPS: { label: string; en: string; kinds: LinkKind[] }[] = [
  { label: "服务", en: "Services", kinds: ["service", "driver"] },
  { label: "计划任务", en: "Scheduled tasks", kinds: ["task"] },
  { label: "开机自启", en: "Startup", kinds: ["startup"] },
  { label: "右键菜单", en: "Context menu", kinds: ["contextMenu"] },
  { label: "文件关联", en: "File associations", kinds: ["fileAssoc"] },
  { label: "程序路径", en: "App paths", kinds: ["appPath"] },
];

export function groupLinks(items: LinkItem[]) {
  return LINK_GROUPS.map((g) => ({ label: t(g.label, g.en), kinds: g.kinds, items: items.filter((i) => g.kinds.includes(i.kind)) }));
}
