// 一个程序的主操作（卸载 / 强制删除），右侧详情和右键菜单共用同一套规则
import type { Program } from "./api";
import { t } from "./i18n.svelte";

export interface MainAction {
  label: string;
  /** true：不运行卸载程序，直接扫描残留 */
  force: boolean;
  disabled: boolean;
  title: string;
}

/** busyOther：已经有别的程序在卸载 */
export function mainAction(p: Program, busyOther: boolean): MainAction {
  if (p.isSelf)
    return { label: t("卸载", "Uninstall"), force: false, disabled: true, title: t("这是正在运行的 UninstallPro 自己，请关闭它后在「设置 → 应用」里卸载", "This is UninstallPro itself. Close it, then uninstall it from Settings → Apps") };
  if (p.kind === "appx" && p.category === "system")
    return { label: t("卸载", "Uninstall"), force: false, disabled: true, title: t("Windows 自带的应用，不能卸载", "Built into Windows; can't be uninstalled") };
  const busy = busyOther ? t("已经有一个卸载在进行", "Another uninstall is in progress") : "";
  if (p.kind === "appx") return { label: t("卸载", "Uninstall"), force: false, disabled: busyOther, title: busy || t("为当前用户移除这个应用包", "Remove this app package for the current user") };
  // MSI 没写命令时用产品代码卸载
  if (p.uninstallCmd || p.kind === "msi") return { label: t("卸载", "Uninstall"), force: false, disabled: busyOther, title: busy };
  return { label: t("强制删除", "Force remove"), force: true, disabled: busyOther, title: busy || t("没有找到它的卸载程序：直接扫描并清理它留下的东西", "No uninstaller found: scan for and clean up what it left behind") };
}
