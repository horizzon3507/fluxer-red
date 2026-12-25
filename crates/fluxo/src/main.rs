use rune::{AppSpec, Cx, El, col, text};
use rune_kit::Kit;

struct State;

fn view(_: &State, cx: &mut Cx<State>) -> El {
    let k = Kit::neutral(cx.system_dark());
    col()
        .key("window")
        .w_full()
        .h_full()
        .center()
        .gap(4.0)
        .fill(k.c.page)
        .child(
            text("Fluxo")
                .key("title")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            text("Um cliente para o Fluxer")
                .key("subtitle")
                .font(k.ty.body)
                .color(k.c.text_muted),
        )
}

fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        min_size: Some((360.0, 480.0)),
        scenes: &[("start", |_| {})],
        ..AppSpec::new("Fluxo", (1080.0, 720.0), || State, view)
    }
}

fn main() {
    rune::prewarm_gpu();
    rune::App::new(spec()).run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn the_first_screen_reaches_assistive_technology() {
        for dark in [false, true] {
            let mut rt = Runtime::new(State, view, (1080.0, 720.0), Env::new(dark, 2.0));
            rt.frame(0.0);
            assert!(rt.accessibility_json().to_string().contains("Fluxo"));
        }
    }
}
