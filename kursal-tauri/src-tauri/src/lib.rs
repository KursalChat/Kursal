use crate::deep_link::{DeepLinks, map_deep_links};
use clap::{Parser, Subcommand};
use kursal_cli::CLIArgs;
use kursal_core::sync::LockExt;
use tauri::{
    Manager,
    async_runtime::block_on,
    webview::{PermissionKind, PermissionResponse},
};
use tauri_plugin_deep_link::DeepLinkExt;

// avoiding "unused deps" in dev mode
#[cfg(all(dev, not(any(target_os = "android", target_os = "ios"))))]
use tauri_plugin_single_instance as _;
#[cfg(all(dev, not(any(target_os = "android", target_os = "ios"))))]
use tauri_plugin_window_state as _;

#[cfg(target_os = "android")]
pub mod android_ble;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod background;
pub mod benchmark;
pub mod cli_install;
pub mod commands;
pub mod core_event;
pub mod deep_link;
pub mod dialog_bridge;
pub mod dirs;
pub mod error;
pub mod file;
pub mod navigation_guard;
pub mod notices;
pub mod old_data;
pub mod outgoing_sweep;
pub mod share_intake;
pub mod startup;
#[cfg(test)]
mod tests;
pub mod update;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod window_menu;

#[derive(Parser, Default)]
#[command(version, about, long_about = None, author)]
#[command(propagate_version = true)]
struct Args {
    #[command(subcommand)]
    command: Option<Commands>,

    /// ID of the used database
    #[arg(long)]
    database_id: Option<String>,
    /// [UNSAFE!!] Will write the database encryption key in a file - MEANT FOR DEBUGGING!
    #[arg(long)]
    unsafe_write_key_to_file: bool,
}

#[derive(Subcommand)]
enum Commands {
    Cli(CLIArgs),
}

#[cfg(target_os = "macos")]
fn disable_automatic_text_substitutions() {
    use objc2_foundation::{NSString, NSUserDefaults};

    const KEYS: [&str; 6] = [
        "WebAutomaticQuoteSubstitutionEnabled",
        "WebAutomaticDashSubstitutionEnabled",
        "WebAutomaticTextReplacementEnabled",
        "NSAutomaticQuoteSubstitutionEnabled",
        "NSAutomaticDashSubstitutionEnabled",
        "NSAutomaticTextReplacementEnabled",
    ];

    let defaults = NSUserDefaults::standardUserDefaults();
    for key in KEYS {
        defaults.setBool_forKey(false, &NSString::from_str(key));
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // arch seems to... not render the app window lets say
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
            unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
        }
    }

    let args = match Args::try_parse() {
        Ok(mut args) => {
            if let Some(Commands::Cli(cli_args)) = args.command.take() {
                if let Err(err) = block_on(kursal_cli::run(
                    cli_args.config,
                    cli_args.validate,
                    cli_args.default_config,
                    cli_args.tui,
                )) {
                    eprintln!("{err}");
                    std::process::exit(1);
                }

                return;
            }

            args
        }
        Err(e) => match e.kind() {
            clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion => {
                e.exit()
            }
            _ => Args::default(),
        },
    };

    #[cfg(target_os = "macos")]
    disable_automatic_text_substitutions();

    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default();

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        #[allow(unused_mut)]
        let mut autostart = tauri_plugin_autostart::Builder::new();

        #[cfg(target_os = "macos")]
        {
            autostart =
                autostart.macos_launcher(tauri_plugin_autostart::MacosLauncher::AppleScript);
        }

        builder = builder
            .manage(background::BackgroundState::default())
            .plugin(autostart.build())
            .on_window_event(|window, event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    use std::sync::atomic::Ordering;
                    use tauri::Manager;
                    let app = window.app_handle();
                    let (bg_en, eq) = app
                        .try_state::<crate::background::BackgroundState>()
                        .map(|s| {
                            (
                                s.background_enabled.load(Ordering::Relaxed),
                                s.explicit_quit.load(Ordering::Relaxed),
                            )
                        })
                        .unwrap_or((false, false));

                    if !eq && crate::background::request_close_confirmation(app, true) {
                        api.prevent_close();
                    } else if bg_en && !eq {
                        api.prevent_close();
                        let _ = window.hide();
                    } else {
                        crate::background::request_quit(app);
                    }
                }
            });
    }

    #[cfg(not(any(target_os = "android", target_os = "ios", dev)))]
    {
        builder = builder
            .plugin(tauri_plugin_updater::Builder::new().build())
            .plugin(
                tauri_plugin_window_state::Builder::new()
                    .with_state_flags(
                        tauri_plugin_window_state::StateFlags::SIZE
                            | tauri_plugin_window_state::StateFlags::POSITION
                            | tauri_plugin_window_state::StateFlags::MAXIMIZED
                            | tauri_plugin_window_state::StateFlags::FULLSCREEN,
                    )
                    .build(),
            )
            .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
                let _ = background::show_or_create_main(app);

                let urls: Vec<tauri::Url> = args
                    .iter()
                    .filter_map(|arg| tauri::Url::parse(arg).ok())
                    .filter(|url| url.scheme() == "kursal")
                    .collect();

                if !urls.is_empty()
                    && let Err(err) = deep_link::deep_link_handler(app, map_deep_links(urls))
                {
                    log::error!("Error while handling deep linking: {err}");
                }
            }));
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        builder = builder
            .plugin(tauri_plugin_haptics::init())
            .plugin(tauri_plugin_barcode_scanner::init())
            .plugin(tauri_plugin_biometric::init());
    }

    #[cfg(any(
        target_os = "android",
        target_os = "ios",
        target_os = "macos",
        target_os = "windows"
    ))]
    {
        builder = builder.plugin(tauri_plugin_sharekit::init())
    }

    builder
        .manage(startup::Startup::new(
            args.database_id,
            args.unsafe_write_key_to_file,
        ))
        .manage(notices::Notices::default())
        .manage(DeepLinks::default())
        .manage(commands::NodeStatsState::default())
        .plugin(navigation_guard::init())
        .on_permission_request(|_, kind| match kind {
            PermissionKind::Microphone
            | PermissionKind::Camera
            | PermissionKind::DisplayCapture => PermissionResponse::Deny,
            _ => PermissionResponse::Default,
        })
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            if let Err(err) = window_menu::setup(app) {
                eprintln!("Could not set up the window menu: {err}");
            }

            match app.deep_link().get_current() {
                Ok(urls) => app
                    .state::<DeepLinks>()
                    .0
                    .lock_recover()
                    .pending
                    .extend(urls.map(map_deep_links).unwrap_or_default()),
                Err(err) => eprintln!("Could not read the links Kursal was opened with: {err}"),
            }

            let handle = app.handle().clone();
            app.deep_link().on_open_url(move |event| {
                if let Err(err) =
                    deep_link::deep_link_handler(&handle, map_deep_links(event.urls()))
                {
                    log::error!("Error while handling deep linking: {err}");
                }
            });

            startup::begin(app.handle());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::generate_otp,
            commands::publish_otp,
            commands::fetch_otp,
            commands::check_otp_words,
            commands::get_ltc_status,
            commands::create_ltc,
            commands::update_ltc_limits,
            commands::export_ltc,
            commands::set_ltc_follow_rotations,
            commands::republish_ltc_pointer,
            commands::revoke_ltc,
            commands::import_ltc,
            commands::start_nearby,
            commands::stop_nearby,
            commands::get_nearby_peers,
            commands::connect_nearby,
            commands::accept_nearby,
            commands::decline_nearby,
            commands::get_contacts,
            commands::remove_contact,
            commands::send_text,
            commands::start_call,
            commands::accept_call,
            commands::decline_call,
            commands::hangup,
            commands::start_video,
            commands::stop_video,
            commands::request_video_keyframe,
            commands::video_rx_channel,
            commands::log_frontend,
            commands::set_mute,
            commands::set_deafen,
            commands::set_speaker,
            commands::prefer_speaker,
            commands::set_audio_device,
            commands::list_audio_devices,
            commands::send_typing_indicator,
            commands::send_read_receipts,
            commands::get_messages,
            commands::get_messages_after,
            commands::get_messages_around,
            commands::get_file_messages,
            commands::search_messages,
            commands::search_messages_global,
            commands::delete_local_message,
            commands::retry_message,
            commands::get_unread_summary,
            commands::mark_contact_read,
            commands::mark_contact_unread,
            commands::set_contact_marked_unread,
            commands::get_delayed_unseen,
            commands::set_delayed_unseen,
            commands::get_pending_sync,
            commands::get_security_code,
            commands::confirm_security_code,
            commands::set_contact_blocked,
            commands::rotate_peer_id,
            commands::get_local_peer_id,
            commands::get_local_user_id_hex,
            commands::get_local_user_profile,
            commands::set_local_user_avatar,
            commands::broadcast_profile,
            commands::share_profile,
            commands::check_for_updates,
            commands::open_log_folder,
            commands::open_files_folder,
            commands::delete_message_for_everyone,
            commands::edit_message,
            commands::pin_message,
            commands::get_pinned_messages,
            commands::add_reaction,
            commands::remove_reaction,
            commands::accept_file_offer,
            commands::send_file_offer,
            commands::create_outgoing_pending_path,
            commands::cancel_file_transfer,
            commands::paths_exist,
            commands::take_pending_shares,
            commands::discard_pending_share,
            commands::flush_offline,
            commands::sync_offline_now,
            //
            commands::export_backup,
            commands::import_backup,
            commands::get_updater_enabled,
            commands::set_updater_enabled,
            commands::get_update_channel,
            commands::set_update_channel,
            commands::get_background_mode,
            commands::set_background_mode,
            commands::set_busy_state,
            commands::set_tray_unread,
            commands::close_to_background,
            commands::close_force_quit,
            commands::set_close_explainer_pending,
            commands::set_notification_preview,
            commands::set_notification_dnd,
            commands::set_contact_muted,
            commands::set_contact_alias,
            commands::get_contact_meta,
            commands::get_read_receipts_enabled,
            commands::set_read_receipts_enabled,
            commands::get_storage_usage,
            commands::resolve_download_path,
            commands::available_space,
            commands::get_auto_download_config,
            commands::set_auto_download_config,
            commands::get_auto_accept_config,
            commands::set_auto_accept_config,
            commands::list_shared_files,
            commands::revoke_shared_file,
            commands::revoke_shared_files_bulk,
            commands::get_nearby_share_enabled,
            commands::set_nearby_share_enabled,
            commands::get_relay_config,
            commands::set_relay_config,
            commands::get_nodes,
            commands::add_custom_node,
            commands::remove_custom_node,
            commands::dial_address,
            commands::get_network_status,
            commands::get_node_stats,
            commands::start_node_stats,
            commands::stop_node_stats,
            commands::get_listening_port,
            commands::set_listening_port,
            commands::get_local_api_config,
            commands::set_local_api_config,
            commands::generate_local_api_token,
            commands::get_cli_install_status,
            commands::set_cli_installed,
            commands::delete_all_local_data,
            commands::clear_message_history,
            commands::get_peer_rotation_interval,
            commands::set_peer_rotation_interval,
            commands::get_typing_indicators_enabled,
            commands::set_typing_indicators_enabled,
            commands::get_ui_state,
            commands::set_ui_state,
            commands::get_call_sample_rate,
            commands::set_call_sample_rate,
            commands::list_cameras,
            commands::set_camera,
            commands::refresh_camera_rotation,
            commands::request_local_keyframe,
            commands::video_tx_channel,
            commands::request_media_permission,
            commands::start_audio_test,
            commands::stop_audio_test,
            commands::start_camera_test,
            commands::stop_camera_test,
            commands::get_video_quality,
            commands::set_video_quality,
            commands::frontend_ready,
            commands::restart_app,
            notices::notices_ready,
            startup::startup_state,
            startup::retry_startup,
            startup::start_over_folder,
            startup::start_over,
            dialog_bridge::dialog_respond,
            dialog_bridge::run_startup_dialogs,
            //
            benchmark::run_benchmark,
            benchmark::list_benchmarks,
            benchmark::cancel_benchmark,
            benchmark::is_benchmark_running,
        ])
        .build(tauri::generate_context!())
        .expect("error while building application")
        .run(|_app, _event| {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                use crate::background::BackgroundState;
                use std::sync::atomic::Ordering;
                use tauri::Manager;

                if let tauri::RunEvent::ExitRequested { api, code, .. } = &_event {
                    let bg = _app.state::<BackgroundState>();
                    if code.is_none()
                        && (bg.background_enabled.load(Ordering::Relaxed)
                            || bg.quit_when_idle.load(Ordering::Relaxed))
                        && !bg.explicit_quit.load(Ordering::Relaxed)
                    {
                        api.prevent_exit();
                    }
                }
            }

            #[cfg(target_os = "macos")]
            {
                if let tauri::RunEvent::Reopen { .. } = _event {
                    let _ = background::show_or_create_main(_app);
                }

                if let tauri::RunEvent::Opened { urls } = _event {
                    use crate::file::open_files;

                    let files: Vec<(String, String)> = urls
                        .iter()
                        .filter_map(|url| url.to_file_path().ok())
                        .filter_map(|p| {
                            let name = p.file_name()?.to_string_lossy().to_string();
                            let path = p.to_string_lossy().to_string();
                            Some((path, name))
                        })
                        .collect();

                    if !files.is_empty() {
                        open_files(_app, files);
                    }
                }
            }
        });
}
