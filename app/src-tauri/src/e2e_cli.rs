// 第二期 G：命令行版（由 e2e.rs 末尾 include!；只在 Windows Sandbox 里运行）

/// 假程序：
/// - UPCli App：普通卸载写 normal，带 -Silent（QuietUninstallString）写 quiet；
///   卸载程序马上退出，留一个子进程 2 秒后才删卸载项
/// - UPCli Dup ×2：同名，用来测「匹配到多个」
/// - UPCli Fail：卸载程序返回 1，什么都不删
/// - UPCli Zero：卸载程序返回 0，但卸载项还在
const CLI_SETUP: &str = r#"
$ErrorActionPreference = 'Stop'
$ps = 'C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe'
$U  = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'
$d  = 'C:\UPCli'
New-Item -ItemType Directory -Force $d | Out-Null
@"
param([switch]`$Silent)
if (`$Silent) { Set-Content '$d\mark-app.txt' 'quiet' } else { Set-Content '$d\mark-app.txt' 'normal' }
Start-Process '$ps' -WindowStyle Hidden -ArgumentList '-NoProfile','-Command','Start-Sleep 2; Remove-Item -LiteralPath ''$U\UPCliApp'' -Recurse -Force'
"@ | Set-Content "$d\app.ps1"
"Set-Content '$d\mark-fail.txt' 'ran'; exit 1" | Set-Content "$d\fail.ps1"
"Set-Content '$d\mark-zero.txt' 'ran'; exit 0" | Set-Content "$d\zero.ps1"
function Add-Fake($key, $name, $script, $quiet) {
  New-Item -Force "$U\$key" | Out-Null
  Set-ItemProperty "$U\$key" DisplayName $name
  Set-ItemProperty "$U\$key" Publisher 'UPCli Labs'
  Set-ItemProperty "$U\$key" DisplayVersion '2.0'
  Set-ItemProperty "$U\$key" UninstallString "`"$ps`" -NoProfile -ExecutionPolicy Bypass -File `"$d\$script`""
  if ($quiet) { Set-ItemProperty "$U\$key" QuietUninstallString "`"$ps`" -NoProfile -ExecutionPolicy Bypass -File `"$d\$script`" -Silent" }
}
Add-Fake 'UPCliApp' 'UPCli App' 'app.ps1' $true
Add-Fake 'UPCliDup1' 'UPCli Dup' 'zero.ps1' $false
Add-Fake 'UPCliDup2' 'UPCli Dup' 'zero.ps1' $false
Add-Fake 'UPCliFail' 'UPCli Fail' 'fail.ps1' $false
Add-Fake 'UPCliZero' 'UPCli Zero' 'zero.ps1' $false
'ok'
"#;

struct CliOut {
    code: i32,
    out: String,
    err: String,
}

fn run_cli(exe: &Path, args: &[&str]) -> CliOut {
    let o = std::process::Command::new(exe)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .expect("启动 UninstallPro-cli.exe");
    CliOut {
        code: o.status.code().unwrap_or(-1),
        out: String::from_utf8_lossy(&o.stdout).into_owned(),
        err: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

fn short(s: &str) -> String {
    let s = s.trim().replace("\r\n", " / ").replace('\n', " / ");
    s.chars().take(200).collect()
}

#[test]
#[ignore]
fn cli_e2e() {
    let in_sandbox = std::env::var("USERNAME").as_deref() == Ok("WDAGUtilityAccount")
        && std::env::var("UP_SANDBOX").as_deref() == Ok("1");
    assert!(in_sandbox, "只能在 Windows Sandbox 里运行");
    let out = std::path::PathBuf::from(std::env::var("UP_OUT").expect("UP_OUT"));
    let exe = std::path::PathBuf::from(std::env::var("UP_CLI").unwrap_or_else(|_| r"C:\up\bin\UninstallPro-cli.exe".into()));
    let mut r = Report { text: String::new(), fails: 0 };
    let save = |r: &Report| std::fs::write(out.join("report-cli.txt"), &r.text).unwrap();
    let key_of = |k: &str| format!(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{k}");

    // ---------- 0. 装假程序 ----------
    let o = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", CLI_SETUP])
        .output()
        .unwrap();
    let so = String::from_utf8_lossy(&o.stdout);
    r.check(so.trim().ends_with("ok"), format!("装假程序：{} {}", short(&so), short(&String::from_utf8_lossy(&o.stderr))));
    r.check(exe.is_file(), format!("命令行程序在 {}", exe.display()));
    if r.fails > 0 {
        save(&r);
        panic!("准备失败");
    }

    // ---------- 1. --help / 参数错误 ----------
    let h = run_cli(&exe, &["--help"]);
    r.check(h.code == 0 && h.out.contains("--uninstall"), format!("--help 退出 {}", h.code));
    let b = run_cli(&exe, &["--bogus"]);
    r.check(b.code == 1 && b.err.contains("不认识"), format!("参数错误退出 1：{} {}", b.code, short(&b.err)));

    // ---------- 2. --list ----------
    let l = run_cli(&exe, &["--list"]);
    r.check(l.code == 0 && l.out.contains("UPCli App") && l.out.contains("共 "), format!("--list 退出 {}，含 UPCli App", l.code));
    let j = run_cli(&exe, &["--list", "--json"]);
    let arr: Vec<serde_json::Value> = serde_json::from_str(&j.out).unwrap_or_default();
    let app = arr.iter().find(|p| p["name"] == "UPCli App");
    r.check(j.code == 0 && !arr.is_empty(), format!("--list --json 退出 {}，{} 个程序", j.code, arr.len()));
    r.check(
        app.is_some_and(|p| p["id"].as_str() == Some(key_of("UPCliApp").as_str()) && p["quietUninstallCmd"].is_string() && p["isSelf"] == false),
        format!("JSON 里 UPCli App 的字段（camelCase）：{}", app.map(|p| short(&p.to_string())).unwrap_or_default()),
    );

    // ---------- 3. --export csv ----------
    let csv = out.join("cli-export.csv");
    let e = run_cli(&exe, &["--export", "csv", &csv.to_string_lossy()]);
    let text = std::fs::read(&csv).unwrap_or_default();
    r.check(e.code == 0 && e.out.contains("已导出"), format!("--export csv 退出 {}：{}", e.code, short(&e.out)));
    r.check(text.starts_with(&[0xEF, 0xBB, 0xBF]) && String::from_utf8_lossy(&text).contains("UPCli App"), "CSV 带 BOM，含 UPCli App");
    if !e.err.is_empty() {
        r.line(format!("  （stderr：{}）", short(&e.err)));
    }
    let bad = run_cli(&exe, &["--export", "csv", r"C:\no\such\dir\x.csv"]);
    r.check(bad.code == 1, format!("导出到不存在的文件夹退出 1：{}", short(&bad.err)));

    // ---------- 4. 匹配 ----------
    let m = run_cli(&exe, &["--uninstall", "upcli dup", "--yes"]);
    r.check(m.code == 2 && m.err.contains("UPCliDup1") && m.err.contains("UPCliDup2"), format!("同名两个 → 2，列出两个 id：{} {}", m.code, short(&m.err)));
    let n = run_cli(&exe, &["--uninstall", "UPCli", "--yes"]);
    r.check(n.code == 1 && n.err.contains("UPCli App"), format!("没有精确匹配 → 1，提示相近的：{} {}", n.code, short(&n.err)));
    let by_id = run_cli(&exe, &["--uninstall", &key_of("UPCliDup1").to_lowercase()]);
    r.check(by_id.code == 4, format!("按 id（小写）匹配到一个，没 --yes 又不能询问 → 4：{} {}", by_id.code, short(&by_id.err)));

    // ---------- 5. 没有 --yes、输入不是终端 → 4，什么都没做 ----------
    let c = run_cli(&exe, &["--uninstall", "UPCli App"]);
    r.check(c.code == 4, format!("没 --yes → 4：{}", short(&c.err)));
    r.check(!Path::new(r"C:\UPCli\mark-app.txt").exists() && reg::key_exists(&key_of("UPCliApp")), "取消时没有运行卸载程序");

    // ---------- 6. 卸载程序失败 / 返回 0 但还在 → 3 ----------
    let f = run_cli(&exe, &["--uninstall", "UPCli Fail", "--yes"]);
    r.check(
        f.code == 3 && f.err.contains("返回 1") && Path::new(r"C:\UPCli\mark-fail.txt").exists(),
        format!("卸载程序返回 1 → 3：{} {}", f.code, short(&f.err)),
    );
    let z = run_cli(&exe, &["--uninstall", "UPCli Zero", "--yes"]);
    r.check(z.code == 3 && z.err.contains("仍然存在"), format!("返回 0 但程序还在 → 3：{} {}", z.code, short(&z.err)));

    // ---------- 7. 互斥 ----------
    crate::xlock::set_gui_busy(true);
    let g = run_cli(&exe, &["--uninstall", "UPCli App", "--yes"]);
    crate::xlock::set_gui_busy(false);
    r.check(g.code == 1 && g.err.contains("窗口"), format!("窗口在卸载时命令行拒绝 → 1：{}", short(&g.err)));
    let held = crate::xlock::hold_cli();
    let g2 = run_cli(&exe, &["--uninstall", "UPCli App", "--yes"]);
    drop(held);
    r.check(g2.code == 1 && g2.err.contains("另一个命令行"), format!("另一个命令行在卸载时拒绝 → 1：{}", short(&g2.err)));
    r.check(!Path::new(r"C:\UPCli\mark-app.txt").exists(), "被拒绝时没有运行卸载程序");

    // ---------- 8. --yes --quiet 成功；运行期间窗口能看到命令行在忙 ----------
    let mut child = std::process::Command::new(&exe)
        .args(["--uninstall", "UPCli App", "--yes", "--quiet"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let t = Instant::now();
    let mut saw_busy = false;
    while t.elapsed() < Duration::from_secs(60) {
        if crate::xlock::cli_busy() {
            saw_busy = true;
        }
        if child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let o = child.wait_with_output().unwrap();
    let (code, so, se) = (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    r.check(code == 0 && so.contains("已卸载 UPCli App"), format!("--yes --quiet → 0（{:.1}s）：{} {}", t.elapsed().as_secs_f32(), short(&so), short(&se)));
    r.check(saw_busy, "卸载期间 CliUninstall 锁存在（窗口会拒绝开始卸载）");
    r.check(!crate::xlock::cli_busy(), "结束后锁已释放");
    let mark = std::fs::read_to_string(r"C:\UPCli\mark-app.txt").unwrap_or_default();
    r.check(mark.trim() == "quiet", format!("用的是静默卸载命令（{}）", mark.trim()));
    r.check(!inventory::list_all().iter().any(|p| p.name == "UPCli App"), "UPCli App 已经不在列表里");

    // ---------- 9. 历史记录和提醒 ----------
    let js = cleanup::journal::list();
    let jc = js.iter().find(|j| j.program == "UPCli App" && j.source.as_deref() == Some("cli"));
    r.check(jc.is_some_and(|j| j.ran_uninstaller && j.items.is_empty() && !j.appx), "有一条 source=cli 的历史记录，没有清理项");
    r.check(!js.iter().any(|j| j.source.as_deref() == Some("cli") && j.program != "UPCli App"), "失败 / 取消的不写历史记录");
    let h = crate::cli::cli_hint();
    r.check(h.as_ref().is_some_and(|h| h.programs == vec!["UPCli App".to_string()]), format!("孤儿项页提醒：{h:?}"));
    if let Some(h) = h {
        let _ = crate::cli::dismiss_cli_hint(&h.id);
    }
    r.check(crate::cli::cli_hint().is_none(), "「知道了」之后不再提醒");

    // 不留东西给后面的测试
    for k in ["UPCliDup1", "UPCliDup2", "UPCliFail", "UPCliZero"] {
        let _ = std::process::Command::new("reg.exe").args(["delete", &key_of(k), "/f"]).output();
    }

    r.line(format!("\n结果：{} 项失败", r.fails));
    save(&r);
    assert_eq!(r.fails, 0, "有检查没通过，见 report-cli.txt");
}
