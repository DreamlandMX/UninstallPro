// 「启动项与服务」页的状态：切换页面后保留列表
import { listAutoruns, setAutorunEnabled, type Autorun } from "./api";

export const autoruns = $state({
  items: [] as Autorun[],
  loaded: false,
  loading: false,
  /** 正在切换的项 */
  busy: [] as string[],
  /** 本次运行里改过的服务：重启后才生效 */
  changedServices: [] as string[],
  /** 切换失败：id → 原因 */
  errors: {} as Record<string, string>,
  error: null as string | null,
});

export async function load() {
  if (autoruns.loading) return;
  autoruns.loading = true;
  autoruns.error = null;
  try {
    autoruns.items = await listAutoruns();
    autoruns.loaded = true;
    autoruns.errors = {};
  } catch (e) {
    autoruns.error = String(e);
  } finally {
    autoruns.loading = false;
  }
}

export async function toggle(a: Autorun) {
  if (a.locked || autoruns.busy.includes(a.id)) return;
  autoruns.busy = [...autoruns.busy, a.id];
  const { [a.id]: _, ...rest } = autoruns.errors;
  autoruns.errors = rest;
  try {
    const updated = await setAutorunEnabled(a.id, !a.enabled);
    autoruns.items = autoruns.items.map((x) => (x.id === a.id ? updated : x));
    if (a.kind === "service" && !autoruns.changedServices.includes(a.id)) {
      autoruns.changedServices = [...autoruns.changedServices, a.id];
    }
  } catch (e) {
    autoruns.errors = { ...autoruns.errors, [a.id]: String(e) };
  } finally {
    autoruns.busy = autoruns.busy.filter((x) => x !== a.id);
  }
}
