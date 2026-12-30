//! The settings window.

mod chat_accessibility;
pub mod loudness;
pub mod profile;

use rune::{
    Color, Cx, El, Icon, KeyEvent, ScrollSpec, TextEdit, TextStyle, Tx, col, icon, row, text,
};
use rune_kit::{
    IconButton, IconButtonVariant, Kit, SegmentedControl, Slider, TextInput,
    headless::{Dialog, Switch},
};

use crate::{
    app::State,
    prefs::{Density, FontSize, Prefs, Theme},
};

const BUTTON: &str = "settings-open";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Look,
    Notices,
    Profile,
    Community,
    Themes,
    Chat,
    Accessibility,
}

impl Tab {
    const ALL: [Self; 7] = [
        Self::Look,
        Self::Notices,
        Self::Profile,
        Self::Community,
        Self::Themes,
        Self::Chat,
        Self::Accessibility,
    ];

    fn glyph(self) -> &'static Icon {
        match self {
            Self::Look => &BRUSH,
            Self::Themes => &SWATCHES,
            Self::Notices => &crate::glyphs::BELL,
            Self::Profile => &USER,
            Self::Community => &crate::glyphs::USERS,
            Self::Chat => &crate::glyphs::CHAT_CIRCLE,
            Self::Accessibility => &ACCESSIBILITY,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Look => "Aparência",
            Self::Themes => "Temas",
            Self::Notices => "Notificações",
            Self::Profile => "Perfil",
            Self::Community => "Comunidade",
            Self::Chat => "Chat",
            Self::Accessibility => "Acessibilidade",
        }
    }

    fn sections(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Chat => chat_accessibility::CHAT_SECTIONS,
            Self::Accessibility => chat_accessibility::ACCESSIBILITY_SECTIONS,
            _ => &[],
        }
    }
}

/// The settings window, if it is open.
#[derive(Debug, Default)]
pub struct Settings {
    pub open: Option<Tab>,
    search: TextEdit,
    pub(crate) form: profile::Form,
    zoom: Option<u16>,
    group_spacing: Option<u8>,
    saturation: Option<u8>,
    tts_picker: rune_kit::SelectState,
    speech: Option<rune::Speech>,
    tts_active: Option<rune::UtteranceId>,
    tts_failed: bool,
    section: Option<&'static str>,
    sections_collapsed: bool,
}

impl State {
    pub fn open_settings(&mut self) {
        let initial = if self.own.is_some() {
            Tab::Profile
        } else {
            Tab::Look
        };
        self.open_tab(self.settings.open.unwrap_or(initial));
    }

    pub fn open_tab(&mut self, tab: Tab) {
        self.status_menu.close_card();
        if self.settings.open == Some(Tab::Accessibility) && tab != Tab::Accessibility {
            self.settings.stop_sample();
        }
        self.settings.saturation = None;
        if self.settings.open != Some(tab) {
            self.settings.section = None;
            self.settings.sections_collapsed = false;
        }
        self.settings.open = Some(tab);
        if tab == Tab::Community {
            self.default_place();
        }
        if tab == Tab::Profile {
            self.refresh_profile();
        }
    }

    pub fn dismiss_settings(&mut self) {
        self.settings.stop_sample();
        self.settings.saturation = None;
        self.settings.open = None;
        self.settings.search = TextEdit::default();
        self.settings.section = None;
        self.settings.sections_collapsed = false;
    }

    pub fn close_settings(&mut self) {
        self.dismiss_settings();
        // What came behind the window is seen only now.
        self.mark_read();
    }

    /// How replies to the account's messages mention it, kept by the server for every client.
    pub fn pick_mention(&mut self, flags: u64) {
        if self.own.as_ref().is_some_and(|own| own.mention == flags) {
            return;
        }
        self.change(fluxer_red_net::Change::Mention(flags));
    }

    pub fn change_prefs(&mut self, change: impl FnOnce(&mut Prefs), tx: &mut Tx) {
        let before = self.prefs.now;
        self.prefs.change(change);
        let after = self.prefs.now;
        if before.inline_embed_media != after.inline_embed_media
            || before.inline_attachment_media != after.inline_attachment_media
            || before.render_embeds != after.render_embeds
            || before.render_spoilers != after.render_spoilers
        {
            self.show_pictures();
        }
        tx.set_color_scheme(self.prefs.now.theme.scheme());
        if !self.prefs.now.notify {
            self.alerts.clear_notices();
        }
    }

    pub fn zoom_factor(&self) -> f32 {
        let zoom = self.prefs.now.zoom;
        zoom.clamp(Prefs::ZOOM_MIN, Prefs::ZOOM_MAX) as f32 / 100.0
    }

    /// Group spacing while its slider moves, before the choice is written.
    pub fn group_spacing(&self, density: Density) -> u8 {
        if density == self.prefs.now.density
            && let Some(value) = self.settings.group_spacing
        {
            return value;
        }
        self.prefs.now.group_spacing(density)
    }

    pub fn saturation(&self) -> u8 {
        self.settings
            .saturation
            .unwrap_or(self.prefs.now.saturation)
    }
}

/// ⌘, or Ctrl+,
pub fn is_shortcut(key: &KeyEvent) -> bool {
    key.is_command(',') && !key.mods.shift && !key.mods.alt
}

pub fn button(k: &Kit) -> El {
    IconButton::from_el(icon(&crate::glyphs::GEAR, 22.0).color(k.c.text_muted))
        .variant(IconButtonVariant::Ghost)
        .label("Configurações")
        .on_press(|s: &mut State, _: &mut Tx| s.open_settings())
        .build(k)
        .key(BUTTON)
}

pub fn overlay(s: &State, k: &Kit, cx: &Cx<State>, layer: &mut Vec<El>) {
    let Some(tab) = s.settings.open else {
        return;
    };
    let mut settings_kit = k.clone();
    settings_kit.c.bg_base = if k.dark {
        Color::srgb(0x292730)
    } else {
        Color::srgb(0xfafafa)
    };
    settings_kit.c.surface_base = settings_kit.c.bg_base;
    settings_kit.c.layer_03 = if k.dark {
        Color::srgb(0x403e47)
    } else {
        Color::srgb(0xe3e3e6)
    };
    if !k.dark {
        settings_kit.c.page = settings_kit.c.bg_base;
    }
    settings_kit.metrics.field = Some(rune_kit::FieldMetrics {
        padding_x: 12.,
        ..rune_kit::FieldMetrics::kit(k)
    });
    settings_kit.metrics.text_area = Some(rune_kit::TextAreaMetrics {
        padding: 12.,
        ..rune_kit::TextAreaMetrics::kit(k)
    });
    let k = &settings_kit;
    let mut popups = Vec::new();
    let page = match tab {
        Tab::Look => look(s, k),
        Tab::Themes => col()
            .gap(16.)
            .child(heading("Tema base", k))
            .child(themes(s.prefs.now.theme, k)),
        Tab::Notices => notices(s, k),
        Tab::Chat => chat_accessibility::chat(s, k),
        Tab::Accessibility => {
            chat_accessibility::accessibility(s, k, cx.system_reduced_motion(), &mut popups)
        }
        Tab::Profile => profile::page(s, k, cx.window_width(), &mut popups),
        Tab::Community => profile::community(s, k, &mut popups),
    };
    let width = cx.window_width();
    let height = cx.window_height();
    let mobile = width < 768.;
    let pad_x = if mobile {
        0.
    } else {
        (width * 0.02).clamp(12., 24.)
    };
    let pad_y = if mobile {
        0.
    } else {
        (height * 0.03125).clamp(12., 32.)
    };
    let sidebar_w = if mobile {
        0.
    } else {
        (width * 0.24).clamp(252., 320.)
    };
    let panel_w = (width - 2. * pad_x).min(1208.);
    let content_w = panel_w - sidebar_w;
    let gutter = match width {
        ..768. => 16.,
        ..1024. => (width * 0.04).min(32.),
        ..1440. => 48.,
        _ => 64.,
    };
    let max_width = if width < 1024. {
        (content_w * 0.9).clamp(640., 800.)
    } else if width < 1440. {
        (content_w * 0.85).clamp(740., 960.)
    } else {
        (content_w * 0.8).clamp(820., 1040.)
    };
    let mut body = col()
        .w_full()
        .px(gutter + (content_w - max_width).max(0.) / 2.)
        .pt(20.)
        .pb(32.)
        .gap(20.)
        .child(page.key(format!("settings-{tab:?}")));
    if s.prefs.unsaved {
        body = body.child(
            hint(
                "Não deu para salvar. A mudança vale só até você fechar o app.",
                k,
            )
            .key("settings-unsaved")
            .color(k.c.danger.fg),
        );
    }
    let header = row()
        .fill(if k.dark {
            k.c.page
        } else {
            rune::Color::srgb(0xebecef)
        })
        .w_full()
        .h(60.)
        .px(16.)
        .items_center()
        .shrink_by(0.)
        .child(if tab.sections().is_empty() && tab != Tab::Profile {
            heading(tab.name(), k).grow(1.)
        } else {
            linked_heading(tab.name(), k).grow(1.)
        })
        .child(
            IconButton::from_el(icon(&CLOSE, 20.).color(k.c.text_muted))
                .label("Fechar")
                .variant(IconButtonVariant::Ghost)
                .on_press(|s: &mut State, _: &mut Tx| s.close_settings())
                .build(k)
                .key("settings-close"),
        );
    let mut content = col()
        .h_full()
        .grow(1.)
        .min_w(0.)
        .child(header)
        .child(divider(k));
    let mut panel = row()
        .w(panel_w)
        .h(height - 2. * pad_y)
        .fill(k.c.page)
        .radius(if mobile { 0. } else { 12. })
        .clip_rounded(if mobile { 0. } else { 12. })
        .border(1., k.c.border_base);
    if mobile {
        let tabs = Tab::ALL.map(|t| (t.name(), t.glyph()));
        let mut nav = SegmentedControl::icons_only(&tabs, Some(tab as usize))
            .flat()
            .label("Seções")
            .icon_size(20.)
            .segment_size(((panel_w - 36.) / tabs.len() as f32).min(52.).floor(), 36.)
            .width(None);
        for (i, (name, _)) in tabs.iter().enumerate() {
            nav = nav
                .segment_key(i, format!("settings-tabs-{i}"))
                .help(i, *name)
                .segment_active_tint(i, k.c.bg_accent, Color::srgb(0xffffff));
        }
        content = content.child(
            col().w_full().px(16.).pt(8.).shrink_by(0.).child(
                nav.on_pick(|s: &mut State, i, _| s.open_tab(Tab::ALL[i]))
                    .build(k),
            ),
        );
    } else {
        panel = panel
            .child(sidebar(s, tab, k).w(sidebar_w))
            .child(col().w(1.).h_full().fill(k.c.border_base));
    }
    content = content.child(
        col()
            .key(format!("settings-scroll-{tab:?}"))
            .w_full()
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default())
            .child(body),
    );
    if tab == Tab::Profile {
        content = content.children(profile::save_bar(s, k));
    }
    if mobile {
        content = content
            .child(divider(k))
            .child(col().px(12.).py(6.).shrink_by(0.).child(sign_out(k)));
    }
    panel = panel.child(content);
    Dialog::new("settings")
        .open(true)
        .label("Configurações")
        .scrim(col().fill(Color::srgb(0x000000).alpha(0.84)))
        .layer_box(col().center())
        .content_key("settings-panel")
        .focus_return(BUTTON)
        .on_close(State::close_settings)
        .content(panel)
        .build(layer);
    layer.append(&mut popups);
    if tab == Tab::Profile {
        profile::overlay(s, k, layer);
    }
}

// Phosphor Icons (MIT, see assets/LICENSE-Phosphor.txt).
static ACCESSIBILITY: Icon = Icon {
    name: "settings-accessibility",
    view: 24.,
    body: r#"<path fill="currentColor" d="M12 2a2 2 0 1 0 0 4 2 2 0 0 0 0-4ZM3 7h18v2h-7v4l3 8-2 .8-3-7-3 7-2-.8 3-8V9H3Z"/>"#,
};

static USER: Icon = Icon {
    name: "settings-user",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M230.93,220a8,8,0,0,1-6.93,4H32a8,8,0,0,1-6.92-12c15.23-26.33,38.7-45.21,66.09-54.16a72,72,0,1,1,73.66,0c27.39,8.95,50.86,27.83,66.09,54.16A8,8,0,0,1,230.93,220Z"></path></g>"#,
};
static BRUSH: Icon = Icon {
    name: "settings-brush",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M232,32a8,8,0,0,0-8-8c-44.08,0-89.31,49.71-114.43,82.63A60,60,0,0,0,32,164c0,30.88-19.54,44.73-20.47,45.37A8,8,0,0,0,16,224H92a60,60,0,0,0,57.37-77.57C182.3,121.31,232,76.08,232,32ZM124.42,113.55q5.14-6.66,10.09-12.55A76.23,76.23,0,0,1,155,121.49q-5.9,4.94-12.55,10.09A60.54,60.54,0,0,0,124.42,113.55Zm42.7-2.68a92.57,92.57,0,0,0-22-22c31.78-34.53,55.75-45,69.9-47.91C212.17,55.12,201.65,79.09,167.12,110.87Z"></path></g>"#,
};
static SWATCHES: Icon = Icon {
    name: "settings-swatches",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M240,155.91a16,16,0,0,0-1-5.22L219.94,98.48A16,16,0,0,0,199.49,89l-67.81,24.57,12.08-69A16,16,0,0,0,130.84,26L76.17,16.25a15.94,15.94,0,0,0-18.47,13l-25,143.12A43.82,43.82,0,0,0,75.78,224H224a16,16,0,0,0,16-16ZM76,196a16,16,0,1,1,16-16A16,16,0,0,1,76,196Zm42.72-8.38,9.78-55.92L204.92,104,224,156.11,116.78,195A44.89,44.89,0,0,0,118.72,187.62ZM224,208H127.74L224,173.11Z"></path></g>"#,
};
static CLOSE: Icon = Icon {
    name: "settings-close",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M205.66,194.34a8,8,0,0,1-11.32,11.32L128,139.31,61.66,205.66a8,8,0,0,1-11.32-11.32L116.69,128,50.34,61.66A8,8,0,0,1,61.66,50.34L128,116.69l66.34-66.35a8,8,0,0,1,11.32,11.32L139.31,128Z"></path></g>"#,
};
static CHECK: Icon = Icon {
    name: "settings-check",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M232.49,80.49l-128,128a12,12,0,0,1-17,0l-56-56a12,12,0,1,1,17-17L96,183,215.51,63.51a12,12,0,0,1,17,17Z"></path></g>"#,
};

fn sidebar(s: &State, current: Tab, k: &Kit) -> El {
    let search = TextInput::new(&s.settings.search)
        .label("Pesquisar configurações")
        .placeholder("Pesquisar configurações…")
        .leading_icon(&crate::glyphs::MAGNIFYING_GLASS)
        .height(34.)
        .width(None)
        .on_edit(|s: &mut State| &mut s.settings.search)
        .build(k)
        .key("settings-search");
    let mut nav = col()
        .key("settings-sidebar")
        .h_full()
        .shrink_by(0.)
        .px(12.)
        .pt(16.)
        .fill(k.c.bg_base)
        .scroll(ScrollSpec::default())
        .child(col().w_full().pb(10.).child(search));
    let query = s.settings.search.text.trim().to_lowercase();
    let matches = |tab: Tab, keywords: &str| {
        let name = tab.name().to_lowercase();
        query
            .split_whitespace()
            .all(|word| name.contains(word) || keywords.contains(word))
    };
    let mut found = matches(
        Tab::Profile,
        "tipo de perfil editar seu perfil personalização do perfil nome de exibição pronomes sobre biografia avatar banner cor de destaque horário local fuso insígnias nome de usuário apelido na comunidade",
    );
    if found {
        nav = nav.child(profile::shortcut(s, current == Tab::Profile, k));
    }
    let groups = [
        (
            "Sua conta",
            [(Tab::Community, "canal ou categoria silenciar notificações nível de notificação todas as mensagens apenas menções nada")].as_slice(),
        ),
        (
            "Configurações do aplicativo",
            [
                (Tab::Look, "tamanho da fonte do chat modo de exibição de mensagens espaçamento entre grupos zoom fonte do sistema ocultar avatares tema confortável denso"),
                (Tab::Themes, "tema base escuro claro sistema"),
                (
                    Tab::Notices,
                    "avisos geral mensagens ativar notificações no computador prévia da mensagem",
                ),
                (Tab::Chat, "exibição mídia midia links prévias previas reações reacoes spoiler entrada emoticons emojis"),
                (Tab::Accessibility, "visual saturação saturacao links sublinhar tachado prévias previas mensagens diretas leitor de tela texto para fala velocidade reprodução teclado foco atalhos menus animação animacao emojis gifs figurinhas movimento"),
            ]
            .as_slice(),
        ),
    ];
    for (category, tabs) in groups {
        let mut group = col().w_full().gap(6.).pb(14.).child(
            text(category)
                .font(k.ty.small_medium)
                .color(k.c.text_muted)
                .px(10.)
                .py(4.)
                .wrap(),
        );
        let mut visible = false;
        for &(tab, keywords) in tabs {
            if !matches(tab, keywords) {
                continue;
            }
            visible = true;
            let active = tab == current;
            let color = if active {
                k.c.text_base
            } else {
                k.c.text_muted
            };
            let item = row()
                .key(format!("settings-tabs-{}", tab as usize))
                .focus_ring(2., -2., k.c.border_focus)
                .w_full()
                .px(10.)
                .min_h(34.)
                .py(7.)
                .radius(8.)
                .items_center()
                .gap(8.)
                .child(icon(tab.glyph(), 20.).color(color))
                .child(
                    text(tab.name())
                        .font(TextStyle {
                            size: k.ty.ui.size * 13. / 14.,
                            weight: 500.,
                            ..k.ty.ui_compact
                        })
                        .color(color),
                );
            let expandable = active && !tab.sections().is_empty();
            let item = if expandable {
                item.child(row().grow(1.)).child(
                    icon(
                        if s.settings.sections_collapsed {
                            &crate::glyphs::CARET_RIGHT
                        } else {
                            &crate::glyphs::CARET_DOWN
                        },
                        14.,
                    )
                    .color(color)
                    .a11y_hidden(),
                )
            } else {
                item
            };
            let item = rune_kit::headless::Button::new(item)
                .label(tab.name())
                .pressed(active)
                .on_press(move |s: &mut State, _: &mut Tx| {
                    if expandable {
                        s.settings.sections_collapsed ^= true;
                    } else {
                        s.open_tab(tab);
                    }
                })
                .build();
            group = group.child(if active {
                item.fill(k.c.layer_03)
            } else {
                item.hover(k.c.layer_02)
            });
            if expandable && !s.settings.sections_collapsed {
                group = group.child(section_menu(s, tab, k));
            }
        }
        if visible {
            nav = nav.child(group);
            found = true;
        }
    }
    if !found {
        nav = nav.child(hint("Nenhum resultado", k));
    }
    nav.child(divider(k)).child(sign_out(k))
}

fn sign_out(k: &Kit) -> El {
    row()
        .key("sign-out")
        .role("button")
        .label("Sair")
        .focusable(true)
        .focus_ring(2., -2., k.c.border_focus)
        .items_center()
        .gap(8.)
        .px(11.)
        .py(8.)
        .radius(8.)
        .hover_fill(k.c.surface_hover)
        .child(icon(&crate::glyphs::SIGN_OUT, 20.).color(k.c.danger.icon))
        .child(text("Sair").color(k.c.danger.fg).font(k.ty.ui_medium))
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.on(crate::session::Event::SignOut, tx);
        })
}

fn divider(k: &Kit) -> El {
    row().w_full().h(1.).shrink_by(0.).fill(k.c.border_base)
}

fn section_menu(s: &State, tab: Tab, k: &Kit) -> El {
    let first = tab.sections()[0].0;
    let active = s.settings.section.unwrap_or(first);
    col()
        .w_full()
        .pl(20.)
        .gap(2.)
        .children(tab.sections().iter().map(|&(key, name)| {
            let selected = key == active;
            row()
                .w_full()
                .min_h(30.)
                .gap(6.)
                .child(col().w(1.).fill(if selected {
                    k.c.text_muted
                } else {
                    k.c.border_muted
                }))
                .child(
                    rune_kit::headless::Button::new(
                        row()
                            .key(format!("settings-nav-{key}"))
                            .grow(1.)
                            .min_w(0.)
                            .min_h(30.)
                            .px(10.)
                            .py(4.)
                            .radius(6.)
                            .items_center()
                            .fill(if selected {
                                k.c.layer_03
                            } else {
                                Color::TRANSPARENT
                            })
                            .hover(k.c.layer_02)
                            .focus_ring(2., -2., k.c.border_focus)
                            .child(
                                text(name)
                                    .font(k.ty.small_medium)
                                    .color(if selected {
                                        k.c.text_base
                                    } else {
                                        k.c.text_muted
                                    })
                                    .wrap(),
                            ),
                    )
                    .label(name)
                    .pressed(selected)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        s.settings.section = Some(key);
                        if key == first {
                            tx.scroll_to_y(format!("settings-scroll-{tab:?}"), 0.);
                        } else {
                            tx.scroll_key_to(key, 20.);
                        }
                    })
                    .build(),
                )
        }))
}

fn linked_heading(label: &str, k: &Kit) -> El {
    row()
        .items_center()
        .gap(12.)
        .child(heading(label, k))
        .child(
            icon(&crate::glyphs::LINK, 14.)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
}

fn heading(label: &str, k: &Kit) -> El {
    let scale = k.ty.ui.size / 14.;
    text(label.to_owned())
        .font(TextStyle {
            size: 18. * scale,
            line_height: 24. * scale,
            ..k.ty.ui_medium
        })
        .color(k.c.text_base)
}

fn themes(now: Theme, k: &Kit) -> El {
    let mut options = row().gap(12.);
    let light = Color::srgb(0xffffff);
    let dark = Color::srgb(0x1e1d23);
    for (index, theme) in Theme::ALL.into_iter().enumerate() {
        let (name, fill) = match theme {
            Theme::System => ("Sistema", dark),
            Theme::Light => ("Claro", light),
            Theme::Dark => ("Escuro", dark),
        };
        let mut circle = row()
            .w(56.)
            .h(56.)
            .radius(28.)
            .fill(fill)
            .border(
                2.,
                if theme == Theme::Dark {
                    light
                } else {
                    k.c.border_base
                },
            )
            .focus_ring(2., 2., k.c.border_focus)
            .key(format!("theme-{index}"));
        if theme == Theme::System {
            circle = circle.child(
                row()
                    .absolute(2., 2.)
                    .w(52.)
                    .h(52.)
                    .clip_rounded(26.)
                    .child(row().w(26.).h_full().fill(light)),
            );
        }
        if now == theme {
            circle = circle.child(
                row()
                    .absolute(40., -4.)
                    .w(20.)
                    .h(20.)
                    .radius(10.)
                    .center()
                    .fill(k.c.bg_accent)
                    .child(icon(&CHECK, 14.).color(light)),
            );
        }
        options = options.child(
            rune_kit::headless::Button::new(circle)
                .label(name)
                .pressed(now == theme)
                .on_press(move |s: &mut State, tx: &mut Tx| s.change_prefs(|p| p.theme = theme, tx))
                .build()
                .help(name),
        );
    }
    options
}

fn look(s: &State, k: &Kit) -> El {
    let prefs = s.prefs.now;
    col()
        .w_full()
        .gap(24.0)
        .child(profile::message_preview(s, k))
        .child(switch(
            "show-favorites",
            "Mostrar Canais favoritos",
            "Mostrar Canais favoritos na lista de comunidades e nos menus",
            !prefs.hide_favorites,
            |s, tx| s.set_favorites_hidden(!s.prefs.now.hide_favorites, tx),
            k,
        ))
        .child(
            col().gap(16.).child(heading("Tema", k)).child(
                row()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .child(
                        text("Você pode escolher um tema escuro ou claro em ")
                            .font(k.ty.ui)
                            .color(k.c.text_base)
                            .wrap(),
                    )
                    .child(
                        rune_kit::headless::Button::new(
                            text("“Temas”")
                                .font(k.ty.ui)
                                .color(k.c.text_accent)
                                .key("open-themes")
                                .focus_ring(2., -2., k.c.border_focus),
                        )
                        .label("Temas")
                        .on_press(|s: &mut State, _: &mut Tx| s.open_tab(Tab::Themes))
                        .build(),
                    )
                    .child(text(".").font(k.ty.ui).color(k.c.text_base)),
            ),
        )
        .child(divider(k))
        .child(heading("Nível de zoom do app", k))
        .child(slider_value(
            "zoom-value",
            zoom_slider(s.settings.zoom.unwrap_or(prefs.zoom), k),
            format!("{}%", s.settings.zoom.unwrap_or(prefs.zoom)),
            k,
        ))
        .child(divider(k))
        .child(heading("Fonte do app", k))
        .child(switch(
            "system-font",
            "Usar fonte do sistema",
            "Usa a fonte da interface do seu dispositivo em vez da Fluxer Sans.",
            prefs.system_font,
            |s, tx| s.change_prefs(|p| p.system_font ^= true, tx),
            k,
        ))
        .child(divider(k))
        .child(heading("Mensagens", k))
        .child(field(
            "Tamanho da fonte do chat",
            choice(
                "font",
                "Tamanho da fonte do chat",
                &FontSize::ALL,
                prefs.font,
                |font| match font {
                    FontSize::Small => "Pequena",
                    FontSize::Normal => "Normal",
                    FontSize::Large => "Grande",
                    FontSize::Huge => "Maior",
                },
                |s, font, tx| s.change_prefs(|p| p.font = font, tx),
                k,
            ),
            k,
        ))
        .child(field(
            "Espaçamento entre grupos de mensagens",
            slider_value(
                "spacing-value",
                spacing_slider(s, k),
                format!("{}px", s.group_spacing(prefs.density)),
                k,
            ),
            k,
        ))
        .child(field(
            "Modo de exibição de mensagens",
            choice(
                "density",
                "Modo de exibição de mensagens",
                &Density::ALL,
                prefs.density,
                |density| match density {
                    Density::Cozy => "Confortável",
                    Density::Compact => "Denso",
                },
                |s, density, tx| s.change_prefs(|p| p.density = density, tx),
                k,
            ),
            k,
        ))
        .children(if prefs.density == Density::Compact {
            vec![switch(
                "hide-avatars",
                "Ocultar avatares de usuários",
                "",
                !prefs.show_compact_avatars,
                |s, tx| s.change_prefs(|p| p.show_compact_avatars ^= true, tx),
                k,
            )]
        } else {
            Vec::new()
        })
        .child(switch(
            "show-send-button",
            "Mostrar botão de envio",
            "No modo de toque, o botão aparece sempre que houver algo para enviar.",
            prefs.show_send_button,
            |s, tx| s.change_prefs(|p| p.show_send_button ^= true, tx),
            k,
        ))
}

fn slider_value(key: &str, control: El, value: String, k: &Kit) -> El {
    row()
        .w_full()
        .items_center()
        .gap(12.)
        .child(control.grow(1.))
        .child(
            text(value)
                .key(key)
                .font(k.ty.small_medium)
                .color(k.c.text_muted)
                .w(44.)
                .shrink_by(0.),
        )
}

fn spacing_slider(s: &State, k: &Kit) -> El {
    let prefs = s.prefs.now;
    let compact = prefs.density == Density::Compact;
    let spacing = s.group_spacing(prefs.density);
    let index = Prefs::SPACING_STOPS
        .iter()
        .position(|stop| *stop == spacing)
        .unwrap_or(0) as f32;
    Slider::new("group-spacing", index)
        .range(0.0..=(Prefs::SPACING_STOPS.len() - 1) as f32)
        .step(1.0)
        .keyboard_step(1.0)
        .label("Espaçamento entre grupos de mensagens")
        .hide_label()
        .value_text(format!("{spacing} pixels"))
        .fill()
        .on_change_tx(move |s: &mut State, value, done, tx: &mut Tx| {
            let value = Prefs::SPACING_STOPS[value.round() as usize];
            if done {
                s.settings.group_spacing = None;
                s.change_prefs(
                    |p| {
                        if compact {
                            p.group_spacing_compact = value;
                        } else {
                            p.group_spacing_cozy = value;
                        }
                    },
                    tx,
                );
            } else {
                s.settings.group_spacing = Some(value);
            }
        })
        .build(k)
}

fn zoom_slider(zoom: u16, k: &Kit) -> El {
    Slider::new("app-zoom", zoom as f32)
        .range(Prefs::ZOOM_MIN as f32..=Prefs::ZOOM_MAX as f32)
        .step(1.0)
        .keyboard_step(10.0)
        .label("Nível de zoom do app")
        .hide_label()
        .value_text(format!("{zoom} por cento"))
        .fill()
        .on_change_tx(|s: &mut State, value, done, tx: &mut Tx| {
            let value = value.round() as u16;
            if done {
                s.settings.zoom = None;
                s.change_prefs(|p| p.zoom = value, tx);
            } else {
                s.settings.zoom = Some(value);
            }
        })
        .build(k)
}

/// The mention preferences of the official client: how replies to the account's messages mention
/// it. 1 and 2 ask the other client to warn before changing the choice; 5 and 6 don't.
const MENTION_PREFS: [(u64, &str, &str); 5] = [
    (
        0,
        "Sem preferência",
        "Quem responde escolhe se vai @mencionar você.",
    ),
    (
        5,
        "Preferir @menção",
        "As respostas @mencionam você por padrão. Outras pessoas podem desativar sem aviso.",
    ),
    (
        1,
        "Preferir @menção, com aviso",
        "As respostas @mencionam você por padrão. Outras pessoas veem um cadeado no botão @ e precisam confirmar antes de desativar a menção.",
    ),
    (
        6,
        "Preferir não ser @mencionado",
        "As respostas não @mencionam você por padrão. Outras pessoas podem ativar sem aviso.",
    ),
    (
        2,
        "Preferir não ser @mencionado, com aviso",
        "As respostas não @mencionam você por padrão. Outras pessoas veem um cadeado no botão @ e precisam confirmar antes de ativar a menção.",
    ),
];

fn notices(s: &State, k: &Kit) -> El {
    let prefs = s.prefs.now;
    let mut page = col().w_full().gap(20.0).child(switch(
        "notify",
        "Ativar notificações no computador",
        "Usa a central de notificações do sistema operacional. Para controles por canal/comunidade, abra Comunidade nas configurações.",
        prefs.notify,
        |s, tx| s.change_prefs(|p| p.notify ^= true, tx),
        k,
    ));
    if prefs.notify {
        page = page
            .child(switch(
                "preview",
                "Prévia da mensagem",
                "Mostrar o conteúdo das mensagens nas notificações do computador.",
                prefs.preview,
                |s, tx| s.change_prefs(|p| p.preview ^= true, tx),
                k,
            ))
            .child(switch(
                "sound",
                "Som das notificações",
                "As notificações do computador tocam o som do sistema.",
                prefs.sound,
                |s, tx| s.change_prefs(|p| p.sound ^= true, tx),
                k,
            ));
    }
    page = page.child(switch(
        "badge",
        "Ativar indicador de mensagens não lidas",
        "O ícone do app no dock ou na barra de tarefas conta as menções não lidas.",
        prefs.badge,
        |s, tx| s.change_prefs(|p| p.badge ^= true, tx),
        k,
    ));
    let now = s.own.as_ref().map_or(0, |own| own.mention);
    let mut radios = rune_kit::RadioGroup::new()
        .key("mention-prefs")
        .label("Preferência de menção")
        .hide_label();
    for (flags, name, about) in MENTION_PREFS {
        radios = radios.item(
            rune_kit::RadioItem::new(name, flags == now)
                .key(format!("mention-pref-{flags}"))
                .description(about)
                .on_select(move |s: &mut State| s.pick_mention(flags)),
        );
    }
    col()
        .w_full()
        .gap(16.)
        .child(heading("Geral", k))
        .child(page)
        .child(divider(k))
        .child(heading("Preferência de menção", k))
        .child(hint(
            "Decida se as respostas @mencionam você por padrão.",
            k,
        ))
        .child(radios.build(k))
}

fn switch(
    key: &str,
    name: &str,
    about: &str,
    on: bool,
    toggle: fn(&mut State, &mut Tx),
    k: &Kit,
) -> El {
    switch_control(key, name, about, on, Some(toggle), k)
}

fn switch_control(
    key: &str,
    name: &str,
    about: &str,
    on: bool,
    toggle: Option<impl Fn(&mut State, &mut Tx) + 'static>,
    k: &Kit,
) -> El {
    let color = if on {
        k.c.bg_accent
    } else {
        Color::srgb(0x6b7280)
    };
    let knob = row()
        .absolute(if on { 22. } else { 2. }, 2.)
        .w(20.)
        .h(20.)
        .radius(10.)
        .center()
        .fill(Color::srgb(0xffffff))
        .child(icon(if on { &CHECK } else { &CLOSE }, 12.).color(color));
    let track = row()
        .w(44.)
        .h(24.)
        .radius(12.)
        .shrink_by(0.)
        .fill(color)
        .child(knob);
    let mut words = col().grow(1.0).min_w(0.0).gap(4.0).child(
        text(name.to_owned())
            .font(TextStyle {
                weight: 500.,
                ..k.ty.ui
            })
            .color(k.c.text_base)
            .w_full()
            .wrap(),
    );
    if !about.is_empty() {
        words = words.child(hint(about, k).color(k.c.text_muted));
    }
    let control = row()
        .key(key)
        .py(4.)
        .focus_ring(2., -2., k.c.border_focus)
        .w_full()
        .items_center()
        .gap(16.0)
        .child(words.a11y_hidden())
        .child(track.a11y_hidden());
    let switch = Switch::new(on, control).label(name).description(about);
    if let Some(toggle) = toggle {
        switch.on_toggle_tx(toggle).build()
    } else {
        switch.disabled(true).build()
    }
}

fn field(name: &str, control: El, k: &Kit) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(
            text(name.to_owned())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .a11y_hidden(),
        )
        .child(row().w_full().child(control))
}

fn hint(words: &str, k: &Kit) -> El {
    text(words.to_owned())
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .w_full()
        .wrap()
}

/// One of a few values. Each segment has the key `{key}-{index}`.
fn choice<T: Copy + PartialEq + 'static>(
    key: &str,
    label: &str,
    all: &'static [T],
    now: T,
    name: impl Fn(T) -> &'static str,
    pick: fn(&mut State, T, &mut Tx),
    k: &Kit,
) -> El {
    let names: Vec<&str> = all.iter().map(|one| name(*one)).collect();
    let mut control = SegmentedControl::new(&names, all.iter().position(|one| *one == now))
        .key(key)
        .label(label)
        .flat()
        .fit()
        .scrolls(true);
    for i in 0..all.len() {
        control = control
            .segment_key(i, format!("{key}-{i}"))
            .segment_active_tint(i, k.c.bg_accent, Color::srgb(0xffffff));
    }
    control
        .on_pick(move |s: &mut State, i, tx: &mut Tx| pick(s, all[i], tx))
        .build(k)
}

#[cfg(test)]
mod tests;
