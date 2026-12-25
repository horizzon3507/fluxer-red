//! The screens before the person is in, and for now the one that says who is.

use rune::{El, TextStyle, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Callout, ControlSize, CopyButton, Kit, Spinner};

use crate::{
    app::State,
    session::{Event, Link, Problem, Session},
};

const WIDTH: f32 = 312.0;

pub fn view(s: &State, k: &Kit) -> El {
    let card = col().key("card").w(WIDTH).gap(20.0);
    let card = match &s.session {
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
                "Entre no Fluxer",
                "Você confirma a entrada no navegador. O Fluxo nunca pede a sua senha.",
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
                    .radius(k.radius.md)
                    .fill(k.c.bg_base)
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
                            .on_press(move |_: &mut State, tx: &mut Tx| {
                                let _ = tx.open_url_redacted(&again);
                            })
                            .build(k)
                            .key("open")
                            .grow(1.0),
                    )
                    .child(
                        CopyButton::new(page.clone())
                            .show_label(true)
                            .label("Copiar link")
                            .copied_label("Link copiado")
                            .bind(&s.copied, |s: &mut State| &mut s.copied)
                            .build(k)
                            .key("copy")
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
                .child(connection(link, k));
            if !account.saved {
                card = card.child(
                    Callout::warning()
                        .title("A entrada não foi salva")
                        .description(
                            "O chaveiro do sistema não respondeu. Você vai precisar entrar de novo na próxima vez.",
                        )
                        .build(k)
                        .key("unsaved"),
                );
            }
            card.child(quiet("Sair", Event::SignOut, k).key("sign-out"))
        }
    };
    col()
        .key("window")
        .w_full()
        .h_full()
        .center()
        .fill(k.c.page)
        .child(card)
}

fn connection(link: &Link, k: &Kit) -> El {
    let label = match link {
        Link::Connecting => return busy("Conectando ao Fluxer…", k),
        Link::Lost(_) => return busy("Sem conexão. Tentando de novo…", k),
        Link::Live(communities) => match communities.len() {
            0 => "Conectado. Você ainda não está em nenhuma comunidade.".to_owned(),
            1 => "Conectado, com 1 comunidade.".to_owned(),
            n => format!("Conectado, com {n} comunidades."),
        },
        Link::Outdated => {
            return Callout::warning()
                .title("Esta versão do Fluxo é antiga")
                .description(
                    "O Fluxer não aceita mais esta versão. Atualize o Fluxo para continuar.",
                )
                .build(k)
                .key("outdated");
        }
    };
    text(label)
        .key("connection")
        .font(k.ty.body)
        .color(k.c.text_base)
        .wrap()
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
        .gap(6.0)
        .child(
            text(title.to_owned())
                .key("title")
                .role("heading")
                .font(
                    TextStyle {
                        size: 20.0,
                        ..k.ty.ui_medium
                    }
                    .lh(26.0),
                )
                .color(k.c.text_base)
                .wrap(),
        )
        .child(
            text(detail.to_owned())
                .key("detail")
                .font(k.ty.body)
                .color(k.c.text_muted)
                .wrap(),
        )
}

fn busy(label: &str, k: &Kit) -> El {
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
    Button::new(label)
        .variant(variant)
        .control_size(ControlSize::Large)
        .on_press(move |s: &mut State, tx: &mut Tx| s.on(event.clone(), tx))
        .build(k)
        .w_full()
}
