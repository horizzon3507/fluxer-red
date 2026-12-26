//! The screens before the person is in, and while the first connection opens.

use rune::{Align, Color, El, Shape, TextStyle, Tx, canvas, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Callout, ControlSize, CopyButton, Kit, Spinner};

use crate::{
    app::State,
    session::{Event, Link, Problem, Session},
};

pub fn view(s: &State, k: &Kit, width: f32, height: f32) -> El {
    let mobile = width < 640.;
    let split = width >= 896.;
    let form_width = if mobile {
        (width - 48.).min(448.)
    } else {
        430.
    };
    // Keep the focus path window/surface/panel/card stable across resizes.
    let form = col()
        .key("panel")
        .w(if split { 510. } else { form_width })
        .center()
        .child(form(s, k, form_width));
    let ink = if k.dark {
        Color::srgb(0xf4f4f6)
    } else {
        k.c.text_base
    };
    let window = sky(width, height, k.dark);
    if mobile {
        return window.child(
            col()
                .key("surface")
                .w_full()
                .items_center()
                .py(32.)
                .gap(32.)
                .child(wordmark(32., ink))
                .child(form),
        );
    }
    let border = ink.alpha(if k.dark { 0.08 } else { 0.15 });
    let card = if split {
        row()
            .size(800., 448.)
            .center()
            .child(
                col()
                    .key("brand")
                    .w(287.)
                    .center()
                    .gap(24.)
                    .child(logo(128.))
                    .child(wordmark(32., ink)),
            )
            .child(el().size(1., 446.).fill(k.c.text_muted.alpha(0.15)))
            .child(form)
    } else {
        col()
            .w(512.)
            .items_center()
            .py(40.)
            .gap(22.)
            .child(
                row()
                    .key("brand")
                    .center()
                    .gap(10.)
                    .child(logo(28.))
                    .child(wordmark(24., ink)),
            )
            .child(form)
    };
    window.center().child(
        card.key("surface")
            .radius(8.)
            .fill(k.c.page)
            .border(1., border)
            .shadow(16., 36., Color::BLACK.alpha(0.32)),
    )
}

// SVG paths from the Fluxer auth brand panel (https://fluxer.com/login).
fn logo(size: f32) -> El {
    canvas(
        Shape::new()
            .view_box(512., 512.)
            .fill_svg(include_str!("../assets/fluxer-waves.path"), Color::WHITE),
    )
    .size(size, size)
    .radius(size / 2.)
    .fill(Color::srgb(0x4641d9))
}

fn wordmark(height: f32, ink: Color) -> El {
    canvas(
        Shape::new()
            .view_box(1374., 366.)
            .fill_svg(include_str!("../assets/fluxer-wordmark.path"), ink),
    )
    .key("wordmark")
    .size(height * 1374. / 366., height)
    .role("img")
    .label("Fluxer")
}

fn sky(width: f32, height: f32, dark: bool) -> El {
    let sky = col().key("window").w_full().h_full();
    if !dark {
        return sky.gradient(Color::srgb(0xf4f4ff), Color::srgb(0xdedcf8));
    }
    let mut stars = Shape::new().view_box(width, height);
    // Positions in viewport percentages, as in Fluxer's SpaceBackground.
    #[rustfmt::skip]
    const SMALL: &[(u8,u8)] = &[
        (4, 12), (9, 68), (11, 88), (14, 28), (21, 15), (24, 34),
        (26, 53), (33, 7), (35, 38), (39, 66), (46, 48), (48, 82),
        (53, 24), (58, 92), (64, 31), (68, 18), (71, 86), (73, 47),
        (87, 78), (91, 64), (7, 36), (16, 80), (19, 66), (32, 20),
        (37, 90), (51, 14), (57, 33), (72, 86), (84, 25), (96, 56),
    ];
    #[rustfmt::skip]
    const LARGE: &[(u8,u8)] = &[
        (6, 8), (18, 58), (29, 74), (42, 9), (61, 62), (81, 11),
        (9, 42), (27, 24), (45, 70), (66, 52), (89, 46),
    ];
    let color = Color::srgb(0xeee8ff).alpha(0.32);
    for (size, points) in [(1., SMALL), (3., LARGE)] {
        for &(x, y) in points {
            let x = width * f32::from(x) / 100.;
            let y = height * f32::from(y) / 100.;
            stars = stars.rounded_rect([x, y, size, size], size / 2., color);
        }
    }
    sky.gradient(Color::srgb(0x05040d), Color::srgb(0x0d0a1c))
        .child(
            canvas(stars)
                .absolute(0., 0.)
                .size(width, height)
                .a11y_hidden(),
        )
}

fn form(s: &State, k: &Kit, width: f32) -> El {
    let card = col().key("card").w(width).gap(18.);
    match &s.session {
        Session::Restoring { .. } => card.child(busy("Entrando na sua conta…", k)),
        Session::Unconfirmed => card
            .child(heading(
                "Sem conexão com o Fluxer",
                "Sua conta continua salva neste computador. Confira a internet e tente de novo.",
                k,
            ))
            .child(primary("Tentar de novo", Event::Retry, k).key("retry"))
            .child(quiet("Entrar com outra conta", Event::SignIn, k).key("sign-in")),
        Session::SignedOut { problem } => {
            let mut card = card.child(heading(
                "Entrar ou criar uma conta",
                "Confirme a entrada no navegador.\nO fluxer-red nunca pede sua senha.",
                k,
            ));
            if let Some(problem) = problem {
                let (title, detail) = explain(*problem);
                card = card.child(
                    Callout::warning()
                        .title(title)
                        .description(detail)
                        .build(k)
                        .key("problem"),
                );
            }
            card.child(primary("Entrar pelo navegador", Event::SignIn, k).key("sign-in"))
        }
        Session::Starting { .. } => card
            .child(busy("Pedindo um código ao Fluxer…", k))
            .child(quiet("Cancelar", Event::Cancel, k).key("cancel")),
        Session::Waiting { code, page, .. } => {
            let again = page.clone();
            card.child(heading(
                "Confirme no navegador",
                "Confira se o navegador mostra este mesmo código e aprove a entrada.",
                k,
            ))
            .child(
                col()
                    .key("code-box")
                    .w_full()
                    .items_center()
                    .py(16.0)
                    .radius(8.)
                    .fill(k.c.layer_02)
                    .border(1.0, k.c.border_base)
                    .child(
                        text(code.clone())
                            .key("code")
                            .font(
                                TextStyle {
                                    size: 24.0,
                                    ..k.ty.mono
                                }
                                .lh(32.0),
                            )
                            .color(k.c.text_base)
                            .selectable(true),
                    ),
            )
            .child(
                row()
                    .key("browser")
                    .w_full()
                    .gap(8.0)
                    .child(
                        Button::new("Abrir de novo")
                            .control_size(ControlSize::Large)
                            .on_press(move |_: &mut State, tx: &mut Tx| {
                                let _ = tx.open_url_redacted(&again);
                            })
                            .build(k)
                            .key("open")
                            .tab_always(true)
                            .focus_ring(2., 2., k.c.border_focus)
                            .h(36.)
                            .radius(8.)
                            .grow(1.0),
                    )
                    .child(
                        CopyButton::new(page.clone())
                            .control_size(ControlSize::Large)
                            .show_label(true)
                            .label("Copiar link")
                            .copied_label("Link copiado")
                            .bind(&s.copied, |s: &mut State| &mut s.copied)
                            .build(k)
                            .key("copy")
                            .tab_always(true)
                            .focus_ring(2., 2., k.c.border_focus)
                            .h(36.)
                            .radius(8.)
                            .grow(1.0),
                    ),
            )
            .child(quiet("Cancelar", Event::Cancel, k).key("cancel"))
        }
        Session::SignedIn { account, link, .. } => {
            let mut card = card
                .child(heading(
                    &format!("Olá, {}", account.user.display_name()),
                    &format!("Você entrou como @{}.", account.user.username),
                    k,
                ))
                .child(if *link == Link::Outdated {
                    outdated(k)
                } else {
                    busy("Conectando ao Fluxer…", k)
                });
            if !account.saved {
                card = card.child(unsaved(k));
            }
            card.child(quiet("Sair", Event::SignOut, k).key("sign-out"))
        }
    }
}

fn outdated(k: &Kit) -> El {
    Callout::warning()
        .title("Esta versão do fluxer-red é antiga")
        .description("O Fluxer não aceita mais esta versão. Atualize o fluxer-red para continuar.")
        .build(k)
        .key("outdated")
}

/// The keychain didn't take the login.
pub fn unsaved(k: &Kit) -> El {
    Callout::warning()
        .title("A entrada não foi salva")
        .description(
            "O chaveiro do sistema não respondeu. Você vai precisar entrar de novo na próxima vez.",
        )
        .build(k)
        .key("unsaved")
}

fn explain(problem: Problem) -> (&'static str, &'static str) {
    match problem {
        Problem::Offline => (
            "Sem conexão com o Fluxer",
            "Confira a internet e tente de novo.",
        ),
        Problem::Denied => (
            "A entrada foi recusada",
            "Alguém recusou o pedido no navegador. Se não foi você, troque a sua senha.",
        ),
        Problem::Expired => ("O código venceu", "Cada código vale 5 minutos. Peça outro."),
        Problem::Blocked => (
            "Muitas tentativas nesta rede",
            "O Fluxer bloqueou novas entradas por um tempo. Espere 15 minutos e tente de novo.",
        ),
        Problem::Revoked => (
            "Sua sessão terminou",
            "Ela foi encerrada em outro lugar. Entre de novo para continuar.",
        ),
        Problem::Server => (
            "O Fluxer não respondeu como esperado",
            "Pode ser um problema passageiro. Tente de novo daqui a pouco.",
        ),
    }
}

fn heading(title: &str, detail: &str, k: &Kit) -> El {
    col()
        .key("heading")
        .w_full()
        .gap(18.)
        .child(
            text(title.to_owned())
                .key("title")
                .role("heading")
                .font(
                    TextStyle {
                        size: k.ty.body.size * 1.25,
                        ..k.ty.ui_medium
                    }
                    .lh(k.ty.body.size * 1.875),
                )
                .color(k.c.text_base)
                .w_full()
                .align(Align::Center)
                .wrap(),
        )
        .child(
            text(detail.to_owned())
                .key("detail")
                .font(k.ty.body)
                .color(k.c.text_muted)
                .w_full()
                .align(Align::Center)
                .wrap(),
        )
}

pub fn busy(label: &str, k: &Kit) -> El {
    row()
        .key("busy")
        .w_full()
        .items_center()
        .justify_center()
        .gap(10.0)
        .child(Spinner::new().size(16.0).build(k).key("spinner"))
        .child(
            text(label.to_owned())
                .key("label")
                .font(k.ty.body)
                .color(k.c.text_muted),
        )
}

fn primary(label: &str, event: Event, k: &Kit) -> El {
    action(label, ButtonVariant::Contrast, event, k)
}

fn quiet(label: &str, event: Event, k: &Kit) -> El {
    action(label, ButtonVariant::Ghost, event, k)
}

fn action(label: &str, variant: ButtonVariant, event: Event, k: &Kit) -> El {
    let accent = k.c.text_accent;
    Button::new(label)
        .variant(variant)
        .skin_with(move |skin| {
            if variant == ButtonVariant::Contrast {
                skin.fill(Color::srgb(0x413cdd))
                    .sheen(None)
                    .shadows(vec![])
                    .ring(None)
                    .hover(Color::srgb(0x3833c2))
                    .pressed(Color::srgb(0x312ca9))
                    .ink(Color::WHITE)
            } else {
                skin.ink(accent)
            }
        })
        .control_size(ControlSize::Large)
        .on_press(move |s: &mut State, tx: &mut Tx| s.on(event.clone(), tx))
        .build(k)
        .radius(8.)
        .tab_always(true)
        .focus_ring(2., 2., k.c.border_focus)
        .h(36.)
        .w_full()
}
