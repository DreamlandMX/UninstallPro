import type { IconName } from "./Icon.svelte";
import { t } from "./i18n.svelte";

export type ViewId =
  | "programs" | "store" | "system"
  | "junk" | "leftovers" | "registry" | "space" | "startup" | "extensions" | "orphans"
  | "history" | "settings";

export interface NavItem {
  id: ViewId;
  label: string;
  /** 英文名称 */
  en: string;
  icon: IconName;
  /** 这个页面在哪个开发阶段实现，用于占位提示 */
  stage: number;
}

export const NAV_MAIN: NavItem[] = [
  { id: "programs", label: "所有程序", en: "All programs", icon: "grid", stage: 1 },
  { id: "store", label: "商店应用", en: "Store apps", icon: "store", stage: 1 },
  { id: "system", label: "系统组件", en: "System components", icon: "chip", stage: 1 },
];
export const NAV_TOOLS: NavItem[] = [
  { id: "junk", label: "垃圾清理", en: "Junk cleanup", icon: "trash", stage: 7 },
  { id: "leftovers", label: "残留", en: "Leftovers", icon: "sweep", stage: 3 },
  { id: "registry", label: "注册表", en: "Registry", icon: "reg", stage: 4 },
  { id: "space", label: "空间", en: "Space", icon: "disk", stage: 5 },
  { id: "startup", label: "启动项与服务", en: "Startup & services", icon: "power", stage: 6 },
  { id: "extensions", label: "浏览器扩展", en: "Browser extensions", icon: "puzzle", stage: 8 },
  { id: "orphans", label: "孤儿项", en: "Orphans", icon: "ghost", stage: 6 },
];
export const NAV_FOOT: NavItem[] = [
  { id: "history", label: "卸载历史", en: "History", icon: "history", stage: 3 },
  { id: "settings", label: "设置", en: "Settings", icon: "gear", stage: 0 },
];
export const ALL_NAV = [...NAV_MAIN, ...NAV_TOOLS, ...NAV_FOOT];

/** 页面名称（按当前语言） */
export function navLabel(id: ViewId): string {
  const n = ALL_NAV.find((x) => x.id === id)!;
  return t(n.label, n.en);
}
