mod commands;
mod config;
mod crosscheck;
mod db;
mod order_source;
mod printer;
mod sheets;
mod somporn;
mod state;
mod sync;

use state::AppState;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            tauri::async_runtime::block_on(async move {
                let app_data_dir = handle.path().app_data_dir()
                    .expect("resolve app_data_dir");
                std::fs::create_dir_all(&app_data_dir).ok();
                let db_path = app_data_dir.join("pos.sqlite");
                let pool = db::pool::init_pool(&db_path).await
                    .expect("init sqlite pool");
                let state = AppState::new(app_data_dir, pool).await;
                handle.manage(state);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::config::load_config,
            commands::config::save_config,
            commands::printer::test_printer,
            commands::printer::check_printer_status,
            commands::printer::print_receipt,
            commands::sync::test_sheets_connection,
            commands::somporn::test_somporn_connection,
            commands::somporn::list_somporn_batches,
            commands::somporn::preview_somporn_sync,
            commands::somporn::apply_somporn_sync,
            crosscheck::command::run_cross_check,
            commands::sync::sync_week,
            commands::sync::apply_sync,
            commands::sync::ignore_sync_menu,
            commands::sync::ignore_sync_row,
            commands::catalog::search_products,
            commands::catalog::search_customers,
            commands::orders::list_orders,
            commands::orders::get_order,
            commands::orders::print_order,
            commands::orders::update_order,
            commands::orders::set_order_open_amount,
            commands::orders::set_order_receipt_only,
            commands::orders::delete_order,
            commands::orders::merge_orders,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
