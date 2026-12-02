import { getCurrentWindow } from "@tauri-apps/api/window";

export type ThemeChoice = "system" | "light" | "dark";

function load(): ThemeChoice {
  try {
    const t = localStorage.getItem("theme");
    if (t === "light" || t === "dark") return t;
  } catch {}
  return "system";
}

export const theme = $state({ choice: load() });

/** 切换主题：网页颜色 + 原生标题栏颜色一起变。 */
export function setTheme(choice: ThemeChoice) {
  theme.choice = choice;
  const root = document.documentElement;
  if (choice === "system") delete root.dataset.theme;
  else root.dataset.theme = choice;
  try {
    if (choice === "system") localStorage.removeItem("theme");
    else localStorage.setItem("theme", choice);
  } catch {}
  // 标题栏是系统画的，需要单独通知；不在 Tauri 里运行时（浏览器预览）忽略
  try {
    getCurrentWindow()
      .setTheme(choice === "system" ? null : choice)
      .catch(() => {});
  } catch {}
}
