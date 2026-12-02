<script lang="ts">
  import AppIcon from "./AppIcon.svelte";
  import { getDetails, revealInFolder, type Details, type Footprint, type Program, type SuspectReason } from "./api";
  import { store } from "./inventory.svelte";
  import { formatAgo, formatSize } from "./format";
  import { breakdown, groupLinks, partLabel } from "./footprint";
  import { flow, start } from "./flow.svelte";
  import { batchActive } from "./batch.svelte";
  import { mainAction } from "./actions";
  import { traceFor } from "./trace.svelte";
  import { upd, upgradeFor, outcomeFor, upgrade } from "./updates.svelte";

  let {
    p,
    icon,
    lastUsed,
    footprint,
    scanning,
  }: { p: Program; icon?: string; lastUsed?: number; footprint?: Footprint; scanning: boolean } = $props();

  const KIND = { win32: "Win32 程序", msi: "Windows Installer (MSI)", appx: "商店应用 (MSIX)" };
  const sub = $derived(
    [p.publisher, p.version, p.arch === "x86" ? "32 位" : p.arch === "x64" ? "64 位" : null].filter(Boolean).join(" · "),
  );
  let revealError = $state(false);

  async function reveal(path: string | null) {
    if (!path) return;
    revealError = false;
    try {
      await revealInFolder(path);
    } catch {
      revealError = true;
    }
  }

  // 父组件按 id 重建本组件，所以只在创建时读一次
  let details = $state<Details | null>(null);
  let detailsError = $state<string | null>(null);
  $effect(() => {
    getDetails(p.id)
      .then((d) => (details = d))
      .catch((e) => (detailsError = String(e)));
  });

  const bd = $derived(footprint ? breakdown(footprint) : null);
  const busyOther = $derived((flow.phase !== "idle" && flow.programId !== p.id) || batchActive());
  const act = $derived(mainAction(p, busyOther));
  const segs = $derived(
    bd
      ? [
          { label: "安装目录", v: bd.install, c: "var(--b1)" },
          { label: "缓存（可清理）", v: bd.cache, c: "var(--b2)" },
          { label: "数据与设置", v: bd.data, c: "var(--b3)" },
          { label: "与其他程序共用", v: bd.shared, c: "var(--b4)" },
        ]
      : [],
  );
  const groups = $derived(details ? groupLinks(details.links) : []);
  const regValues = $derived(details?.registry.reduce((s, r) => s + r.values, 0) ?? 0);
  const REG_PREVIEW = 4;
  let openGroup = $state<string | null>(null);
  let showAllReg = $state(false);
  let showFolders = $state(false);

  const sus = $derived(store.suspects[p.id]);
  const traceRec = $derived(traceFor(p));
  function fmtDay(ms: number): string {
    const d = new Date(ms);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }
  const strong = $derived(sus?.reasons.filter((r) => r.kind === "known" || r.kind === "forcedExtension" || r.kind === "installedAlongside") ?? []);
  const info = $derived(sus?.reasons.filter((r) => !(strong as SuspectReason[]).includes(r)) ?? []);
  function reasonText(r: SuspectReason): string {
    switch (r.kind) {
      case "known": return r.why;
      case "forcedExtension": return `用浏览器策略给 ${r.browser} 强制安装了扩展，用户无法自己移除`;
      case "installedAlongside": return `和名单里的「${r.other}」在同一时间装上，常见于捆绑安装`;
      case "addsExtension": return `往 ${r.browser} 里登记了一个扩展（正常软件也会这样做，比如密码管理器）`;
      case "unsigned": return "主程序和卸载程序都没有数字签名";
      case "invalidSignature": return "数字签名验证不通过（证书过期、不受信任或文件被改过）";
      case "signerMismatch": return `签名者「${r.signer}」与登记的出版商「${r.publisher}」不同`;
    }
  }
  function reasonFile(r: SuspectReason): string | null {
    return r.kind === "forcedExtension" || r.kind === "addsExtension" || r.kind === "invalidSignature" ? r.file : null;
  }
  const sigText = $derived(
    sus?.signer ?? (sus?.reasons.some((r) => r.kind === "unsigned") ? "没有" : store.suspectsLoaded ? "—" : "查询中…"),
  );

  const up = $derived(upd.checked ? upgradeFor(p.id) : null);
  const outcome = $derived(outcomeFor(p.id));
  const updating = $derived(!!up && upd.running === up.id);
  const upDisabled = $derived(!!upd.running || busyOther || flow.phase !== "idle");
  const upTitle = $derived(
    upd.running && !updating ? "已经有一个更新在进行" : upDisabled ? "卸载进行中，完成后再更新" : "用 winget 静默更新，过程中可能会关闭这个程序",
  );
</script>

<aside class="drawer">
  <div class="dw-h">
    <AppIcon name={p.name} src={icon} size={36} />
    <h2>{p.name}</h2>
    {#if sub}<div class="sub">{sub}</div>{/if}
  </div>

  {#if up || outcome}
    <div class="dw-s upd">
      <h3><span>更新</span>{#if up}<span class="mono">{up.id}</span>{/if}</h3>
      {#if updating}
        <div class="busy">正在更新到 {up?.available}…</div>
        {#each upd.lines as l, i (i)}<div class="line mono">{l}</div>{/each}
      {:else if outcome?.ok}
        <div class="ok">已更新到 {outcome.to}</div>
      {:else if up}
        <div class="kv"><span>当前版本</span><span>{up.version}</span></div>
        <div class="kv"><span>新版本</span><span class="new">{up.available}</span></div>
        {#if outcome && !outcome.ok}
          <div class="err">更新失败{outcome.code ? `（${outcome.code}）` : ""}</div>
          {#each outcome.tail as l, i (i)}<div class="line mono">{l}</div>{/each}
        {/if}
        {#if p.scope === "user"}<div class="note">这个程序是按用户安装的。更新以管理员身份运行；如果管理员不是你当前登录的账号，新版本可能装到管理员账号下。</div>{/if}
      {/if}
    </div>
  {/if}

  {#if sus?.flagged}
    <div class="dw-s watch">
      <h3><span>值得留意</span></h3>
      {#each strong as r, i (i)}
        <div class="why">{reasonText(r)}</div>
        {#if reasonFile(r)}<div class="mono sel faint-m">{reasonFile(r)}</div>{/if}
      {/each}
      {#each info as r, i (i)}
        <div class="why minor">{reasonText(r)}</div>
      {/each}
      <div class="note">这只是提示，不代表它是病毒。用不到的话可以卸载。</div>
    </div>
  {/if}

  <div class="dw-s">
    <h3>
      <span>实际占用</span>
      {#if p.kind !== "appx" && p.declaredSize}<span>注册表声明 {formatSize(p.declaredSize)}</span>{/if}
    </h3>
    {#if footprint && bd}
      <div class="big">{footprint.total > 0 ? formatSize(footprint.total) : "0 B"}</div>
      {#if footprint.total > 0}
        <div class="stack">
          {#each segs as s (s.label)}{#if s.v > 0}<i style:flex={s.v} style:background={s.c}></i>{/if}{/each}
        </div>
        {#each segs as s (s.label)}
          {#if s.v > 0}
            <div class="kv"><span><i class="sw" style:background={s.c}></i>{s.label}</span><span>{formatSize(s.v)}</span></div>
          {/if}
        {/each}
      {/if}
      {#if footprint.partial}<div class="note">有文件夹没有权限读取，实际可能更大</div>{/if}
      {#if footprint.parts.length > 0}
        <button class="link" onclick={() => (showFolders = !showFolders)}>
          {showFolders ? "收起文件夹" : `查看 ${footprint.parts.length} 个文件夹`}
        </button>
        {#if showFolders}
          <div class="list">
            {#each footprint.parts as part (part.path)}
              <div class="it">
                <div class="it-h">
                  <span>{partLabel(part)}{#if part.shared}<span class="faint"> · 共用</span>{/if}</span>
                  <span class="num">{formatSize(part.bytes)}</span>
                </div>
                <button class="mono path" title="在资源管理器中显示" onclick={() => reveal(part.path)}>{part.path}</button>
              </div>
            {/each}
          </div>
        {/if}
      {:else}
        <div class="note">没有找到属于它的文件夹</div>
      {/if}
    {:else if scanning}
      <div class="big pending">计算中…</div>
    {:else}
      <div class="faint">无法计算</div>
    {/if}
  </div>

  <div class="dw-s">
    <h3><span>关联项</span></h3>
    {#if details}
      {#each groups as g (g.label)}
        {#if g.items.length > 0}
          <button class="kv row" onclick={() => (openGroup = openGroup === g.label ? null : g.label)}>
            <span><span class="tw">{openGroup === g.label ? "−" : "+"}</span>{g.label}</span><span>{g.items.length}</span>
          </button>
          {#if openGroup === g.label}
            <div class="list">
              {#each g.items as it, i (i)}
                <div class="it">
                  <div class="it-h">
                    <span class="ell" title={it.name}>{it.name}</span>
                    {#if it.note}<span class="faint ell note-r" title={it.note}>{it.note}</span>{/if}
                  </div>
                  <div class="mono sel">{it.target}</div>
                </div>
              {/each}
            </div>
          {/if}
        {/if}
      {/each}
      {#if groups.every((g) => g.items.length === 0)}
        <div class="faint">没有服务、计划任务、开机自启、右键菜单或文件关联</div>
      {/if}
    {:else if detailsError}
      <div class="err">{detailsError}</div>
    {:else}
      <div class="faint">读取中…</div>
    {/if}
  </div>

  <div class="dw-s">
    <h3>
      <span>注册表</span>
      {#if details && details.registry.length > 0}<span>{details.registry.length} 个键 · {regValues.toLocaleString()} 个值</span>{/if}
    </h3>
    {#if details}
      {#if details.registry.length === 0}
        <div class="faint">没有找到相关的注册表键</div>
      {/if}
      {#each showAllReg ? details.registry : details.registry.slice(0, REG_PREVIEW) as r (r.path)}
        <div class="regk" title="{r.path}&#10;{r.why}">
          <span class="mono sel">{r.path}</span>
          <span class="faint">{r.capped ? "≥" : ""}{r.values.toLocaleString()} 值</span>
        </div>
      {/each}
      {#if details.registry.length > REG_PREVIEW}
        <button class="link" onclick={() => (showAllReg = !showAllReg)}>
          {showAllReg ? "收起" : `查看全部 ${details.registry.length} 个键`}
        </button>
      {/if}
    {:else if !detailsError}
      <div class="faint">读取中…</div>
    {/if}
  </div>

  <div class="dw-s">
    <h3><span>信息</span></h3>
    <div class="kv"><span>类型</span><span>{KIND[p.kind]}</span></div>
    <div class="kv"><span>安装范围</span><span>{p.scope === "user" ? "当前用户" : "所有用户"}</span></div>
    <div class="kv"><span>安装日期</span><span>{p.installDate ?? "—"}</span></div>
    {#if traceRec}
      <div class="kv"><span>安装记录</span><span title={`安装时记录了 ${traceRec.items} 项，卸载时会一起检查`}>有（{fmtDay(traceRec.at)}）</span></div>
    {/if}
    <div class="kv"><span>最近使用</span><span>{formatAgo(lastUsed)}</span></div>
    {#if p.category === "program" && !p.isSelf}
      <div class="kv"><span>数字签名</span><span class="ell" title={sus?.signer ?? ""}>{sigText}</span></div>
      {#if !sus?.flagged}
        {#each info as r, i (i)}<div class="note">{reasonText(r)}</div>{/each}
      {/if}
    {/if}
  </div>

  <div class="dw-s">
    <h3><span>位置</span>{#if p.locationGuessed}<span>由卸载命令推测</span>{/if}</h3>
    {#if p.installLocation}
      <div class="mono sel">{p.installLocation}</div>
    {:else}
      <div class="faint">注册表没有记录安装位置</div>
    {/if}
  </div>

  {#if p.uninstallCmd || p.regKey || p.familyName}
    <div class="dw-s">
      <h3><span>{p.kind === "appx" ? "包" : "卸载"}</span></h3>
      {#if p.regKey}<div class="mono sel">{p.regKey}</div>{/if}
      {#if p.familyName}<div class="mono sel">{p.familyName}</div>{/if}
      {#if p.uninstallCmd}
        <div class="lbl">卸载命令</div>
        <div class="mono sel">{p.uninstallCmd}</div>
      {/if}
    </div>
  {/if}

  <div class="dw-a">
    <button class="btn p" disabled={act.disabled} title={act.title || null} onclick={() => start(p, act.force)}>{act.label}</button>
    {#if up}
      <button class="btn" disabled={upDisabled} title={upTitle} onclick={() => up && void upgrade(up)}>
        {updating ? "正在更新…" : `更新到 ${up.available}`}
      </button>
    {/if}
    <button class="btn" disabled={!p.installLocation} onclick={() => reveal(p.installLocation)}>打开位置</button>
    {#if revealError}<span class="err">打不开这个位置</span>{/if}
  </div>
</aside>

<style>
  .drawer { width: 340px; border-left: 1px solid var(--line); overflow: auto; flex-shrink: 0; background: var(--white); }
  .dw-h { padding: 20px 20px 16px; border-bottom: 1px solid var(--line); }
  .dw-h :global(.icon) { margin-bottom: 12px; }
  .dw-h h2 { font-size: 15px; font-weight: 600; word-break: break-word; }
  .sub { color: var(--faint); font-size: 12px; margin-top: 2px; }
  .dw-s { padding: 16px 20px; border-bottom: 1px solid var(--line); }
  .dw-s h3 {
    font-size: 12px; font-weight: 400; color: var(--faint); margin-bottom: 10px;
    display: flex; justify-content: space-between; gap: 12px;
  }
  .kv { display: flex; justify-content: space-between; gap: 12px; padding: 4px 0; font-size: 12.5px; }
  .kv > span:first-child { color: var(--dim); flex-shrink: 0; display: flex; align-items: center; gap: 8px; }
  .kv > span:last-child { font-variant-numeric: tabular-nums; text-align: right; }
  .mono { word-break: break-all; }
  .mono + .mono { margin-top: 6px; }
  .sel { user-select: text; -webkit-user-select: text; cursor: text; }
  .lbl { font-size: 12px; color: var(--faint); margin: 12px 0 4px; }
  /* 操作按钮钉在详情底部，不用往下滑 */
  .dw-a {
    position: sticky; bottom: 0; z-index: 1; padding: 12px 20px; display: flex; gap: 8px; flex-wrap: wrap; align-items: center;
    background: var(--white); border-top: 1px solid var(--line); margin-top: -1px;
  }
  .err { color: var(--red); font-size: 12px; }
  .upd .busy { color: var(--accent); font-size: 13px; margin-bottom: 4px; }
  .upd .ok { color: var(--green); font-size: 13px; }
  .upd .err { font-size: 13px; margin-top: 6px; }
  .upd .new { color: var(--accent); }
  .upd h3 .mono { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .line { font-size: 12px; color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; word-break: normal; }
  .mono + .line, .line + .line { margin-top: 2px; }

  .big { font-size: 22px; font-weight: 600; letter-spacing: -0.3px; font-variant-numeric: tabular-nums; }
  .big.pending { font-size: 15px; font-weight: 400; color: var(--faint); }
  .stack { display: flex; height: 4px; border-radius: 2px; overflow: hidden; gap: 2px; margin: 10px 0 12px; }
  .sw { width: 8px; height: 8px; border-radius: 2px; }
  .note { color: var(--faint); font-size: 12px; margin-top: 8px; }
  .link {
    display: block; border: 0; background: none; padding: 0; cursor: pointer;
    font-size: 12.5px; color: var(--accent); margin-top: 8px;
  }
  .link:hover { text-decoration: underline; }
  button.kv.row {
    border: 0; background: none; cursor: pointer; color: var(--text); font: inherit; font-size: 12.5px;
    border-radius: 4px; margin: 0 -6px; padding: 4px 6px; width: calc(100% + 12px);
  }
  button.kv.row:hover { background: var(--hover); }
  .tw { width: 10px; color: var(--faint); display: inline-block; text-align: center; }
  .list { margin: 4px 0 8px 18px; display: flex; flex-direction: column; gap: 8px; }
  .it-h { display: flex; justify-content: space-between; gap: 10px; font-size: 12.5px; margin-bottom: 2px; }
  .it-h .num { font-variant-numeric: tabular-nums; flex-shrink: 0; }
  .ell { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .note-r { flex-shrink: 1; max-width: 50%; }
  .path { border: 0; background: none; padding: 0; text-align: left; cursor: pointer; display: block; }
  .path:hover { color: var(--accent); }
  .regk { display: flex; justify-content: space-between; gap: 10px; padding: 4px 0; font-size: 12px; }
  .regk .mono { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; word-break: normal; min-width: 0; }
  .regk .faint { flex-shrink: 0; }
  .watch .why { font-size: 13px; line-height: 1.55; padding: 2px 0; }
  .watch .why.minor { color: var(--dim); font-size: 12.5px; }
  .watch .faint-m { color: var(--faint); font-size: 12px; margin: 0 0 4px; }
</style>
