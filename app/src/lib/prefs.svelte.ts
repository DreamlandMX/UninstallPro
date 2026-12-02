// 用户的偏好：删除方式（各清理页共用），记在 localStorage。
// 默认永久删除：卸载工具的本分就是把东西清掉，而不是挪进回收站让用户再清一遍。
// 键名换成 v2，以前存过「回收站」的也回到新的默认。
import type { DeleteMode } from "./api";

const KEY = "deleteMode.v2";

function load(): DeleteMode {
  try {
    if (localStorage.getItem(KEY) === "recycle") return "recycle";
  } catch {}
  return "permanent";
}

export const prefs = $state({ deleteMode: load() });

export function setDeleteMode(m: DeleteMode) {
  prefs.deleteMode = m;
  try {
    localStorage.setItem(KEY, m);
  } catch {}
}
