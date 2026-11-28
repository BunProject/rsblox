use android_activity::AndroidApp;

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("rsblox")
            .with_max_level(log::LevelFilter::Info),
    );
    match android_native_keyring_store::Store::new() {
        Ok(store) => keyring_core::set_default_store(store),
        Err(_) => log::warn!("Android credential storage is unavailable"),
    }
    let activity = app.clone();
    let options = eframe::NativeOptions {
        persistence_path: app.internal_data_path().map(|path| path.join("state.ron")),
        android_app: Some(app),
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default().with_title("rsblox"),
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        "rsblox",
        options,
        Box::new(move |cc| {
            let options = crate::LaunchOptions { android_app: Some(activity), ..Default::default() };
            Ok(Box::new(crate::ClientApp::from_creation_context(cc, options)))
        }),
    ) {
        log::error!("Could not start rsblox: {error}");
    }
}
