fn window_conf() -> macroquad::window::Conf {
    influence_app::window_conf()
}

#[macroquad::main(window_conf)]
async fn main() {
    influence_app::run_app().await;
}
