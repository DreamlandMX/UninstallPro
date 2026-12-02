// 第二期 E：浏览器扩展 + 「值得留意」（由 e2e.rs 末尾 include!；只在 Windows Sandbox 里运行）

/// 伪造 Chrome / Firefox 配置文件、强制安装策略、外部扩展登记和几个假程序；
/// 读扩展、删策略（有备份）再撤销；检查「值得留意」规则在真实系统上取到的事实
#[test]
#[ignore]
fn ext_e2e() {
    use crate::browser_ext::{self, Browser, policy};
    use crate::inventory::signature::Sig;
    use crate::inventory::suspect::{self, Reason};
    use std::fs;
    use std::path::PathBuf;
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    let in_sandbox = std::env::var("USERNAME").as_deref() == Ok("WDAGUtilityAccount")
        && std::env::var("UP_SANDBOX").as_deref() == Ok("1");
    assert!(in_sandbox, "只能在 Windows Sandbox 里运行");
    let out = PathBuf::from(std::env::var("UP_OUT").expect("UP_OUT"));
    let mut r = Report { text: String::new(), fails: 0 };

    let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap());
    let appdata = PathBuf::from(std::env::var("APPDATA").unwrap());
    let win = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    fn copy_dir(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for e in fs::read_dir(from).unwrap().flatten() {
            let t = to.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                copy_dir(&e.path(), &t);
            } else {
                fs::copy(e.path(), &t).unwrap();
            }
        }
    }

    // ---------- 准备：浏览器配置文件 ----------
    let a = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let b = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let e_id = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    let f_id = "ffffffffffffffffffffffffffffffff";
    let ud = local.join(r"Google\Chrome\User Data");
    let _ = fs::remove_dir_all(&ud);
    let fake = crate::browser_ext::chromium::tests::fake_user_data();
    // 开发者模式扩展的文件夹指向 fake 里的 unpacked，收尾时再删
    copy_dir(&fake, &ud);
    let ff = appdata.join(r"Mozilla\Firefox");
    let _ = fs::remove_dir_all(&ff);
    crate::browser_ext::chromium::tests::write(
        &ff.join("profiles.ini"),
        "[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/abc.default-release\nDefault=1\n",
    );
    crate::browser_ext::chromium::tests::write(
        &ff.join(r"Profiles\abc.default-release\extensions.json"),
        r#"{"addons":[{"id":"ublock@raymondhill.net","type":"extension","location":"app-profile","active":true,
            "sourceURI":"https://addons.mozilla.org/x.xpi","version":"1.60","defaultLocale":{"name":"uBlock Origin"},
            "userPermissions":{"permissions":["storage"],"origins":["<all_urls>"]}}]}"#,
    );

    // ---------- 准备：假程序 ----------
    let e2e_exe = std::env::current_exe().unwrap();
    let explorer = PathBuf::from(&win).join("explorer.exe");
    let edge = browser_ext::browser_exe(Browser::Edge);
    r.line(format!("Edge = {edge:?}"));
    let uninst = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    struct Fake {
        key: &'static str,
        name: &'static str,
        publisher: &'static str,
        dir: &'static str,
        main: Option<PathBuf>,
        uninstaller: Option<PathBuf>,
    }
    let fakes = vec![
        Fake { key: "UPE2345", name: "2345看图王 UPTest", publisher: "上海二三四五网络科技有限公司", dir: r"C:\Program Files\UP2345",
               main: Some(e2e_exe.clone()), uninstaller: Some(e2e_exe.clone()) },
        Fake { key: "UPEShady", name: "UP Shady Helper", publisher: "Shady Ltd", dir: r"C:\Program Files\UP Shady",
               main: Some(e2e_exe.clone()), uninstaller: Some(e2e_exe.clone()) },
        Fake { key: "UPESigned", name: "UP Signed Tool", publisher: "UP Signed Corp", dir: r"C:\Program Files\UP Signed",
               main: Some(explorer.clone()), uninstaller: None },
        Fake { key: "UPEMismatch", name: "UP Mismatch", publisher: "Totally Different Vendor", dir: r"C:\Program Files\UP Mismatch",
               main: edge.clone(), uninstaller: None },
        Fake { key: "UPEVault", name: "UP Vault", publisher: "Vault Inc", dir: r"C:\UPVault", main: None, uninstaller: None },
    ];
    for f in &fakes {
        let dir = PathBuf::from(f.dir);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (k, _) = hklm.create_subkey(format!(r"{uninst}\{}", f.key)).unwrap();
        k.set_value("DisplayName", &f.name).unwrap();
        k.set_value("Publisher", &f.publisher).unwrap();
        k.set_value("InstallLocation", &f.dir).unwrap();
        if let Some(m) = &f.main {
            let exe = dir.join(format!("{}.exe", f.key.to_lowercase()));
            fs::copy(m, &exe).unwrap();
            k.set_value("DisplayIcon", &exe.to_string_lossy().into_owned()).unwrap();
        }
        match &f.uninstaller {
            Some(u) => {
                let exe = dir.join("uninst.exe");
                fs::copy(u, &exe).unwrap();
                k.set_value("UninstallString", &format!("\"{}\"", exe.display())).unwrap();
            }
            None => k.set_value("UninstallString", &format!("MsiExec.exe /X{{{}}}", "00000000-0000-0000-0000-000000000000")).unwrap(),
        }
    }
    fs::create_dir_all(r"C:\Program Files\UP Shady\ext").unwrap();
    fs::write(r"C:\Program Files\UP Shady\ext\update.xml", "<gupdate/>").unwrap();
    fs::write(r"C:\UPVault\vault.crx", "crx").unwrap();

    // ---------- 准备：策略和外部扩展登记 ----------
    let chrome_pol = r"SOFTWARE\Policies\Google\Chrome\ExtensionInstallForcelist";
    let edge_pol = r"SOFTWARE\Policies\Microsoft\Edge\ExtensionInstallForcelist";
    let chrome_data = format!("{a};file:///C:/Program%20Files/UP%20Shady/ext/update.xml");
    let (k, _) = hklm.create_subkey(chrome_pol).unwrap();
    k.set_value("1", &chrome_data).unwrap();
    k.set_value("2", &format!("{b};https://clients2.google.com/service/update2/crx")).unwrap();
    let (k, _) = hkcu.create_subkey(edge_pol).unwrap();
    k.set_value("1", &format!("{e_id};https://edge.microsoft.com/extensionwebstorebase/v1/crx")).unwrap();
    let (k, _) = hklm.create_subkey(format!(r"SOFTWARE\Google\Chrome\Extensions\{f_id}")).unwrap();
    k.set_value("path", &r"C:\UPVault\vault.crx").unwrap();
    k.set_value("version", &"1.0").unwrap();

    // ---------- 读扩展 ----------
    let list = browser_ext::list();
    for e in &list {
        r.line(format!(
            "{:?} [{}] {} {:?} enabled={} installed={} src={:?} all_sites={} policies={}",
            e.browser,
            e.profile.as_deref().unwrap_or("-"),
            e.ext_id,
            e.name,
            e.enabled,
            e.installed,
            e.source,
            e.all_sites,
            e.policies.len()
        ));
    }
    let find = |browser: Browser, id: &str, profile: Option<&str>| {
        list.iter().find(|e| e.browser == browser && e.ext_id == id && (profile.is_none() || e.profile_dir.as_deref() == profile)).cloned()
    };
    let ea = find(Browser::Chrome, a, Some("Default"));
    r.check(ea.as_ref().is_some_and(|e| e.name.as_deref() == Some("广告拦截 X") && e.all_sites && e.enabled), "Chrome 默认配置文件里读到「广告拦截 X」（本地化名称、能访问所有网站、已启用）");
    r.check(ea.as_ref().is_some_and(|e| e.policies.len() == 1 && e.policies[0].data == chrome_data), "它挂上了 HKLM 的强制安装策略");
    r.check(find(Browser::Chrome, a, Some("Profile 1")).is_some_and(|e| !e.enabled), "Profile 1 里同一个扩展是停用的");
    r.check(list.iter().any(|e| e.browser == Browser::Chrome && e.name.as_deref() == Some("My Dev Tool")), "开发者模式加载的扩展也列出来");
    r.check(find(Browser::Chrome, b, None).is_some_and(|e| !e.installed && e.policies.len() == 1), "策略里有、浏览器里没装上的单独一行（未安装）");
    r.check(find(Browser::Edge, e_id, None).is_some_and(|e| !e.installed && e.policies[0].key.starts_with("HKCU")), "HKCU 的 Edge 策略也读到");
    r.check(list.iter().any(|e| e.browser == Browser::Firefox && e.name.as_deref() == Some("uBlock Origin") && e.all_sites), "Firefox 的扩展读到");
    r.check(!list.iter().any(|e| e.name.as_deref() == Some("Chrome PDF Viewer")), "浏览器自带组件不列出");
    if let Some(e) = &ea {
        let args = browser_ext::manage_args(e);
        r.check(args == [format!("--profile-directory=Default"), format!("chrome://extensions/?id={a}")], format!("管理页参数 {args:?}"));
    }
    r.check(browser_ext::browser_exe(Browser::Chrome).is_none(), "Sandbox 里没有 Chrome：找不到 chrome.exe");
    if let Some(e) = &ea {
        let res = browser_ext::open_manage(e);
        r.check(res.as_ref().is_err_and(|m| m.contains("Chrome")), format!("没装 Chrome 时打开管理页给出说明：{res:?}"));
    }

    let inj = policy::injected(&policy::list());
    r.check(inj.iter().any(|i| i.forced && i.ext_id == a && i.file.eq_ignore_ascii_case(r"C:\Program Files\UP Shady\ext\update.xml")), "强制策略里的 file:// 地址解析成本机路径");
    r.check(inj.iter().any(|i| !i.forced && i.ext_id == f_id && i.file == r"C:\UPVault\vault.crx"), "外部扩展登记读到（不算强制）");

    // ---------- 普通权限启动 ----------
    r.check(crate::shell_launch::open_url_as_user("http://example.com").is_err(), "只接受 https 网址");
    r.check(crate::shell_launch::open_url_as_user("https://a b").is_err(), "网址里有空格的拒绝");
    let marker = std::env::temp_dir().join("up-whoami.txt");
    let _ = fs::remove_file(&marker);
    let cmd = PathBuf::from(&win).join(r"System32\cmd.exe");
    let launched = crate::shell_launch::open_as_user(&cmd.to_string_lossy(), &format!("/c whoami /groups > \"{}\"", marker.display()));
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(15) && fs::metadata(&marker).map(|m| m.len()).unwrap_or(0) == 0 {
        std::thread::sleep(Duration::from_millis(300));
    }
    std::thread::sleep(Duration::from_millis(500));
    let who = fs::read(&marker).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    r.check(launched.is_ok() && !who.is_empty(), format!("经由桌面 Explorer 启动程序：{launched:?}"));
    let level = who.lines().find(|l| l.contains("Mandatory Level") || l.contains("强制级别")).unwrap_or("（没找到完整性级别）").trim().to_string();
    r.line(format!("  启动的程序的完整性级别：{level}"));
    r.line(format!("  测试程序自己是管理员：{}", crate::elevation::is_elevated()));

    // ---------- 「值得留意」 ----------
    let programs = inventory::list_all();
    let prog = |key: &str| programs.iter().find(|p| p.reg_key.as_deref().is_some_and(|k| k.ends_with(&format!(r"\{key}")))).cloned();
    let all_found = fakes.iter().all(|f| prog(f.key).is_some());
    r.check(all_found, "假程序都在程序列表里");
    if !all_found {
        fs::write(out.join("report-ext.txt"), &r.text).unwrap();
        panic!("假程序没读到");
    }
    for f in &fakes {
        let p = prog(f.key).unwrap();
        let facts = suspect::facts(&p);
        r.line(format!("{}：分类 {:?} 安装分钟 {:?} 主程序 {:?} 卸载程序 {:?}", f.name, p.category, facts.installed_minute, facts.main, facts.uninstaller));
    }
    let fs_signed = suspect::facts(&prog("UPESigned").unwrap());
    r.check(matches!(&fs_signed.main, Some((_, Sig::Signed { signer })) if signer.contains("Microsoft")), "复制的 explorer.exe 签名有效，签名者是微软");
    let fs_shady = suspect::facts(&prog("UPEShady").unwrap());
    r.check(matches!(fs_shady.main, Some((_, Sig::Unsigned))) && matches!(fs_shady.uninstaller, Some((_, Sig::Unsigned))), "没签名的主程序和卸载程序都查出来");
    r.check(fs_shady.installed_minute.is_some(), "从卸载项的写入时间取到安装时间");

    let t = Instant::now();
    let res = suspect::scan(&programs);
    r.line(format!("检查 {} 个程序用时 {:?}", programs.len(), t.elapsed()));
    let info = |key: &str| {
        let id = prog(key).unwrap().id;
        res.iter().find(|s| s.program_id == id).cloned()
    };
    for f in &fakes {
        r.line(format!("{}：{:?}", f.name, info(f.key)));
    }
    let known = info("UPE2345");
    r.check(known.as_ref().is_some_and(|s| s.flagged && matches!(s.reasons.first(), Some(Reason::Known { .. }))), "名单里的程序打标签");
    let shady = info("UPEShady");
    r.check(
        shady.as_ref().is_some_and(|s| s.flagged && s.reasons.iter().any(|x| matches!(x, Reason::ForcedExtension { ext_id, .. } if ext_id == a))),
        "策略强制安装的扩展文件在它的安装目录下 → 打标签",
    );
    r.check(shady.as_ref().is_some_and(|s| s.reasons.contains(&Reason::Unsigned)), "没有签名列为参考");
    r.check(
        shady.as_ref().is_some_and(|s| s.reasons.iter().any(|x| matches!(x, Reason::InstalledAlongside { other, .. } if other == "2345看图王 UPTest"))),
        "和名单里的程序同一分钟装上 → 列出捆绑特征",
    );
    let vault = info("UPEVault");
    r.check(vault.as_ref().is_some_and(|s| s.reasons.iter().any(|x| matches!(x, Reason::AddsExtension { .. }))), "外部登记的扩展列为参考（不是强制）");
    r.check(vault.as_ref().is_none_or(|s| !s.reasons.iter().any(|x| matches!(x, Reason::ForcedExtension { .. }))), "外部登记不算强制安装");
    let signed = info("UPESigned");
    r.check(signed.as_ref().is_some_and(|s| s.signer.as_deref().is_some_and(|x| x.contains("Microsoft"))), "签名者记下来，详情里显示");
    r.check(
        signed.as_ref().is_some_and(|s| !s.reasons.iter().any(|x| matches!(x, Reason::Unsigned | Reason::SignerMismatch { .. }))),
        "微软代签（Microsoft Windows）不算签名者对不上",
    );
    if edge.is_some() {
        r.check(
            info("UPEMismatch").is_some_and(|s| s.reasons.iter().any(|x| matches!(x, Reason::SignerMismatch { .. }))),
            "签名者和出版商对不上列为参考",
        );
    }
    r.check(
        res.iter().filter(|s| s.flagged).all(|s| s.reasons.iter().any(Reason::strong)),
        "被标记的程序都至少有一条强依据",
    );
    // 前面几组测试刚登记的假程序和 UPE2345 在两分钟内，按规则会因「同时装上」被标记；除此之外不应有别的原因
    let upe = prog("UPE2345").unwrap().id;
    let others: Vec<String> = res
        .iter()
        .filter(|s| s.flagged && !fakes.iter().any(|f| prog(f.key).is_some_and(|p| p.id == s.program_id)))
        .filter(|s| !s.reasons.iter().filter(|x| x.strong()).all(|x| matches!(x, Reason::InstalledAlongside { other_id, .. } if *other_id == upe)))
        .map(|s| format!("{} {:?}", s.program_id, s.reasons))
        .collect();
    r.check(others.is_empty(), format!("其他程序没有因为别的原因被标记：{others:?}"));
    let builtin_flagged: Vec<&String> = res
        .iter()
        .filter(|s| s.flagged)
        .filter_map(|s| programs.iter().find(|p| p.id == s.program_id))
        .filter(|p| p.publisher.as_deref().is_some_and(|x| x.starts_with("Microsoft")))
        .map(|p| &p.name)
        .collect();
    r.check(builtin_flagged.is_empty(), format!("微软自带的程序没有被标记：{builtin_flagged:?}"));

    // ---------- 删除策略、撤销 ----------
    let bad = browser_ext::remove_policy(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run", "x");
    r.check(bad.is_err(), format!("不是强制安装策略的值拒绝删除：{:?}", bad.err()));
    let key_c = format!(r"HKLM\{chrome_pol}");
    let res = browser_ext::remove_policy(&key_c, "1");
    let j1 = match res {
        Ok(j) => Some(j),
        Err(e) => {
            r.check(false, format!("删除 Chrome 策略：{e}"));
            None
        }
    };
    let still = |hive: &RegKey, sub: &str, v: &str| hive.open_subkey(sub).ok().and_then(|k| k.get_value::<String, _>(v).ok());
    if let Some(j) = &j1 {
        let e = &j.items[0];
        r.line(format!("{:?} {} {:?} backup={:?} detail={:?}", e.status, e.target, e.value, e.backup, e.detail));
        let backup = e.backup.as_ref().map(|b| j.dir().unwrap().join(b));
        r.check(e.status == Status::Done && backup.as_ref().is_some_and(|b| b.exists()), "删除成功，先导出了 .reg 备份");
        r.check(still(&hklm, chrome_pol, "1").is_none(), "注册表里这条策略没了");
        r.check(still(&hklm, chrome_pol, "2").is_some(), "同一个键里的其他策略还在");
        r.check(j.source.as_deref() == Some("extensions") && !j.ran_uninstaller, "卸载历史里记为浏览器扩展页的操作");
        r.check(
            browser_ext::list().iter().find(|x| x.browser == Browser::Chrome && x.ext_id == a && x.profile_dir.as_deref() == Some("Default")).is_some_and(|x| x.policies.is_empty()),
            "刷新后扩展不再显示「策略强制安装」",
        );
    }
    r.check(browser_ext::remove_policy(&key_c, "1").is_err(), "已经删掉的策略再删一次会被拒绝");
    let key_e = format!(r"HKCU\{edge_pol}");
    let j2 = browser_ext::remove_policy(&key_e, "1");
    r.check(j2.as_ref().is_ok_and(|j| j.items[0].status == Status::Done) && still(&hkcu, edge_pol, "1").is_none(), "HKCU 的策略也能删除");

    for (what, j) in [("Chrome", j1), ("Edge", j2.ok())] {
        if let Some(j) = j {
            let mut j = Journal::load(&j.id).unwrap();
            let res = cleanup::undo(&mut j);
            r.check(res.is_ok(), format!("撤销删除 {what} 策略：{res:?}"));
        }
    }
    r.check(still(&hklm, chrome_pol, "1").as_deref() == Some(chrome_data.as_str()), "撤销后 Chrome 策略原样回来");
    r.check(still(&hkcu, edge_pol, "1").is_some(), "撤销后 Edge 策略回来");

    // ---------- 收尾 ----------
    for f in &fakes {
        let _ = hklm.delete_subkey_all(format!(r"{uninst}\{}", f.key));
        let _ = fs::remove_dir_all(f.dir);
    }
    let _ = hklm.delete_subkey_all(r"SOFTWARE\Policies\Google");
    let _ = hkcu.delete_subkey_all(r"SOFTWARE\Policies\Microsoft\Edge");
    let _ = hklm.delete_subkey_all(r"SOFTWARE\Google\Chrome\Extensions");
    let _ = fs::remove_dir_all(&ud);
    let _ = fs::remove_dir_all(&fake);
    let _ = fs::remove_dir_all(&ff);

    fs::write(out.join("report-ext.txt"), &r.text).unwrap();
    assert_eq!(r.fails, 0, "有检查没通过，见 report-ext.txt");
}
