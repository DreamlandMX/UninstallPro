import { t } from "./i18n.svelte";
// 显示用的格式化函数

export function formatSize(bytes: number | null | undefined): string {
  if (bytes == null || bytes <= 0) return "—";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = bytes;
  let i = 0;
  while (v >= 1000 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  const digits = v >= 100 || i === 0 ? 0 : 1;
  return `${v.toFixed(digits)} ${units[i]}`;
}

const DAY = 86_400_000;

function startOfDay(ms: number): number {
  const d = new Date(ms);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** 今天 / 昨天 / N 天前 / N 个月前 / N 年前 */
export function formatAgo(ms: number | null | undefined, now = Date.now()): string {
  if (ms == null) return "—";
  const days = Math.round((startOfDay(now) - startOfDay(ms)) / DAY);
  if (days <= 0) return t("今天", "Today");
  if (days === 1) return t("昨天", "Yesterday");
  if (days < 60) return t(`${days} 天前`, `${days} days ago`);
  if (days < 365) {
    const m = Math.floor(days / 30);
    return t(`${m} 个月前`, m === 1 ? "1 month ago" : `${m} months ago`);
  }
  const y = Math.floor(days / 365);
  return t(`${y} 年前`, y === 1 ? "1 year ago" : `${y} years ago`);
}

export function daysSince(ms: number, now = Date.now()): number {
  return Math.floor((now - ms) / DAY);
}

/** 名称首字母，图标缺失时显示 */
export function initials(name: string): string {
  const s = name.replace(/^(microsoft|adobe|the)\s+/i, "").trim();
  const first = [...s][0] ?? "?";
  if (/[一-鿿]/.test(first)) return first;
  const words = s.split(/[\s\-_.]+/).filter((w) => /^[a-z0-9]/i.test(w));
  if (words.length >= 2 && /^[a-z]/i.test(words[1])) return (words[0][0] + words[1][0]).toUpperCase();
  return first.toUpperCase();
}
