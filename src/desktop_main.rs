fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Terminal Desktop")
            .with_app_id("com.carloshanauer.terminal-desktop")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 640.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Terminal Desktop",
        options,
        Box::new(|creation_context| {
            Ok(Box::new(terminal::TerminalDesktop::new(creation_context)))
        }),
    )
}
