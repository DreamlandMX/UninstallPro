#[macro_use]
mod i18n;
mod applog;
mod autoruns;
mod browser_ext;
mod cleanup;
mod e2e;
mod perf;
mod commands;
mod commands_update;
mod diskscan;
mod elevation;
mod footprint;
mod inventory;
mod junk;
mod leftovers;
mod links;
mod names;
mod registry;
mod safety;
mod shell_launch;
mod space;
mod trace;
mod uninstall;
mod webview;
mod winget;
mod export;
mod cli;
mod xlock;

pub use cli::cli_main;

/// 用到注册表测试键的测试一个一个跑，免得互相删掉对方的键
#[cfg(test)]
pub static TEST_REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 界面打开后由前端用 set_language 改成用户选的语言；在那之前先跟随系统
    i18n::set_en(i18n::system_is_en());
    // 窗口版不处理命令行参数：提示改用命令行版，然后照常打开窗口
    if std::env::args().skip(1).any(|a| a.starts_with("--") || a == "/?") {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
        use windows::core::{HSTRING, w};
        let text = HSTRING::from(i18n::tr(
            "命令行请用 UninstallPro-cli.exe（和 UninstallPro 装在同一个文件夹）。\n\n例如：UninstallPro-cli --help\n\n现在照常打开窗口。",
            "For the command line, use UninstallPro-cli.exe (in the same folder as UninstallPro).\n\nFor example: UninstallPro-cli --help\n\nThe window will now open as usual.",
        ));
        unsafe {
            MessageBoxW(
                None,
                &text,
                w!("UninstallPro"),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }
    applog::init("gui");
    if !webview::ensure() {
        return;
    }
    tauri::Builder::default()
        // 必须第一个注册：再次启动时把已经开着的窗口调到前面，然后新进程退出
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            use tauri::Manager;
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(commands::State::default())
        .manage(commands::Stage2::default())
        .manage(commands::Stage3::default())
        .manage(commands::Stage4::default())
        .manage(commands::Stage5::default())
        .manage(commands::StageJunk::default())
        .manage(commands::Stage6::default())
        .manage(commands::StageDisk::default())
        .manage(commands::StageWinget::default())
        .manage(commands::StageTrace::default())
        .setup(|app| {
            // 把「界面正在卸载 / 追踪」同步成系统对象，命令行据此避让
            let h = app.handle().clone();
            std::thread::spawn(move || loop {
                xlock::set_gui_busy(commands::gui_busy(&h));
                std::thread::sleep(std::time::Duration::from_millis(300));
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::set_language,
            commands::log_frontend,
            commands::log_file,
            commands_update::app_update_check,
            commands_update::app_update_install,
            commands::list_programs,
            commands::load_icons,
            commands::load_last_used,
            commands::scan_footprints,
            commands::get_footprints,
            commands::load_link_summary,
            commands::get_details,
            commands::begin_uninstall,
            commands::create_restore_point,
            commands::run_uninstaller,
            commands::stop_waiting,
            commands::still_registered,
            commands::scan_leftovers,
            commands::clean_leftovers,
            commands::end_uninstall,
            commands::begin_batch,
            commands::batch_restore_point,
            commands::run_batch,
            commands::stop_batch,
            commands::scan_batch_leftovers,
            commands::clean_batch,
            commands::end_batch,
            commands::list_history,
            commands::undo_history,
            commands::reboot_delete,
            commands::scan_registry,
            commands::clean_registry,
            commands::export_registry,
            commands::reg_preview,
            commands::space_summary,
            commands::list_space_items,
            commands::clean_space,
            commands::scan_junk,
            commands::clean_junk,
            commands::list_autoruns,
            commands::set_autorun_enabled,
            commands::scan_orphan_links,
            commands::clean_orphan_links,
            commands::list_drives,
            commands::start_disk_scan,
            commands::cancel_disk_scan,
            commands::disk_overview,
            commands::disk_children,
            commands::disk_top_files,
            commands::disk_by_type,
            commands::recycle_path,
            commands::list_processes,
            commands::resolve_forced,
            commands::begin_forced,
            commands::stop_program_processes,
            commands::program_processes,
            commands::pick_path,
            commands::winget_info,
            commands::check_updates,
            commands::upgrade_package,
            commands::list_extensions,
            commands::open_extension_page,
            commands::remove_ext_policy,
            commands::scan_suspects,
            commands::open_url_as_user,
            commands::pick_installer,
            commands::trace_begin,
            commands::trace_run,
            commands::trace_done_early,
            commands::trace_cancel,
            commands::trace_finish,
            commands::trace_save,
            commands::list_traces,
            commands::export_programs,
            commands::cli_hint,
            commands::dismiss_cli_hint,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
