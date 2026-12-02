//! 自动更新：在 127.0.0.1 上起一个临时的 HTTP 服务，模拟 GitHub 上的 latest.json 和安装包；
//! 用每次新生成的测试密钥签名（不是发布用的密钥）。只验证检查、下载和签名校验，不运行安装包。
//! 更新插件的设置取自 ../tauri.conf.json（只把公钥和地址换成测试用的），确保测的就是发布时的设置。

use std::io::{Read, Write};
use std::sync::Arc;
use tauri_plugin_updater::UpdaterExt;

type App = tauri::App<tauri::test::MockRuntime>;

fn b64(s: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(s)
}

/// 按路径返回固定内容的极简 HTTP 服务
fn serve(l: std::net::TcpListener, files: Vec<(&'static str, Vec<u8>)>) {
    let files = Arc::new(files);
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let files = files.clone();
            std::thread::spawn(move || {
                let mut s = s;
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("").split('?').next().unwrap_or("").to_string();
                let (status, body) = match files.iter().find(|(p, _)| *p == path) {
                    Some((_, b)) => ("200 OK", b.clone()),
                    None => ("404 Not Found", Vec::new()),
                };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            });
        }
    });
}

struct Keys {
    pk: minisign::PublicKey,
    sk: minisign::SecretKey,
}

fn keys() -> Keys {
    let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    Keys { pk: kp.pk, sk: kp.sk }
}

/// 和 tauri 的签名工具一样：可信注释里带上版本号
fn sign(k: &Keys, data: &[u8], version: &str) -> String {
    let comment = format!("timestamp:1700000000\tfile:UninstallPro-setup.exe\tversion:{version}");
    let sig = minisign::sign(Some(&k.pk), &k.sk, std::io::Cursor::new(data), Some(&comment), Some("test")).unwrap();
    b64(&sig.to_string())
}

/// 发布时的更新设置（tauri.conf.json → plugins.updater）
fn shipped() -> serde_json::Value {
    let conf: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../tauri.conf.json")).unwrap()).unwrap();
    conf["plugins"]["updater"].clone()
}

fn app(k: &Keys, port: u16) -> App {
    let mut u = shipped();
    u["pubkey"] = b64(&k.pk.to_box().unwrap().to_string()).into();
    u["endpoints"] = serde_json::json!([format!("http://127.0.0.1:{port}/latest.json")]);
    // 只有测试用 http；发布的设置里没有这一项，只能走 https
    u["dangerousInsecureTransportProtocol"] = true.into();
    let mut ctx = tauri::test::mock_context(tauri::test::noop_assets());
    ctx.package_info_mut().version = "1.0.0".parse().unwrap();
    ctx.config_mut().plugins.0.insert("updater".into(), u);
    tauri::test::mock_builder().plugin(tauri_plugin_updater::Builder::new().build()).build(ctx).unwrap()
}

fn latest(version: &str, sig: &str, port: u16) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "version": version,
        "notes": "修复了几个问题",
        "pub_date": "2026-12-02T00:00:00Z",
        "platforms": { "windows-x86_64": { "signature": sig, "url": format!("http://127.0.0.1:{port}/setup.exe") } }
    }))
    .unwrap()
}

/// 先占好端口，latest.json 里的下载地址要用到它
fn run(k: &Keys, make: impl FnOnce(u16) -> Vec<(&'static str, Vec<u8>)>) -> App {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    serve(l, make(port));
    app(k, port)
}

fn check(a: &App) -> Result<Option<tauri_plugin_updater::Update>, String> {
    tauri::async_runtime::block_on(async { a.handle().updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string()) })
}

fn download(u: &tauri_plugin_updater::Update) -> Result<Vec<u8>, String> {
    tauri::async_runtime::block_on(u.download(|_, _| {}, || {})).map_err(|e| e.to_string())
}

#[test]
fn shipped_config_is_safe() {
    let u = shipped();
    assert_eq!(u["requireSignedVersion"], true, "必须要求签名里带版本号，防止拿旧版本冒充新版本");
    assert!(u.get("dangerousInsecureTransportProtocol").is_none());
    assert!(u.get("dangerousAcceptInvalidCerts").is_none());
    for e in u["endpoints"].as_array().unwrap() {
        assert!(e.as_str().unwrap().starts_with("https://github.com/DreamlandMX/UninstallPro/"), "{e}");
    }
    assert!(!u["pubkey"].as_str().unwrap().is_empty());
}

#[test]
fn newer_version_downloads_and_verifies() {
    let k = keys();
    let payload = b"fake installer bytes".to_vec();
    let sig = sign(&k, &payload, "1.1.0");
    let a = run(&k, |p| vec![("/latest.json", latest("1.1.0", &sig, p)), ("/setup.exe", payload.clone())]);
    let u = check(&a).unwrap().expect("应该发现新版本");
    assert_eq!(u.version, "1.1.0");
    assert_eq!(u.body.as_deref(), Some("修复了几个问题"));
    assert_eq!(download(&u).unwrap(), payload);
}

#[test]
fn same_version_is_not_an_update() {
    let k = keys();
    let sig = sign(&k, b"x", "1.0.0");
    let a = run(&k, |p| vec![("/latest.json", latest("1.0.0", &sig, p)), ("/setup.exe", b"x".to_vec())]);
    assert!(check(&a).unwrap().is_none());
}

#[test]
fn tampered_installer_is_rejected() {
    let k = keys();
    let sig = sign(&k, b"genuine", "1.1.0");
    let a = run(&k, |p| vec![("/latest.json", latest("1.1.0", &sig, p)), ("/setup.exe", b"tampered".to_vec())]);
    let u = check(&a).unwrap().unwrap();
    assert!(download(&u).is_err(), "内容被改过，签名校验必须失败");
}

#[test]
fn other_key_is_rejected() {
    let k = keys();
    let other = keys();
    let sig = sign(&other, b"x", "1.1.0");
    let a = run(&k, |p| vec![("/latest.json", latest("1.1.0", &sig, p)), ("/setup.exe", b"x".to_vec())]);
    let u = check(&a).unwrap().unwrap();
    assert!(download(&u).is_err(), "不是我们的密钥签的，必须拒绝");
}

#[test]
fn old_signed_release_cannot_be_announced_as_new() {
    // 把旧版本的安装包和签名配上一个更高的版本号：签名里记的版本对不上，必须拒绝
    let k = keys();
    let sig = sign(&k, b"old", "0.9.0");
    let a = run(&k, |p| vec![("/latest.json", latest("1.1.0", &sig, p)), ("/setup.exe", b"old".to_vec())]);
    let u = check(&a).unwrap().unwrap();
    let e = download(&u).unwrap_err();
    assert!(e.to_lowercase().contains("version"), "{e}");
}
