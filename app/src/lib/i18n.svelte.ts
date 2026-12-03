// 界面语言：跟随系统 / 中文 / English。选择记在 localStorage，并告诉后端（后端生成的说明文字也跟着变）。
// 用法：t("中文", "English")。在模板和 $derived 里调用会随语言切换自动刷新。
import { invoke } from "@tauri-apps/api/core";

export type LangChoice = "system" | "zh" | "en";
export type Lang = "zh" | "en";

const KEY = "lang";

function loadChoice(): LangChoice {
  try {
    const v = localStorage.getItem(KEY);
    if (v === "zh" || v === "en") return v;
  } catch {}
  return "system";
}

/** 系统界面语言是中文就用中文，否则用英文 */
function systemLang(): Lang {
  const list = typeof navigator === "undefined" ? [] : [navigator.language, ...(navigator.languages ?? [])];
  return list.some((l) => /^zh\b/i.test(l ?? "")) ? "zh" : "en";
}

function resolve(c: LangChoice): Lang {
  return c === "system" ? systemLang() : c;
}

const initial = loadChoice();
export const i18n = $state<{ choice: LangChoice; lang: Lang }>({ choice: initial, lang: resolve(initial) });

/** 当前是英文界面 */
export function isEn(): boolean {
  return i18n.lang === "en";
}

/** 按当前语言挑一个 */
export function t(zh: string, en: string): string {
  return i18n.lang === "en" ? en : zh;
}

/** 英文复数：n 为 1 时用单数 */
export function plural(n: number, one: string, many: string): string {
  return n === 1 ? one : many;
}

/** 把当前语言告诉后端；不在 Tauri 里（浏览器预览）时忽略 */
export function syncLang(): Promise<void> {
  document.documentElement.lang = i18n.lang === "en" ? "en" : "zh-CN";
  return invoke<void>("set_language", { lang: i18n.lang }).catch(() => {});
}

export function setLang(choice: LangChoice) {
  i18n.choice = choice;
  i18n.lang = resolve(choice);
  try {
    if (choice === "system") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, choice);
  } catch {}
  void syncLang();
}
