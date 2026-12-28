pub mod audio;
mod capture;
pub mod devices;
mod monitor;
mod playback;
mod project;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(capture::Recorder::default())
        .manage(std::sync::Arc::new(monitor::Monitor::default()))
        .manage(devices::InputGain::default())
        .manage(playback::Player::default())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            project::create_project,
            project::open_project,
            project::preview_csv,
            project::import_csv,
            project::preview_list,
            project::discover_csv,
            project::register_csv,
            project::set_mapping,
            project::generate_cue_ids,
            project::list_cues,
            project::set_cue_overrides,
            project::set_cue_skipped,
            project::set_take_selection,
            project::clear_take_warnings,
            project::set_take_edit,
            project::set_take_suffix,
            project::set_silence_threshold,
            project::analyse_take,
            project::check_take_files,
            project::delete_take,
            project::preview_export,
            project::preview_export_cues,
            project::export_takes,
            project::export_selected_cues,
            project::preview_move_takes,
            project::move_takes,
            project::preview_cleanup,
            project::purge_exports,
            devices::list_audio_devices,
            devices::get_audio_settings,
            devices::set_audio_settings,
            devices::set_input_gain,
            capture::start_recording,
            capture::transition_recording,
            capture::recording_status,
            monitor::start_input_monitor,
            monitor::stop_input_monitor,
            monitor::input_monitor_status,
            capture::retry_pending_take,
            capture::discard_pending_take,
            playback::play_take,
            playback::stop_playback,
            playback::playback_status
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
