import type { IconName } from "./Icon.svelte";

export type ViewId =
  | "programs" | "store" | "system"
  | "junk" | "leftovers" | "registry" | "space" | "startup" | "extensions" | "orphans"
  | "history" | "settings";

export interface NavItem {
  id: ViewId;
  label: string;
  icon: IconName;
  /** 这个页面在哪个开发阶段实现，用于占位提示 */
  stage: number;
}

export const NAV_MAIN: NavItem[] = [
  { id: "programs", label: "所有程序", icon: "grid", stage: 1 },
  { id: "store", label: "商店应用", icon: "store", stage: 1 },
  { id: "system", label: "系统组件", icon: "chip", stage: 1 },
];
export const NAV_TOOLS: NavItem[] = [
  { id: "junk", label: "垃圾清理", icon: "trash", stage: 7 },
  { id: "leftovers", label: "残留", icon: "sweep", stage: 3 },
  { id: "registry", label: "注册表", icon: "reg", stage: 4 },
  { id: "space", label: "空间", icon: "disk", stage: 5 },
  { id: "startup", label: "启动项与服务", icon: "power", stage: 6 },
  { id: "extensions", label: "浏览器扩展", icon: "puzzle", stage: 8 },
  { id: "orphans", label: "孤儿项", icon: "ghost", stage: 6 },
];
export const NAV_FOOT: NavItem[] = [
  { id: "history", label: "卸载历史", icon: "history", stage: 3 },
  { id: "settings", label: "设置", icon: "gear", stage: 0 },
];
export const ALL_NAV = [...NAV_MAIN, ...NAV_TOOLS, ...NAV_FOOT];
