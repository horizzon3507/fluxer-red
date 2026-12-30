//! The username, the local time, the images, the color and the badges of the profile.

use fluxer_red_net::{Badge, BadgeChoice, Change, NetError, Secret};
use rune::{
    Color, El, FileDialogOptions, Icon, ScrollSpec, TextEdit, TextStyle, Tx, col, icon, row, text,
};
use rune_kit::{
    Button, ButtonMetrics, ButtonVariant, ColorPicker, Field, Hsv, Kit, RadioGroup, RadioItem,
    RadioLook, TextInput, headless::Dialog,
};

use crate::{
    app::State,
    compose::{self, emoji::CHOICES, normalize},
    glyphs::SMILEY_FILL,
    settings::{divider, heading, hint, linked_heading, switch_control},
};

use super::{
    BIO_LIMIT, Form, bio_len, button, crop,
    editor::{Mode, Slot},
};

static EYEDROPPER: Icon = Icon {
    name: "profile-eyedropper",
    view: 16.,
    body: r#"<path fill="currentColor" d="M10.6 1.6a2.1 2.1 0 0 1 3.8 3.8L12.6 7.2l.7.7-1.4 1.4-5.2-5.2 1.4-1.4.7.7ZM6.9 5.8l3.3 3.3L5 14.3H3.2l-.9.9-1.5-1.5.9-.9V11Z"/>"#,
};

const EVERYONE: u64 = 1;
const FRIENDS: u64 = 2;
const COMMUNITIES: u64 = 4;
/// How many time zones the list shows at once.
const EMOJIS: usize = 160;
const ZONES: usize = 60;
/// From how many badges on there is a filter.
const MANY_BADGES: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Modal {
    Rename,
    TimeZone,
    Emoji,
    Color,
    Crop,
}

/// What is written in the dialogs.
#[derive(Debug, Default)]
pub(super) struct Fields {
    username: TextEdit,
    emoji: TextEdit,
    discriminator: TextEdit,
    password: TextEdit,
    pub(super) code: TextEdit,
    /// Set once a code went out by email.
    pub(super) ticket: String,
    zone: TextEdit,
}

/// The type of the official client, in its size and line height.
pub(super) fn type_of(k: &Kit, size: f32, line: f32, weight: f32) -> TextStyle {
    let scale = k.ty.ui.size / 14.;
    TextStyle {
        size: size * scale,
        line_height: line * scale,
        weight,
        ..k.ty.ui
    }
}

pub(super) fn labeled(name: &str, control: El, k: &Kit) -> El {
    col()
        .w_full()
        .gap(4.)
        .child(
            text(name.to_owned())
                .font(type_of(k, 14., 20., 500.))
                .color(k.c.text_base)
                .a11y_hidden(),
        )
        .child(row().w_full().child(control))
}

/// The buttons of the page are taller than the kit's.
pub(super) fn button_kit(k: &Kit, height: f32) -> Kit {
    let mut kit = k.clone();
    let mut buttons = ButtonMetrics::kit(k);
    let scale = k.ty.ui.size / 14.;
    for metrics in [&mut buttons.regular, &mut buttons.large] {
        metrics.height = height * scale;
        metrics.padding_x = 12.;
        metrics.radius = 8.;
    }
    kit.metrics.button = Some(buttons);
    kit.ty.ui_medium = type_of(k, 13., 18., 600.);
    kit
}

fn radio_kit(k: &Kit) -> Kit {
    let mut kit = k.clone();
    kit.metrics.radio_look = Some(RadioLook {
        size: 18.,
        dot_size: 6.,
        border_width: 1.,
        unchecked_fill: Some(Color::srgb(if k.dark { 0x36343a } else { 0xa3a4a9 })),
        unchecked_border: Some(Color::srgb(if k.dark { 0x57555d } else { 0x42454d })),
        checked_fill: Some(Color::srgb(0x413cdd)),
        checked_border: Some(Color::srgb(0x413cdd)),
        dot_fill: Some(Color::WHITE),
        ..RadioLook::flat(k)
    });
    kit
}

fn filled(button: Button) -> Button {
    button.skin_with(|skin| {
        skin.fill(Color::srgb(0x413cdd))
            .sheen(None)
            .shadows(vec![])
            .ring(None)
            .hover(Color::srgb(0x3833c2))
            .pressed(Color::srgb(0x312ca9))
            .ink(Color::WHITE)
    })
}

pub(super) fn outlined(button: Button, k: &Kit) -> Button {
    let (fill, border) = if k.dark {
        (0x2a2730, 0x423f48)
    } else {
        (0xfbfbfc, 0xdadbdf)
    };
    button.skin_with(move |skin| {
        skin.fill(Color::srgb(fill))
            .ring(Some((1., Color::srgb(border))))
    })
}

pub(super) fn username(k: &Kit) -> El {
    labeled(
        "Nome de usuário",
        row().w_full().pt(4.).child(
            filled(Button::new("Alterar nome de usuário"))
                .on_press(|s: &mut State, _: &mut Tx| {
                    let Some(own) = &s.own else { return };
                    s.settings.form.trouble = None;
                    s.settings.form.fields = Fields {
                        username: TextEdit::new(&own.username),
                        discriminator: TextEdit::new(&own.discriminator),
                        ..Fields::default()
                    };
                    s.settings.form.modal = Some(Modal::Rename);
                })
                .build(&button_kit(k, 34.))
                .key("change-username"),
        ),
        k,
    )
}

pub(super) fn local_time(k: &Kit) -> El {
    labeled(
        "Hora local do perfil",
        col()
            .w_full()
            .gap(12.)
            .child(
                hint(
                    "Defina seu fuso horário uma vez para que o Fluxer mantenha sua diferença em \
                     relação ao UTC atualizada nas mudanças de horário de verão. Outras pessoas só \
                     podem ver essa diferença, não o identificador exato do seu fuso horário.",
                    k,
                )
                .font(type_of(k, 13., 18.2, 400.)),
            )
            .child(
                row().child(
                    outlined(
                        Button::new("Editar horário local do perfil")
                            .variant(ButtonVariant::Outline)
                            .on_press(|s: &mut State| {
                                s.settings.form.fields.zone = TextEdit::default();
                                s.settings.form.modal = Some(Modal::TimeZone);
                            }),
                        k,
                    )
                    .build(&button_kit(k, 36.))
                    .key("edit-local-time"),
                ),
            ),
        k,
    )
}

/// Opens the file dialog for the avatar or the banner of the profile on the screen.
fn choose(s: &State, banner: bool, tx: &mut Tx) {
    let slot = Slot {
        community: s.settings.form.scope.clone(),
        banner,
    };
    let options = FileDialogOptions {
        title: "Escolher imagem".into(),
        filters: vec![(
            "Imagens".into(),
            ["png", "jpg", "jpeg", "gif", "webp"]
                .map(String::from)
                .into(),
        )],
        ..Default::default()
    };
    tx.open_files(options, move |s: &mut State, answer, _| match answer {
        Ok(Some(paths)) => {
            if let (Some(service), Some(path)) = (&s.service, paths.into_iter().next()) {
                service.read_picture(slot.clone(), path);
            }
        }
        Ok(None) => {}
        Err(error) => {
            eprintln!("fluxer-red: can't ask for files: {error}");
            s.settings.form.trouble = Some("Não deu para abrir a escolha de arquivos.".into());
        }
    });
}

pub(super) fn picture(s: &State, banner: bool, k: &Kit) -> El {
    let form = &s.settings.form;
    let look = form.look();
    let (picture, name, key) = if banner {
        (&look.banner, "Banner", "banner")
    } else {
        (&look.avatar, "Avatar", "avatar")
    };
    let mode = picture.mode.now;
    let allowed = s.allowed();
    let uploads = !banner || allowed.banner;
    let mut control = col().w_full().gap(10.);
    if form.scope.is_some() {
        let lower = name.to_lowercase();
        let (inherit, unset) = if banner {
            (
                "Mostrar seu banner de perfil global nesta comunidade",
                "Mostrar apenas a cor de destaque, ignorando seu perfil global",
            )
        } else {
            (
                "Mostrar o avatar do seu perfil global nesta comunidade",
                "Mostrar avatar padrão, ignorando seu perfil global",
            )
        };
        let modes = [
            (Mode::Inherit, "Usar perfil global", inherit.to_owned()),
            (
                Mode::Custom,
                "Usar imagem personalizada",
                format!("Enviar um {lower} personalizado para esta comunidade"),
            ),
            (Mode::Unset, "Não mostrar", unset.to_owned()),
        ];
        let mut radios = RadioGroup::new().label(name).hide_label().gap(6.);
        for (value, words, about) in modes {
            let locked = banner && value == Mode::Custom && !(uploads && allowed.community);
            let lines = col()
                .pb(8.)
                .gap(4.)
                .min_w(0.)
                .child(
                    text(words)
                        .font(type_of(k, 15., 21., 500.))
                        .color(k.c.text_base),
                )
                .child(
                    text(about.clone())
                        .font(type_of(k, 14., 19.6, 400.))
                        .color(if k.dark {
                            k.c.text_muted
                        } else {
                            Color::srgb(0x4e535f)
                        })
                        .wrap(),
                )
                .opacity(if locked { 0.5 } else { 1. });
            let item = RadioItem::new(words, mode == value)
                .description(about)
                .content(lines)
                .key(format!("{key}-{value:?}"))
                .aria_disabled(locked)
                .on_select(move |s: &mut State| {
                    let member = &mut s.settings.form.member;
                    let picture = if banner {
                        &mut member.banner
                    } else {
                        &mut member.avatar
                    };
                    picture.set(value);
                });
            radios = radios.item(item);
        }
        control = control.child(
            radios
                .build(&radio_kit(k))
                .key(format!("{key}-mode"))
                .pt(9.),
        );
    }
    if form.scope.is_none() || mode == Mode::Custom {
        // A button stands further from its name than a field does.
        let mut buttons = row().gap(8.).pt(if form.scope.is_none() { 4. } else { 0. });
        if uploads {
            buttons = buttons.child(
                filled(Button::new(format!("Alterar {}", name.to_lowercase())))
                    .disabled(banner && !allowed.community)
                    .on_press(move |s: &mut State, tx: &mut Tx| choose(s, banner, tx))
                    .build(&button_kit(k, 34.))
                    .key(format!("change-{key}")),
            );
        }
        if mode == Mode::Custom {
            buttons = buttons.child(
                outlined(
                    Button::new(format!("Remover {}", name.to_lowercase()))
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State, _: &mut Tx| {
                            let look = s.settings.form.look_mut();
                            let picture = if banner {
                                &mut look.banner
                            } else {
                                &mut look.avatar
                            };
                            picture.set(Mode::Inherit);
                        }),
                    k,
                )
                .build(&button_kit(k, 34.))
                .key(format!("remove-{key}")),
            );
        }
        control = control.child(buttons);
    }
    if !uploads {
        let words = if allowed.premium_sold {
            "Banners de perfil exigem Plutonium."
        } else {
            "Banners de perfil não estão habilitados nesta instância."
        };
        control = control.child(hint(words, k).key("banner-notice"));
    }
    labeled(name, control, k)
}

pub(super) fn plan_notice(premium_sold: bool, k: &Kit) -> El {
    let words = if premium_sold {
        "Personalizar banner, cor de destaque e biografia em cada comunidade exige Plutonium. Apelidos, avatares e pronomes são de graça para todos. Avatares animados precisam do Plutonium."
    } else {
        "Personalizar banner, cor de destaque e biografia em cada comunidade não está habilitado nesta instância. Apelidos, avatares e pronomes estão disponíveis para todos."
    };
    hint(words, k).key("plan-notice")
}

pub(super) fn accent(form: &Form, open: bool, k: &Kit) -> El {
    let look = form.look();
    let shown = form.shown_accent();
    let swatch = col()
        .key("accent-swatch")
        .w(48.)
        .h_full()
        .shrink_by(0.)
        .center()
        .fill(Color::srgb(shown as u32))
        .role("button")
        .label("Abrir seletor de cores")
        .focusable(open)
        .focus_ring(2., -2., k.c.border_focus)
        .child(icon(&EYEDROPPER, 18.).color(k.c.white))
        .on_press(|s: &mut State, _: &mut Tx| {
            if s.allowed().community {
                s.settings.form.picker = None;
                s.settings.form.modal = Some(Modal::Color);
            }
        });
    // The official field shows the default color as its value while none is chosen.
    let mut typed = k.clone();
    typed.c.text_faint = typed.c.text_base;
    let hex = TextInput::new(&look.hex)
        .plain()
        .height(42.)
        .label("Cor em hexadecimal")
        .placeholder("#4641D9")
        .width(None)
        .max_len(7)
        .read_only(!open)
        .on_edit(|s: &mut State| &mut s.settings.form.look_mut().hex)
        .on_change(|s: &mut State, _| s.settings.form.look_mut().read_accent())
        .build(&typed)
        .key("accent-hex")
        .grow(1.)
        .min_w(0.);
    let mut control = col().w_full().gap(6.).child(
        row()
            .key("accent-field")
            .w_full()
            .h(44.)
            .radius(8.)
            .fill(k.c.bg_base)
            .clip_rounded(8.)
            .border(1., k.c.border_base)
            .child(hex)
            .child(col().w(1.).h_full().shrink_by(0.).fill(k.c.border_base))
            .child(swatch),
    );
    control = control.child(
        hint("Personaliza a cor da borda e do banner no seu perfil", k)
            .font(type_of(k, 12., 16., 400.)),
    );
    if look.accent.now.is_some() {
        control = control.child(
            row().child(
                Button::new("Redefinir cor")
                    .variant(ButtonVariant::Ghost)
                    .disabled(!open)
                    .on_press(|s: &mut State, _: &mut Tx| {
                        s.settings.form.look_mut().set_accent(None);
                    })
                    .build(&button_kit(k, 36.))
                    .key("accent-reset"),
            ),
        );
    }
    labeled("Cor de destaque", control, k)
}

fn hide(s: &mut State, key: &str) {
    let hidden = &mut s.settings.form.global.badges.now.hidden;
    match hidden.iter().position(|hidden| hidden == key) {
        Some(at) => {
            hidden.remove(at);
        }
        None => hidden.push(key.to_owned()),
    }
    s.read_badges();
}

/// The switches that change how one kind of badge looks.
fn variants(form: &Form, badge: &Badge, k: &Kit) -> Vec<El> {
    let choice = &form.global.badges.now;
    let mut switches = vec![];
    let mut add = |key: &str, words: &str, about: &str, on: bool, flip: fn(&mut BadgeChoice)| {
        switches.push(switch_control(
            key,
            words,
            about,
            on,
            Some(move |s: &mut State, _: &mut Tx| {
                flip(&mut s.settings.form.global.badges.now);
                s.read_badges();
            }),
            k,
        ));
    };
    if choice.hidden.contains(&badge.key) {
        return switches;
    }
    let date = |choice: &mut BadgeChoice| choice.date_hidden ^= true;
    match badge.kind.as_str() {
        "visionary" => {
            add(
                "badge-mask",
                "Exibir Visionary como assinatura",
                "Mostrar sua assinatura Visionary como uma assinatura comum",
                choice.masked,
                |choice| choice.masked ^= true,
            );
            add(
                "badge-date",
                "Ocultar data de compra do Visionary",
                "Remover do selo a data da sua primeira compra do Visionary",
                choice.date_hidden,
                date,
            );
        }
        "plutonium" | "premium" => add(
            "badge-date",
            "Ocultar data de compra do Plutonium",
            "Remover do selo a data da sua primeira compra do Plutonium",
            choice.date_hidden,
            date,
        ),
        "operator_pass" => {
            add(
                "badge-pass-date",
                "Ocultar quando você obteve o Operator Pass",
                "",
                choice.pass_date_hidden,
                |choice| choice.pass_date_hidden ^= true,
            );
            add(
                "badge-pass-count",
                "Ocultar quantos Operator Pass você tem",
                "",
                choice.pass_count_hidden,
                |choice| choice.pass_count_hidden ^= true,
            );
        }
        _ => {}
    }
    switches
}

/// What the official community takes from whoever hides a badge.
fn role_note(kind: &str) -> Option<&'static str> {
    match kind {
        "visionary" => Some(
            "Enquanto este selo estiver oculto ou exibido como assinatura, Fluxer Labs mostra \
             você sem o cargo Visionary, e você continua com o #operators. Quem está no \
             #operators pode ver que você está lá.",
        ),
        "operator_pass" => Some(
            "Enquanto este selo estiver oculto, Fluxer Labs mostra você sem o cargo Operator, e \
             você continua com o #operators. Quem está no #operators pode ver que você está lá.",
        ),
        _ => None,
    }
}

pub(super) fn badges(form: &Form, official: bool, k: &Kit) -> El {
    let mut section = col()
        .key("badges")
        .w_full()
        .gap(12.)
        .child(linked_heading("Selos", k))
        .child(hint(
            "Escolha quais selos outras pessoas veem no seu perfil.",
            k,
        ));
    let badges = match &form.badges {
        None => return section.child(hint("Carregando selos…", k)),
        Some(Err(())) => {
            return section
                .child(hint("Não foi possível carregar seus selos.", k))
                .child(row().child(button(
                    "badges-retry",
                    "Tentar de novo",
                    ButtonVariant::Outline,
                    |s, _| {
                        s.settings.form.badges = None;
                        s.read_badges();
                    },
                    &button_kit(k, 36.),
                )));
        }
        Some(Ok(badges)) if badges.own.is_empty() => {
            return section.child(hint("Você ainda não tem selos.", k));
        }
        Some(Ok(badges)) => &badges.own,
    };
    let mut query = String::new();
    if badges.len() > MANY_BADGES {
        query = form.badge_search.text.trim().to_lowercase();
        section = section.child(
            TextInput::new(&form.badge_search)
                .label("Filtrar selos")
                .placeholder("Filtrar selos")
                .width(None)
                .on_edit(|s: &mut State| &mut s.settings.form.badge_search)
                .build(k)
                .key("badge-search"),
        );
    }
    let mut shown = badges
        .iter()
        .filter(|badge| badge.label.to_lowercase().contains(&query))
        .peekable();
    if shown.peek().is_none() {
        section = section.child(hint("Nenhum selo corresponde.", k));
    }
    for badge in shown {
        let key = badge.key.clone();
        let on = !form.global.badges.now.hidden.contains(&key);
        let toggle = switch_control(
            &format!("badge-{key}"),
            &badge.label,
            "",
            on,
            Some(move |s: &mut State, _: &mut Tx| hide(s, &key)),
            k,
        );
        let art = badge.caption.as_deref().unwrap_or_default();
        section = section.child(
            row()
                .w_full()
                .gap(12.)
                .items_center()
                .child(
                    // A caption wider than the image it stands for spills to both sides.
                    row().w(40.).shrink_by(0.).center().child(
                        text(art.to_owned())
                            .font(type_of(k, 16., 16., 700.))
                            .color(crate::profile::caption_ink(k))
                            .shrink_by(0.)
                            .a11y_hidden(),
                    ),
                )
                .child(col().grow(1.).min_w(0.).child(toggle)),
        );
        if let Some(note) = role_note(&badge.kind).filter(|_| official) {
            section = section.child(
                col()
                    .w_full()
                    .pl(52.)
                    .child(hint(note, k).key(format!("badge-note-{}", badge.kind))),
            );
        }
        for variant in variants(form, badge, k) {
            section = section.child(col().w_full().pl(52.).child(variant));
        }
    }
    section
}

fn rename(s: &mut State) {
    let form = &s.settings.form;
    let fields = &form.fields;
    let (username, password) = (fields.username.text.trim(), fields.password.text.clone());
    if username.is_empty() || !form.sent.is_empty() {
        return;
    }
    let change = Change::Username {
        username: username.into(),
        discriminator: fields.discriminator.text.trim().into(),
        password: Secret::new(password),
        code: fields.code.text.trim().into(),
        ticket: fields.ticket.clone(),
    };
    s.settings.form.trouble = None;
    s.change(change);
}

/// Why a change to the account wasn't taken.
pub(super) fn unconfirmed(error: &NetError) -> String {
    match error {
        NetError::Api { code, .. } if code == "SUDO_MODE_REQUIRED" => "Confirme com a senha, \
            o código do autenticador ou um código por e-mail. Chaves de acesso ainda não \
            funcionam no app; nesse caso, troque o nome pelo site."
            .into(),
        _ => compose::explain(error),
    }
}

pub(super) fn emoji_button(open: bool, k: &Kit) -> El {
    col()
        .key("bio-emoji")
        .size(32., 32.)
        .radius(6.)
        .center()
        .role("button")
        .label("Abrir seletor de emoji")
        .focusable(open)
        .focus_ring(2., -2., k.c.border_focus)
        .hover(k.c.layer_03)
        .child(icon(&SMILEY_FILL, 20.).color(k.c.text_muted))
        .on_press(|s: &mut State, _: &mut Tx| {
            if s.allowed().community {
                s.settings.form.fields.emoji = TextEdit::default();
                s.settings.form.modal = Some(Modal::Emoji);
            }
        })
}

fn emoji_body(form: &Form, k: &Kit) -> El {
    let search = &form.fields.emoji;
    let query = normalize(search.text.trim());
    let found: Vec<_> = CHOICES
        .iter()
        .filter(|choice| !choice.tone && choice.search.contains(&query))
        .take(EMOJIS)
        .collect();
    let mut grid = col()
        .key("emoji-list")
        .w_full()
        .h(240.)
        .scroll(ScrollSpec::default());
    for line in found.chunks(8) {
        let mut shown = row().w_full().shrink_by(0.).gap(4.);
        for choice in line {
            let glyph = choice.glyph;
            shown = shown.child(
                col()
                    .key(format!("emoji-{glyph}"))
                    .w(40.)
                    .h(40.)
                    .center()
                    .radius(6.)
                    .role("button")
                    .label(choice.name)
                    .focusable(true)
                    .focus_ring(2., -2., k.c.border_focus)
                    .hover(k.c.layer_03)
                    .child(match crate::twemoji::image(glyph, 24.) {
                        Some(image) => image,
                        None => text(glyph).font(k.ty.ui).color(k.c.text_base),
                    })
                    .on_press(move |s: &mut State, _: &mut Tx| pick_emoji(s, glyph)),
            );
        }
        grid = grid.child(shown);
    }
    col()
        .w_full()
        .gap(12.)
        .child(
            TextInput::new(search)
                .label("Buscar emoji")
                .placeholder("Buscar emoji")
                .width(None)
                .on_edit(|s: &mut State| &mut s.settings.form.fields.emoji)
                .build(k)
                .key("emoji-search"),
        )
        .child(grid)
}

fn pick_emoji(s: &mut State, glyph: &str) {
    close(s);
    let bio = &mut s.settings.form.look_mut().bio.edit;
    if bio_len(&bio.text) + bio_len(glyph) > BIO_LIMIT {
        s.settings.form.trouble =
            Some("A bio está longa demais. Encurte o texto e tente de novo.".into());
        return;
    }
    bio.insert(glyph);
}

fn color_body(form: &Form, k: &Kit) -> El {
    let [_, r, g, b] = (form.shown_accent() as u32).to_be_bytes();
    let hsv = form.picker.unwrap_or_else(|| Hsv::from_srgb8([r, g, b]));
    col()
        .w_full()
        .gap(16.)
        .items_center()
        .child(
            ColorPicker::new(hsv)
                .label("Seletor de cores")
                .size(360., 200.)
                .on_change(|s: &mut State, hsv, _| {
                    let [r, g, b] = hsv.to_srgb8();
                    let rgb = u64::from(u32::from_be_bytes([0, r, g, b]));
                    s.settings.form.picker = Some(hsv);
                    s.settings.form.look_mut().set_accent(Some(rgb));
                })
                .build(k),
        )
        .child(row().w_full().justify_end().child(button(
            "color-done",
            "Concluir",
            ButtonVariant::Contrast,
            |s, _| close(s),
            k,
        )))
}

fn close(s: &mut State) {
    s.settings.form.modal = None;
    s.settings.form.crop = None;
    s.settings.form.trouble = None;
}

fn rename_body(form: &Form, k: &Kit) -> El {
    let line = |key: &str,
                label: &str,
                edit: &TextEdit,
                limit,
                secret,
                target: fn(&mut State) -> &mut TextEdit| {
        let mut input = TextInput::new(edit)
            .label(label)
            .width(None)
            .max_len(limit)
            .on_edit(target)
            .on_submit(|s: &mut State, _: &mut Tx| rename(s));
        if secret {
            input = input.secure();
        }
        Field::new()
            .label(label)
            .control(input.build(k).key(key).border(1., k.c.border_base))
            .build(k)
    };
    let fields = &form.fields;
    let mut body = col()
        .w_full()
        .gap(14.)
        .child(line(
            "rename-username",
            "Nome de usuário",
            &fields.username,
            32,
            false,
            |s| &mut s.settings.form.fields.username,
        ))
        .child(line(
            "rename-number",
            "Número (4 dígitos)",
            &fields.discriminator,
            4,
            false,
            |s| &mut s.settings.form.fields.discriminator,
        ))
        .child(line(
            "rename-password",
            "Senha atual",
            &fields.password,
            256,
            true,
            |s| &mut s.settings.form.fields.password,
        ))
        .child(line(
            "rename-code",
            if fields.ticket.is_empty() {
                "Código de autenticação (se você usa)"
            } else {
                "Código enviado por e-mail"
            },
            &fields.code,
            8,
            false,
            |s| &mut s.settings.form.fields.code,
        ));
    body = body.child(row().child(button(
        "rename-email",
        "Sem senha? Receber código por e-mail",
        ButtonVariant::Ghost,
        |s, _| s.send_email_code(),
        k,
    )));
    if let Some(trouble) = &form.trouble {
        body = body.child(super::trouble_line(trouble, k));
    }
    body.child(
        row()
            .w_full()
            .gap(8.)
            .child(row().grow(1.))
            .child(button(
                "rename-cancel",
                "Cancelar",
                ButtonVariant::Ghost,
                |s, _| close(s),
                k,
            ))
            .child(
                Button::new("Alterar")
                    .variant(ButtonVariant::Submit)
                    .disabled(!form.sent.is_empty())
                    .on_press(|s: &mut State, _: &mut Tx| rename(s))
                    .build(k)
                    .key("rename-submit"),
            ),
    )
}

/// Picking the first time zone shows it to everyone, as the official client does.
pub(super) fn pick_zone(s: &mut State, zone: String) {
    let global = &mut s.settings.form.global;
    if global.timezone.now.is_empty() && !zone.is_empty() {
        global.timezone_flags.now |= EVERYONE;
    }
    global.timezone.now = zone;
}

fn zone_body(form: &Form, k: &Kit) -> El {
    let search = &form.fields.zone;
    let query = search.text.trim().to_lowercase().replace(' ', "_");
    let now = &form.global.timezone.now;
    let row_for = |key: String, words: String, zone: String| {
        let chosen = *now == zone;
        let mut line = row()
            .key(key)
            .w_full()
            .shrink_by(0.)
            .px(10.)
            .py(6.)
            .radius(6.)
            .role("button")
            .label(words.clone())
            .focusable(true)
            .focus_ring(2., -2., k.c.border_focus)
            .hover(k.c.layer_03)
            .child(text(words).font(k.ty.ui).color(k.c.text_base))
            .on_press(move |s: &mut State, _: &mut Tx| pick_zone(s, zone.clone()));
        if chosen {
            line = line.fill(k.c.layer_03);
        }
        line
    };
    let mut list = col()
        .key("zone-list")
        .w_full()
        .h(200.)
        .scroll(ScrollSpec::default())
        .child(row_for(
            "zone-unset".into(),
            "Não definido".into(),
            String::new(),
        ));
    for name in jiff::tz::db()
        .available()
        .map(|name| name.to_string())
        .filter(|name| name.contains('/') && name.to_lowercase().contains(&query))
        .take(ZONES)
    {
        list = list.child(row_for(format!("zone-{name}"), name.clone(), name));
    }
    let flags = form.global.timezone_flags.now;
    let unset = now.is_empty();
    let toggle = |key: &str, words: &str, bit: u64| {
        let everyone = flags & EVERYONE != 0;
        let on = !unset && (everyone || flags & bit != 0);
        let locked = unset || (bit != EVERYONE && everyone);
        switch_control(
            key,
            words,
            "",
            on,
            (!locked).then_some(move |s: &mut State, _: &mut Tx| {
                s.settings.form.global.timezone_flags.now ^= bit;
            }),
            k,
        )
    };
    col()
        .w_full()
        .gap(12.)
        .child(
            TextInput::new(search)
                .label("Buscar fusos horários")
                .placeholder("Buscar fusos horários")
                .width(None)
                .on_edit(|s: &mut State| &mut s.settings.form.fields.zone)
                .build(k)
                .key("zone-search")
                .border(1., k.c.border_base),
        )
        .child(list)
        .child(divider(k))
        .child(toggle("zone-everyone", "Todos", EVERYONE))
        .child(toggle("zone-friends", "Amigos", FRIENDS))
        .child(toggle(
            "zone-communities",
            "Membros das comunidades",
            COMMUNITIES,
        ))
        .child(row().w_full().child(row().grow(1.)).child(button(
            "zone-done",
            "Concluir",
            ButtonVariant::Submit,
            |s, _| close(s),
            k,
        )))
}

pub fn overlay(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let form = &s.settings.form;
    let (title, body) = match form.modal {
        None => return,
        Some(Modal::Rename) => ("Alterar nome de usuário", rename_body(form, k)),
        Some(Modal::TimeZone) => ("Horário local do perfil", zone_body(form, k)),
        Some(Modal::Emoji) => ("Inserir emoji", emoji_body(form, k)),
        Some(Modal::Color) => ("Cor de destaque", color_body(form, k)),
        Some(Modal::Crop) => match &form.crop {
            Some(crop) => (crop::title(crop.slot.banner), crop::body(crop, k)),
            None => return,
        },
    };
    Dialog::new("profile-modal")
        .open(true)
        .label(title)
        .scrim(col().fill(Color::srgb(0x000000).alpha(0.6)))
        .layer_box(col().center())
        .content_key("profile-modal-panel")
        .on_close(close)
        .content(
            col()
                .w(420.)
                .padding(20.)
                .gap(16.)
                .radius(12.)
                .fill(k.c.page)
                .border(1., k.c.border_base)
                .child(heading(title, k))
                .child(body),
        )
        .build(layer);
}
