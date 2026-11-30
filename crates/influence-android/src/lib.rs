/// Native entry point called by miniquad's Android glue (`QuadNative.activityOnCreate`).
#[no_mangle]
pub extern "C" fn quad_main() {
    macroquad::Window::from_config(influence_app::window_conf(), influence_app::run_app());
}
