// 第二期 D：winget 更新检查、真实更新一个小软件、导出（由 e2e.rs 末尾 include!；只在 Windows Sandbox 里运行）

/// 装一个旧版 7-Zip → 检查更新能看到并对上程序列表 → 用 winget 更新 → 版本变新；再导出 winget 清单。
/// 沙盒里没有 winget 时，验证「没有 winget」这条路径。
#[test]
#[ignore]
fn winget_e2e() {
    use crate::winget::{self, WingetError};
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    let in_sandbox = std::env::var("USERNAME").as_deref() == Ok("WDAGUtilityAccount")
        && std::env::var("UP_SANDBOX").as_deref() == Ok("1");
    assert!(in_sandbox, "只能在 Windows Sandbox 里运行");
    let out = PathBuf::from(std::env::var("UP_OUT").expect("UP_OUT"));
    let mut r = Report { text: String::new(), fails: 0 };
    let short = |s: String| s.chars().take(600).collect::<String>();

    // 不合法的 id 根本不会启动 winget
    for bad in ["--source msstore", "a;b", "x\"y"] {
        r.check(winget::upgrade(bad, None, true, |_| {}).is_err(), format!("拒绝不合法的 id：{bad}"));
    }
    r.check(winget::upgrade("7zip.7zip", Some("winget --force"), true, |_| {}).is_err(), "拒绝不合法的源名称");

    let v = winget::available();
    r.line(format!("winget：{v:?}"));
    if v.is_none() {
        r.check(matches!(winget::list_upgrades(false), Err(WingetError::Missing)), "没有 winget 时检查更新返回 Missing");
        r.check(matches!(winget::list_installed(true), Err(WingetError::Missing)), "没有 winget 时列已安装返回 Missing");
        r.line("沙盒里没有 winget：真实更新没有测");
        r.line(format!("=== {} 项失败 ===", r.fails));
        fs::write(out.join("report-winget.txt"), &r.text).unwrap();
        assert_eq!(r.fails, 0);
        return;
    }

    // 1. 没同意协议时：要么直接给出表格，要么要求同意，不能是认不出的输出
    let first = winget::list_upgrades(false);
    r.line(short(format!("未同意协议时：{first:?}")));
    r.check(matches!(first, Ok(_) | Err(WingetError::NeedAgreement { .. })), "未同意协议时结果可识别");

    // 2. 装一个旧版 7-Zip（测试自己装，界面不提供安装）
    const ID: &str = "7zip.7zip";
    const OLD: &str = "23.01";
    let inst = Command::new("winget")
        .args(["install", "--id", ID, "--exact", "--version", OLD, "--source", "winget", "--silent", "--disable-interactivity", "--accept-source-agreements", "--accept-package-agreements"])
        .output();
    match &inst {
        Ok(o) => r.line(short(format!("安装旧版：退出码 {:?}\n{}", o.status.code(), crate::winget::parse::tail(&String::from_utf8_lossy(&o.stdout), 4).join("\n")))),
        Err(e) => r.line(format!("安装旧版：启动失败 {e}")),
    }
    let programs = crate::inventory::list_all();
    let seven = programs.iter().find(|p| p.name.starts_with("7-Zip"));
    r.check(seven.is_some_and(|p| p.version.as_deref().is_some_and(|v| v.starts_with("23.01"))), format!("装上了 7-Zip {OLD}：{:?}", seven.map(|p| (&p.name, &p.version))));

    // 3. 检查更新：能看到 7-Zip，并且对上程序列表
    let ups = winget::list_upgrades(true);
    r.line(short(format!("同意后检查更新：{:?}", ups.as_ref().map(|v| v.iter().map(|u| format!("{} {} → {:?}", u.id, u.version, u.available)).collect::<Vec<_>>()))));
    let ups = ups.unwrap_or_default();
    let row = ups.iter().position(|u| u.id.eq_ignore_ascii_case(ID));
    r.check(row.is_some(), "检查更新里有 7-Zip");
    let m = winget::match_rows(&ups, &programs);
    r.check(row.is_some_and(|ri| m.iter().any(|&(a, p)| a == ri && programs[p].name.starts_with("7-Zip"))), "7-Zip 对上了程序列表");

    // 4. 更新
    let lines = std::sync::Mutex::new(Vec::<String>::new());
    // 和界面一样：用检查更新表格里的「源」列
    let source = row.and_then(|ri| ups[ri].source.clone());
    r.line(format!("更新用的源：{source:?}"));
    let res = winget::upgrade(ID, source.as_deref(), true, |l| lines.lock().unwrap().push(l.to_string()));
    let lines = lines.into_inner().unwrap();
    r.line(short(format!("更新：{res:?}，输出 {} 行", lines.len())));
    r.check(res.as_ref().is_ok_and(|x| x.code == 0), "winget 更新退出码为 0");
    r.check(!lines.is_empty(), "更新过程有输出行");
    let after = crate::inventory::list_all();
    let seven = after.iter().find(|p| p.name.starts_with("7-Zip"));
    r.check(seven.is_some_and(|p| p.version.as_deref().is_some_and(|v| !v.starts_with("23.01"))), format!("7-Zip 版本变新了：{:?}", seven.map(|p| &p.version)));
    let again = winget::list_upgrades(true).unwrap_or_default();
    r.check(!again.iter().any(|u| u.id.eq_ignore_ascii_case(ID)), "再检查时 7-Zip 不在可更新里了");

    // 5. 导出：winget export 的 JSON 里有 7-Zip；list 能把 7-Zip 对上包 id
    let json = out.join("winget-export.json");
    let _ = fs::remove_file(&json);
    let ex = winget::export(&json, true);
    let text = fs::read_to_string(&json).unwrap_or_default();
    r.check(ex.is_ok() && text.contains("\"PackageIdentifier\"") && text.to_lowercase().contains("7zip.7zip"), format!("winget 清单里有 7-Zip：{ex:?}"));
    let installed = winget::list_installed(true).unwrap_or_default();
    let with_src: Vec<_> = installed.into_iter().filter(|x| x.source.is_some()).collect();
    let ml = winget::match_rows_loose(&with_src, &after);
    r.check(ml.iter().any(|&(a, p)| with_src[a].id.eq_ignore_ascii_case(ID) && after[p].name.starts_with("7-Zip")), "已安装列表里 7-Zip 对上了包 id");

    r.line(format!("=== {} 项失败 ===", r.fails));
    fs::write(out.join("report-winget.txt"), &r.text).unwrap();
    assert_eq!(r.fails, 0, "有检查没通过，见 report-winget.txt");
}
