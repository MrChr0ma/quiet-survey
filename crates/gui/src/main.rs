// Hides the extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    use eframe::egui;

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Quiet Survey")
            .with_inner_size([1280.0, 720.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "quiet-survey",
        options,
        Box::new(|cc| Ok(Box::new(gui::App::new(&cc.egui_ctx)))),
    )
}

/// In a browser, the game draws in the canvas of index.html.
#[cfg(target_arch = "wasm32")]
fn main() {
    use web_sys::HtmlCanvasElement;
    use web_sys::wasm_bindgen::JsCast;

    wasm_bindgen_futures::spawn_local(async {
        let Some(document) = web_sys::window().and_then(|window| window.document()) else {
            return;
        };
        let canvas = document
            .get_element_by_id("game")
            .and_then(|element| element.dyn_into::<HtmlCanvasElement>().ok());
        let Some(canvas) = canvas else {
            return;
        };
        let started = eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|cc| Ok(Box::new(gui::App::new(&cc.egui_ctx)))),
            )
            .await;
        if let Some(message) = document.get_element_by_id("message") {
            match started {
                Ok(()) => message.remove(),
                Err(_) => message.set_text_content(Some(
                    "The game could not start. It needs a browser with WebGL 2 or WebGPU.",
                )),
            }
        }
    });
}
