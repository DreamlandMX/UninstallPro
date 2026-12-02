// UninstallPro 自己的新版本：默认不联网。用户在设置里打开「启动时检查」或点「现在检查」才会访问 GitHub。
// 安装版可以下载并安装（签名校验通过才装）；单文件版没法替换正在运行的自己，只打开下载页。
import { appUpdateCheck, appUpdateInstall, openLink, onAppUpdateProgress, type AppUpdate } from "./api";

const AUTO = "app.autoCheck.v1";

function loadAuto(): boolean {
  try {
    return localStorage.getItem(AUTO) === "1";
  } catch {
    return false;
  }
}

export const appUpd = $state({
  auto: loadAuto(),
  checking: false,
  /** null：还没查；"latest"：已是最新 */
  result: null as AppUpdate | "latest" | null,
  error: null as string | null,
  installing: false,
  /** 已下载 / 总字节（总数可能未知） */
  done: 0,
  total: null as number | null,
});

export function setAppAuto(on: boolean) {
  appUpd.auto = on;
  try {
    if (on) localStorage.setItem(AUTO, "1");
    else localStorage.removeItem(AUTO);
  } catch {}
  if (on && appUpd.result === null) void checkApp();
}

export async function checkApp(): Promise<void> {
  if (appUpd.checking || appUpd.installing) return;
  appUpd.checking = true;
  appUpd.error = null;
  try {
    appUpd.result = (await appUpdateCheck()) ?? "latest";
  } catch (e) {
    appUpd.error = String(e);
  } finally {
    appUpd.checking = false;
  }
}

/** 安装版：下载、校验、运行安装包（之后程序会退出并由安装包重新打开）。单文件版：打开下载页。 */
export async function installApp(): Promise<void> {
  const u = appUpd.result;
  if (!u || u === "latest" || appUpd.installing) return;
  if (u.portable) {
    await openLink(u.page).catch((e) => (appUpd.error = String(e)));
    return;
  }
  appUpd.installing = true;
  appUpd.error = null;
  appUpd.done = 0;
  appUpd.total = null;
  const off = await onAppUpdateProgress((p) => {
    appUpd.done = p.done;
    appUpd.total = p.total;
  });
  try {
    await appUpdateInstall();
  } catch (e) {
    appUpd.error = String(e);
  } finally {
    off();
    appUpd.installing = false;
  }
}

export function hasAppUpdate(): boolean {
  return appUpd.result !== null && appUpd.result !== "latest";
}

// 启动时：打开了自动检查才查
if (appUpd.auto) void checkApp();
