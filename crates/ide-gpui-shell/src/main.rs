use gpui_kit::{component::label::Label, *};
use ide_gpui_shell::theme::IslandsTheme;

struct Shell;

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            // Frame grey, DESIGN.md / tokens.css --frame (light bg_frame)
            .bg(IslandsTheme::light().palette.bg_frame.hsla())
            .child(Label::new("OpenIDEA").font_family("Inter"))
    }
}

fn main() {
    gpui_kit::application().run(|cx: &mut App| {
        gpui_kit::init(cx);
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("OpenIDEA".into()), ..Default::default() }),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Shell)).expect("failed to open window");
    });
}
