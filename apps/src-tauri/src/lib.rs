use tauri::Manager;

#[cfg(all(test, windows, target_env = "gnu"))]
#[link(name = "resource")]
extern "C" {}

#[cfg(all(windows, feature = "extensions"))]
mod agent;
#[cfg(all(windows, feature = "extensions"))]
mod bot_export;
#[cfg(all(windows, feature = "extensions"))]
mod bot_files;
#[cfg(all(windows, feature = "extensions"))]
mod browser_report;
#[cfg(all(windows, feature = "extensions"))]
mod context_planner;
#[cfg(feature = "extensions")]
mod extensions;
mod library;
#[cfg(all(windows, feature = "extensions"))]
mod manual_memory;
mod memory;
#[cfg(feature = "extensions")]
mod models;
#[cfg(feature = "models-candidate")]
mod models_host;
mod notes;
mod platform;
#[cfg(all(windows, feature = "extensions"))]
mod registered_summary;
#[cfg(all(windows, feature = "extensions"))]
mod schedules;
#[cfg(all(windows, feature = "extensions"))]
mod script_draft;
mod settings;
mod storage;
pub mod task_store;
#[cfg(all(windows, feature = "extensions"))]
mod text_limits;
#[cfg(feature = "extensions")]
mod transport;
mod updates;
#[cfg(feature = "extensions")]
mod validation;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(windows)]
    let builder = builder.plugin(
        tauri::plugin::Builder::<tauri::Wry, ()>::new("workspace-navigation")
            .on_navigation(|_, url| {
                url.origin().ascii_serialization() == platform::main_origin()
                    || url.as_str() == "about:blank"
            })
            .build(),
    );
    #[cfg(feature = "extensions")]
    let builder = builder
        .manage(extensions::ReleasePlugins::default())
        .register_uri_scheme_protocol("msa-plugin", |context, request| {
            extensions::assets::release_asset(context.app_handle(), request)
        });
    builder
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            platform::show(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_log::Builder::new().build())
        .manage(updates::PendingUpdate::default())
        .setup(|app| {
            if app.config().plugins.0.contains_key("updater") {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
            }
            #[cfg(feature = "models-candidate")]
            app.manage(models_host::ModelsHost::default());
            app.manage(settings::initialize(app.handle())?);
            let store = task_store::TaskStore::in_app_data(app.path().app_data_dir()?);
            store.pause_interrupted().map_err(std::io::Error::other)?;
            app.manage(store);
            #[cfg(all(windows, feature = "extensions"))]
            {
                schedules::start(app.handle().clone());
                app.manage(agent::Tasks::default());
                app.manage(bot_files::Service::default());
            }
            #[cfg(windows)]
            if let Err(error) = platform::install_tray(app.handle()) {
                eprintln!("Tray unavailable: {error}");
            }
            Ok(())
        })
        .invoke_handler(|invoke| {
            if invoke.message.webview().label() != "main" {
                return false;
            }
            // WebView2 sends the main origin with IPC in development and installed builds.
            // Sandboxed plugin frames have an opaque origin and use only their MessagePort.
            #[cfg(windows)]
            if invoke
                .message
                .headers()
                .get("origin")
                .and_then(|v| v.to_str().ok())
                != Some(platform::main_origin())
            {
                return false;
            }
            #[cfg(feature = "extensions")]
            if invoke.message.command().starts_with("release_")
                || invoke.message.command().starts_with("chat_")
            {
                let handle: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
                    models::keys::chat_key,
                    extensions::actions::chat_request,
                    extensions::actions::chat_stream,
                    extensions::actions::chat_cancel,
                    #[cfg(windows)]
                    bot_files::chat_file_policy,
                    #[cfg(windows)]
                    bot_files::chat_choose_file_root,
                    #[cfg(windows)]
                    agent::chat_registered_text,
                    #[cfg(windows)]
                    agent::chat_text_consultation,
                    #[cfg(windows)]
                    browser_report::chat_read_queue_report,
                    #[cfg(windows)]
                    browser_report::browser_page::chat_read_page_snapshot,
                    #[cfg(windows)]
                    agent::chat_prompt_proposal,
                    #[cfg(windows)]
                    schedules::chat_schedule,
                    #[cfg(windows)]
                    agent::chat_export_activity,
                    bot_export::chat_preview_bot_export,
                    script_draft::chat_read_script_draft,
                    script_draft::chat_save_script_draft,
                    text_limits::chat_text_limits,
                    bot_export::chat_save_bot_export,
                    #[cfg(windows)]
                    agent::chat_task_activity,
                    agent::chat_task_run_details,
                    agent::chat_open_save_requests,
                    #[cfg(windows)]
                    agent::chat_registered_status,
                    #[cfg(windows)]
                    agent::chat_request_save,
                    #[cfg(windows)]
                    agent::chat_save_call,
                    #[cfg(windows)]
                    agent::chat_resolve_save,
                    #[cfg(windows)]
                    agent::chat_registered_recover,
                    #[cfg(windows)]
                    agent::chat_recovery_detail,
                    #[cfg(windows)]
                    agent::chat_acknowledge_result,
                    #[cfg(windows)]
                    agent::chat_displayed_turns,
                    #[cfg(windows)]
                    agent::chat_registered_update,
                    #[cfg(windows)]
                    bot_files::chat_register_new_bot,
                    #[cfg(windows)]
                    bot_files::skill_review::chat_save_skill_draft,
                    #[cfg(windows)]
                    bot_files::skill_review::chat_open_skill_candidate,
                    #[cfg(windows)]
                    bot_files::skill_review::chat_review_skill,
                    #[cfg(windows)]
                    bot_files::skill_review::chat_latest_skill_versions,
                    #[cfg(windows)]
                    bot_files::skill_review::chat_open_skill_version,
                    #[cfg(windows)]
                    bot_files::skill_review::chat_task_skill_choices,
                    #[cfg(windows)]
                    bot_files::skill_review::chat_skill_history,
                    #[cfg(windows)]
                    bot_files::skill_review::chat_restore_skill_version,
                    #[cfg(windows)]
                    bot_files::skill_review::chat_copy_skill_to_draft,
                    bot_files::chat_edit_dependency_mode,
                    #[cfg(windows)]
                    bot_files::chat_register_sibling,
                    #[cfg(windows)]
                    manual_memory::chat_manual_bot_memory,
                    #[cfg(windows)]
                    manual_memory::delivery::chat_memory_delivery,
                    #[cfg(windows)]
                    manual_memory::extraction::chat_memory_extraction_settings,
                    #[cfg(windows)]
                    manual_memory::embeddings::chat_search_bot_memory,
                    #[cfg(windows)]
                    bot_files::chat_save_file_policy,
                    #[cfg(windows)]
                    bot_files::chat_decide_file_approval,
                    #[cfg(windows)]
                    context_planner::chat_plan_compaction,
                    #[cfg(windows)]
                    registered_summary::chat_registered_summary,
                    extensions::actions::chat_image_store,
                    extensions::actions::chat_image_preview,
                    extensions::release_offers,
                    extensions::release_current,
                    extensions::release_install,
                    extensions::release_enable,
                    extensions::release_remove,
                    extensions::actions::release_model_request,
                    extensions::actions::release_image_store,
                    extensions::actions::release_image_preview,
                ];
                return handle(invoke);
            }
            #[cfg(feature = "models-candidate")]
            if invoke.message.command().starts_with("plugin_models_") {
                return models_host::handle(invoke);
            }
            let handle: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
                platform::close_window,
                memory::read_memory,
                memory::write_memory,
                notes::list_library,
                notes::create_folder,
                notes::move_folder,
                notes::rename_folder,
                notes::trash_folder,
                notes::rename_note,
                notes::create_note,
                notes::read_note,
                notes::save_note,
                notes::delete_note,
                settings::get_notes_root,
                settings::pick_notes_root,
                settings::set_notes_root,
                updates::updates_enabled,
                updates::check_update,
                updates::download_update,
                updates::install_update,
            ];
            handle(invoke)
        })
        .build(tauri::generate_context!())
        .expect("Tauri application failed")
        .run(|_app, _event| {
            #[cfg(all(windows, feature = "extensions"))]
            if matches!(_event, tauri::RunEvent::Exit) {
                _app.state::<agent::Tasks>().shutdown();
            }
        });
}
