<script lang="ts">
  import { onMount } from "svelte";
  import { regPreview, type Finding, type FindingGroup, type RegPreview } from "./api";
  import { ui } from "./flow.svelte";
  import { clean, exportSelected, reg, scan } from "./regscan.svelte";
  import Rec from "./Rec.svelte";

  type Filter = "all" | "left" | "broken";
  const GROUPS: { id: FindingGroup; title: string; filter: Filter; rec: "ok" | "mid"; note: string }[] = [
    {
      id: "orphan", title: "已卸载软件留下的键", filter: "left", rec: "ok",
      note: "软件卸载后在注册表里留下的设置，比如窗口位置、最近打开的文件、授权信息。软件已经不在了，这些设置没有程序会再读，删掉不影响任何还在用的程序。只有打算以后重装、又想保留原来设置时才需要留着。",
    },
    {
      id: "uninstall", title: "卸载列表里的失效项", filter: "broken", rec: "ok",
      note: "「设置 → 应用」列表里的条目，但对应的程序文件已经被删掉了，点卸载只会报错。删掉后列表里就不再显示这一条，不会删任何文件。",
    },
    {
      id: "brokenRef", title: "指向不存在文件的项", filter: "broken", rec: "ok",
      note: "这些设置指向的程序或文件已经不存在了：点了没反应的右键菜单、打不开的文件关联、开机时找不到的自启项等。删掉只是去掉这条失效的引用。",
    },
  ];
  // 右侧小标签的白话解释
  const TAG_HELP: Record<string, string> = {
    键: "一整个注册表键（文件夹），连同里面的所有设置",
    值: "注册表键里的一条设置",
    卸载项: "「设置 → 应用」列表里的一条",
    关联: "某种文件用哪个程序打开",
    自启: "开机自动运行",
    右键: "资源管理器右键菜单里的一项",
    路径: "让系统能直接按名字找到某个程序（「运行」框里输入名字就能启动）",
    COM: "供其他程序调用的组件登记",
  };
  function tagsIn(items: Finding[]): string {
    const seen = [...new Set(items.map((f) => f.tag))].filter((t) => TAG_HELP[t]);
    return seen.map((t) => `「${t}」${TAG_HELP[t]}`).join("；");
  }
  /** 默认没勾选的行单独提示：要么所属程序还在，要么在 Windows 目录下 */
  function rowRec(f: Finding): "mid" | "no" | null {
    if (f.blocked || f.checked) return null;
    return f.confidence === "low" ? "no" : "mid";
  }

  let filter = $state<Filter>("all");
  let now = $state(Date.now());
  /** 展开的行：id → 预览（null = 读取中） */
  let open = $state<Record<number, RegPreview | string | null>>({});

  onMount(() => {
    if (reg.scannedAt === null && !reg.scanning) void scan();
    const t = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(t);
  });

  const leftCount = $derived(reg.findings.filter((f) => f.group === "orphan").length);
  const brokenCount = $derived(reg.findings.length - leftCount);
  const visible = $derived(
    reg.findings.filter((f) => filter === "all" || GROUPS.find((g) => g.id === f.group)!.filter === filter),
  );
  const groups = $derived(
    GROUPS.map((g) => ({ ...g, items: visible.filter((f) => f.group === g.id) })).filter((g) => g.items.length > 0),
  );
  const sel = $derived(new Set(reg.selected));
  /** 只对当前看得到的已选项操作，免得删掉筛选藏起来的东西 */
  const selIds = $derived(visible.filter((f) => sel.has(f.id)).map((f) => f.id));
  const busy = $derived(reg.scanning || reg.cleaning);

  function ago(t: number): string {
    const m = Math.floor((now - t) / 60_000);
    if (m < 1) return "刚刚";
    if (m < 60) return `${m} 分钟前`;
    return `${Math.floor(m / 60)} 小时前`;
  }

  function label(f: Finding): string {
    return f.kind === "regValue" ? `${f.target}\\${f.value ?? ""}` : f.target;
  }

  function toggle(f: Finding) {
    if (f.blocked || busy) return;
    reg.selected = sel.has(f.id) ? reg.selected.filter((x) => x !== f.id) : [...reg.selected, f.id];
  }
  function groupState(items: Finding[]): "on" | "mix" | "off" {
    const ok = items.filter((f) => !f.blocked);
    const n = ok.filter((f) => sel.has(f.id)).length;
    return n === 0 ? "off" : n === ok.length ? "on" : "mix";
  }
  function toggleGroup(items: Finding[]) {
    if (busy) return;
    const ids = items.filter((f) => !f.blocked).map((f) => f.id);
    if (groupState(items) === "on") reg.selected = reg.selected.filter((x) => !ids.includes(x));
    else reg.selected = [...new Set([...reg.selected, ...ids])];
  }

  async function expand(f: Finding) {
    if (f.id in open) {
      const { [f.id]: _, ...rest } = open;
      open = rest;
      return;
    }
    open = { ...open, [f.id]: null };
    try {
      const p = await regPreview(f.target, f.kind === "regValue" ? f.value : null);
      if (f.id in open) open = { ...open, [f.id]: p };
    } catch (e) {
      if (f.id in open) open = { ...open, [f.id]: String(e) };
    }
  }

  async function rescan() {
    open = {};
    await scan();
  }
  async function doClean() {
    open = {};
    await clean(selIds);
  }

  const report = $derived.by(() => {
    const items = reg.journal?.items ?? [];
    return { done: items.filter((e) => e.status === "done"), problems: items.filter((e) => e.status !== "done") };
  });
</script>

<section class="main">
  <header class="head">
    <h1>注册表{#if reg.scannedAt !== null && !reg.journal}<span class="cnt">{reg.findings.length} 项无效</span>{/if}</h1>
    <span class="sp"></span>
    {#if !reg.journal}
      <button class="btn" disabled={busy} onclick={rescan}>{reg.scanning ? "正在扫描…" : "重新扫描"}</button>
    {/if}
  </header>

  {#if reg.journal}
    <div class="body">
      <div class="summary">
        <h2>已删除 {report.done.length} 项</h2>
        <p>删除前已备份为 .reg。可以在「卸载历史」里的「注册表清理」一键还原。</p>
      </div>
      {#if report.problems.length > 0}
        <div class="group">
          <div class="gh">没有删除的项<span class="r">{report.problems.length} 项</span></div>
          {#each report.problems as e}
            <div class="row">
              <span class="st">{e.status === "failed" ? "失败" : "跳过"}</span>
              <span class="mono">{e.value ? `${e.target}\\${e.value}` : e.target}</span>
              <span class="why wide">{e.detail ?? ""}</span>
            </div>
          {/each}
        </div>
      {/if}
    </div>
    <div class="bottom">
      <span class="sp"></span>
      <button class="btn" onclick={() => (ui.view = "history")}>查看卸载历史</button>
      <button class="btn p" onclick={rescan}>完成</button>
    </div>
  {:else}
    <div class="filters">
      <button class:on={filter === "all"} onclick={() => (filter = "all")}>全部</button>
      <button class:on={filter === "left"} onclick={() => (filter = "left")}>已卸载软件留下的 {leftCount}</button>
      <button class:on={filter === "broken"} onclick={() => (filter = "broken")}>失效的引用 {brokenCount}</button>
      {#if reg.scannedAt !== null}<span class="meta">上次扫描 {ago(reg.scannedAt)}</span>{/if}
    </div>

    <div class="body">
      {#if reg.scanning && reg.scannedAt === null}
        <div class="state"><p class="dim">正在扫描注册表…</p></div>
      {:else if reg.error && reg.scannedAt === null}
        <div class="state">
          <h2>扫描失败</h2>
          <p class="err">{reg.error}</p>
          <div class="acts"><button class="btn p" onclick={rescan}>重试</button></div>
        </div>
      {:else if reg.findings.length === 0}
        <div class="state">
          <h2>没有发现无效的注册表项</h2>
          <p class="dim">没有找到已卸载软件留下的键，也没有指向不存在文件的项。</p>
        </div>
      {:else}
        <div class="summary">
          <p>
            注册表是 Windows 和各个软件存放设置的地方。这里只列出能确定已经没用的项：所属程序已经卸载，或者指向的文件已经不存在。
            它们不占多少空间，清掉主要是让右键菜单、「打开方式」和应用列表不再出现失效的条目。
            默认勾选的都可以放心删；标了「看情况」「不建议」的默认不勾。删除前自动导出 .reg 备份，可以在「卸载历史」里还原。
          </p>
          {#if reg.error}<p class="err">{reg.error}</p>{/if}
        </div>
        {#each groups as g (g.id)}
          {@const st = groupState(g.items)}
          <div class="group">
            <div class="gh">
              <button class="cb" class:on={st === "on"} class:mix={st === "mix"} disabled={busy} aria-label="全选 {g.title}" onclick={() => toggleGroup(g.items)}></button>
              {g.title}
              <Rec level={g.rec} />
              <span class="r">{g.items.length} 项</span>
            </div>
            <div class="gnote">
              {g.note}
              {#if tagsIn(g.items)}<br /><span class="faint">右侧标签：{tagsIn(g.items)}。</span>{/if}
            </div>
            {#each g.items as f (f.id)}
              {@const pv = open[f.id]}
              <div class="row" class:blocked={!!f.blocked} class:opened={f.id in open}>
                <button class="cb" class:on={sel.has(f.id)} disabled={!!f.blocked || busy} aria-label="选择" onclick={() => toggle(f)}></button>
                <button class="line" title={label(f)} onclick={() => expand(f)}>
                  <span class="tw">{f.id in open ? "⌄" : "›"}</span>
                  <span class="mono">{label(f)}</span>
                </button>
                {#if rowRec(f)}<Rec level={rowRec(f)!} />{/if}
                <span class="why" title={f.blocked ?? f.reason}>{f.blocked ?? f.reason}</span>
                <span class="r dim num">{f.values != null ? `${f.values} 值` : f.tag}</span>
              </div>
              {#if f.id in open}
                <div class="detail">
                  {#if f.detail}
                    <div class="dl">不存在的路径</div>
                    {#each f.detail.split("\n") as p}<div class="mono path">{p}</div>{/each}
                  {/if}
                  {#if pv === null}
                    <div class="dl">读取中…</div>
                  {:else if typeof pv === "string"}
                    <div class="dl">读不到这个键：{pv}</div>
                  {:else if pv}
                    <div class="dl">
                      {f.kind === "regValue" ? "值" : `${pv.total} 个值${pv.subkeys > 0 ? `，${pv.subkeys} 个子键` : ""}`}
                    </div>
                    {#each pv.values as [n, v]}
                      <div class="kv"><span class="mono k">{n}</span><span class="mono v">{v}</span></div>
                    {/each}
                    {#if pv.total > pv.values.length}<div class="dl">…还有 {pv.total - pv.values.length} 个值</div>{/if}
                  {/if}
                </div>
              {/if}
            {/each}
          </div>
        {/each}
      {/if}
    </div>

    {#if reg.findings.length > 0}
      <div class="bottom">
        {#if reg.exported}
          <span class="dim ell" title={reg.exported}>{reg.exported}</span>
        {:else}
          <span class="dim">已选 {selIds.length} 项 · 删除前自动备份为 .reg</span>
        {/if}
        <span class="sp"></span>
        <button class="btn" disabled={busy || reg.exporting || selIds.length === 0} onclick={() => exportSelected(selIds)}>
          {reg.exporting ? "正在导出…" : "导出备份"}
        </button>
        <button class="btn p" disabled={busy || selIds.length === 0} onclick={doClean}>
          {reg.cleaning ? "正在清理…" : "清理所选"}
        </button>
      </div>
    {/if}
  {/if}
</section>

<style>
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--white); }
  .head { height: 56px; display: flex; align-items: center; gap: 10px; padding: 0 20px; border-bottom: 1px solid var(--line); flex-shrink: 0; }
  .head h1 { font-size: 15px; font-weight: 600; }
  .cnt { color: var(--faint); font-weight: 400; margin-left: 8px; font-variant-numeric: tabular-nums; }
  .sp { flex: 1; }

  .filters {
    display: flex; gap: 18px; padding: 0 20px; height: 38px; align-items: center; flex-shrink: 0;
    border-bottom: 1px solid var(--line); font-size: 12.5px; color: var(--dim);
  }
  .filters button {
    height: 38px; display: flex; align-items: center; border: 0; background: none; cursor: pointer; white-space: nowrap;
    color: var(--dim); border-bottom: 2px solid transparent; padding: 0; font-size: 12.5px; flex-shrink: 0;
  }
  .filters button:hover { color: var(--text); }
  .filters button.on { color: var(--text); border-color: var(--text); }
  .meta { margin-left: auto; color: var(--faint); white-space: nowrap; }

  .body { flex: 1; overflow: auto; padding-bottom: 20px; }
  .state { padding: 28px 20px; max-width: 620px; }
  .state h2 { font-size: 15px; font-weight: 600; margin-bottom: 6px; }
  .state p { font-size: 12.5px; margin-top: 4px; line-height: 1.6; }
  .acts { display: flex; gap: 8px; margin-top: 18px; }
  .err { color: var(--red); font-size: 12.5px; }

  .summary { padding: 18px 20px 6px; }
  .summary h2 { font-size: 15px; font-weight: 600; }
  .summary p { color: var(--dim); font-size: 12.5px; margin-top: 2px; }
  .summary .err { margin-top: 6px; }
  .group { padding: 0 20px; }
  .gh { display: flex; align-items: center; gap: 10px; height: 40px; margin-top: 10px; font-weight: 600; font-size: 12.5px; border-bottom: 1px solid var(--line); }
  .gh .r { margin-left: auto; font-weight: 400; color: var(--dim); }
  .gnote { color: var(--dim); font-size: 12px; line-height: 1.6; padding: 8px 0 4px 25px; }
  .row { display: flex; align-items: center; gap: 12px; height: 38px; border-bottom: 1px solid var(--line2); font-size: 12.5px; }
  .row.opened { border-bottom-color: transparent; }
  .line { flex: 1; min-width: 0; display: flex; align-items: center; gap: 8px; height: 100%; padding: 0; border: 0; background: none; cursor: pointer; text-align: left; font: inherit; color: inherit; }
  .tw { width: 10px; color: var(--faint); font-size: 14px; line-height: 1; flex-shrink: 0; }
  .row .mono { flex: 1; min-width: 0; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row.blocked .mono { color: var(--faint); }
  .row .why { width: 240px; flex-shrink: 0; color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row .why.wide { width: 260px; }
  .row .r { width: 56px; flex-shrink: 0; text-align: right; }
  .st { width: 70px; color: var(--dim); flex-shrink: 0; }

  .detail { padding: 2px 0 12px 49px; border-bottom: 1px solid var(--line2); font-size: 12px; }
  .dl { color: var(--faint); margin-top: 6px; }
  .path { color: var(--dim); word-break: break-all; user-select: text; }
  .kv { display: flex; gap: 16px; line-height: 1.7; user-select: text; }
  .kv .k { width: 200px; flex-shrink: 0; color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .kv .v { flex: 1; min-width: 0; color: var(--text); word-break: break-all; }

  .cb { width: 15px; height: 15px; padding: 0; border: 1px solid var(--cbline); border-radius: 3px; background: var(--white); flex-shrink: 0; display: grid; place-items: center; cursor: pointer; }
  .cb:disabled { opacity: .4; cursor: default; }
  .cb.on, .cb.mix { background: var(--accent); border-color: var(--accent); }
  .cb.on::after { content: ""; width: 7px; height: 4px; border: 1.6px solid #fff; border-top: 0; border-right: 0; transform: rotate(-45deg) translate(1px, -1px); }
  .cb.mix::after { content: ""; width: 7px; height: 1.6px; background: #fff; }

  .bottom { display: flex; align-items: center; gap: 10px; padding: 12px 20px; border-top: 1px solid var(--line); background: var(--white); font-size: 12.5px; flex-shrink: 0; }
  .ell { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
