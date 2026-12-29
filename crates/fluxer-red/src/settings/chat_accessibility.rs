use std::time::Duration;

use rune::{
    Color, El, Shape, Span, Speech, SpeechEvent, SpeechOptions, TextStyle, Tx, canvas, col, rich,
    row, text,
};
use rune_kit::{Button, Kit, RadioGroup, RadioItem, Select, SelectAppearance, Slider};

use crate::{
    app::State,
    people::presence_badge,
    prefs::{DmPreviewMode, Prefs, SpoilerMode, StickerAnimation, TtsRate},
};

use super::{Settings, divider, field, hint, linked_heading, slider_value, switch_control};

pub(super) const CHAT_SECTIONS: &[(&str, &str)] =
    &[("chat-display", "Exibição"), ("chat-input", "Entrada")];
pub(super) const ACCESSIBILITY_SECTIONS: &[(&str, &str)] = &[
    ("a11y-visual", "Visual"),
    ("a11y-screen-reader", "Leitor de tela"),
    ("a11y-speech", "Texto para fala"),
    ("a11y-keyboard", "Teclado"),
    ("a11y-animation", "Animação"),
    ("a11y-motion", "Movimento"),
];

fn section((key, label): (&'static str, &'static str), k: &Kit) -> El {
    linked_heading(label, k).key(key)
}

fn section_divider(k: &Kit) -> El {
    col().w_full().pt(28.).pb(4.).child(divider(k))
}

const TTS_POLL: Duration = Duration::from_millis(100);
const SAMPLE: &str =
    "Doutor, eu sou do futuro. Eu vim aqui numa máquina do tempo que você inventou.";

impl Settings {
    fn toggle_sample(&mut self, rate: TtsRate, tx: &mut Tx) {
        if self.tts_active.is_some() {
            self.stop_sample();
            return;
        }
        self.tts_failed = false;
        let speech = self.speech.get_or_insert_with(Speech::new);
        let options = SpeechOptions::default()
            .language("pt-BR")
            .rate(rate.multiplier());
        self.tts_active = Some(speech.speak(SAMPLE, &options));
        tx.wake_after(TTS_POLL);
    }

    pub(super) fn stop_sample(&mut self) {
        if let Some(speech) = &self.speech {
            speech.stop();
        }
        self.tts_active = None;
        self.tts_failed = false;
        self.tts_picker = Default::default();
    }

    pub fn poll_sample(&mut self, tx: &mut Tx) -> bool {
        let (Some(speech), Some(active)) = (&self.speech, self.tts_active) else {
            return false;
        };
        for event in speech.take_events() {
            match event {
                SpeechEvent::Finished { id } | SpeechEvent::Cancelled { id } if id == active => {
                    self.tts_active = None;
                    return true;
                }
                SpeechEvent::Failed { id, .. } if id == active => {
                    self.tts_active = None;
                    self.tts_failed = true;
                    return true;
                }
                _ => {}
            }
        }
        tx.wake_after(TTS_POLL);
        false
    }
}

fn toggle(k: &Kit, key: &str, name: &str, about: &str, on: bool, change: fn(&mut Prefs)) -> El {
    switch_control(
        key,
        name,
        about,
        on,
        Some(move |s: &mut State, tx: &mut Tx| s.change_prefs(change, tx)),
        k,
    )
}

pub(super) fn chat(s: &State, k: &Kit) -> El {
    let p = s.prefs.now;
    col().w_full().gap(20.)
        .child(section(CHAT_SECTIONS[0], k))
        .child(subheading("Exibição de mídia", k))
        .child(toggle(k, "inline-embed-media", "Quando postado como link no chat", "", p.inline_embed_media, |p| p.inline_embed_media ^= true))
        .child(divider(k))
        .child(toggle(k, "inline-attachment-media", "Quando enviado diretamente para o Fluxer", "", p.inline_attachment_media, |p| p.inline_attachment_media ^= true))
        .child(subheading("Prévias de links", k).pt(6.))
        .child(toggle(k, "render-embeds", "Mostrar conteúdos incorporados e prévias de links de sites", "", p.render_embeds, |p| p.render_embeds ^= true))
        .child(subheading("Reações", k).pt(6.))
        .child(toggle(k, "render-reactions", "Mostrar reações de emoji nas mensagens", "", p.render_reactions, |p| p.render_reactions ^= true))
        .child(subheading("Conteúdo com spoiler", k).pt(6.))
        .child(radios("render-spoilers", "Conteúdo com spoiler", p.render_spoilers, [
            (SpoilerMode::OnClick, "Ao clicar", "Mostrar conteúdo com spoiler ao clicar"),
            (SpoilerMode::Moderator, "Nos canais que eu modero", "Sempre mostrar conteúdo com spoiler em canais onde você tem a permissão \"Gerenciar mensagens\""),
            (SpoilerMode::Always, "Sempre", "Sempre mostrar conteúdo com spoiler"),
        ], |p, value| p.render_spoilers = value, k))
        .child(section_divider(k))
        .child(section(CHAT_SECTIONS[1], k))
        .child(toggle(k, "convert-emoticons", "Converter emoticons em emojis", "", p.convert_emoticons, |p| p.convert_emoticons ^= true))
}

pub(super) fn accessibility(s: &State, k: &Kit, system_motion: bool, popups: &mut Vec<El>) -> El {
    let p = s.prefs.now;
    let percent = format!("{}%", s.saturation());
    let saturation = Slider::new("saturation", s.saturation() as f32)
        .range(0.0..=100.0)
        .step(1.0)
        .keyboard_step(1.0)
        .label("Saturação")
        .hide_label()
        .value_text(percent.clone())
        .fill()
        .on_change_tx(|s: &mut State, value, done, tx: &mut Tx| {
            let value = value.round() as u8;
            s.settings.saturation = (!done).then_some(value);
            if done {
                s.change_prefs(|p| p.saturation = value, tx);
            }
        })
        .build(k);
    col().w_full().gap(24.)
        .child(preview(s, k))
        .child(section(ACCESSIBILITY_SECTIONS[0], k))
        .child(field("Saturação", col().w_full().gap(4.)
            .child(saturation_marks(s.saturation(), k))
            .child(slider_value("saturation-value", saturation, percent, k)), k))
        .child(toggle(k, "always-underline-links", "Sempre sublinhar links", "", p.always_underline_links, |p| p.always_underline_links ^= true))
        .child(toggle(k, "dim-strikethrough", "Esmaecer texto tachado", "", p.dim_strikethrough, |p| p.dim_strikethrough ^= true))
        .child(subheading("Prévias de mensagens diretas", k))
        .child(radios("dm-preview-mode", "Modo de prévia de mensagens diretas", p.dm_preview_mode, [
            (DmPreviewMode::All, "Todas as mensagens", "Mostrar prévias de mensagens em todas as conversas por mensagem direta"),
            (DmPreviewMode::Unread, "Apenas mensagens diretas não lidas", "Mostrar prévias apenas das conversas por mensagem direta com mensagens não lidas"),
            (DmPreviewMode::None, "Nenhum", "Não mostrar prévias de mensagens na lista de conversas por mensagem direta"),
        ], |p, mode| p.dm_preview_mode = mode, k))
        .child(section_divider(k))
        .child(section(ACCESSIBILITY_SECTIONS[1], k))
        .child(toggle(k, "announce-new-messages", "Anunciar novas mensagens", "Permitir que leitores de tela anunciem novas mensagens assim que elas chegam no canal aberto. Os sons de notificação não serão afetados.", p.announce_new_messages, |p| p.announce_new_messages ^= true))
        .child(section_divider(k))
        .child(section(ACCESSIBILITY_SECTIONS[2], k))
        .child(speech_controls(s, k, popups))
        .child(section_divider(k))
        .child(section(ACCESSIBILITY_SECTIONS[3], k))
        .child(toggle(k, "chat-focus-ring", "Mostrar anel de foco na caixa de texto do chat", "", p.chat_focus_ring, |p| p.chat_focus_ring ^= true))
        .child(toggle(k, "show-context-menu-shortcuts", "Mostrar atalhos do menu de contexto", "", p.show_context_menu_shortcuts, |p| p.show_context_menu_shortcuts ^= true))
        .child(section_divider(k))
        .child(section(ACCESSIBILITY_SECTIONS[4], k))
        .child(toggle(k, "animate-emojis", "Reproduzir emojis animados", "", p.animate_emojis, |p| p.animate_emojis ^= true))
        .child(toggle(k, "gif-auto-play", "Reproduzir GIFs automaticamente quando o Fluxer estiver em foco", "", p.gif_auto_play, |p| p.gif_auto_play ^= true))
        .child(toggle(k, "gif-picker-auto-play", "Reproduzir GIFs no seletor de GIFs", "Quando desativado, os GIFs no seletor mostram uma imagem estática até você passar o cursor sobre eles.", p.gif_picker_auto_play, |p| p.gif_picker_auto_play ^= true))
        .child(subheading("Animações de figurinhas", k))
        .child(radios("sticker-animation", "Preferência de animação de figurinhas", p.sticker_animation, [
            (StickerAnimation::Always, "Sempre animar", "As figurinhas serão sempre animadas"),
            (StickerAnimation::Interact, "Animar ao interagir", "As figurinhas serão animadas quando você passar o mouse ou interagir com elas"),
            (StickerAnimation::Never, "Nunca animar", "Figurinhas nunca serão animadas"),
        ], |p, value| p.sticker_animation = value, k))
        .child(section_divider(k))
        .child(section(ACCESSIBILITY_SECTIONS[5], k))
        .child(toggle(k, "sync-reduced-motion", "Sincronizar configuração de movimento reduzido com o sistema", "Use a preferência de movimento reduzido do sistema deste dispositivo ou personalize abaixo.", p.sync_reduced_motion, |p| p.sync_reduced_motion ^= true))
        .child(switch_control(
            "reduced-motion", "Reduzir movimento",
            if p.sync_reduced_motion {
                "Desativar animações e transições. Atualmente controlado pelas configurações do seu sistema."
            } else {
                "Desativar animações e transições em todo o app."
            },
            if p.sync_reduced_motion { system_motion } else { p.reduced_motion },
            (!p.sync_reduced_motion).then_some(|s: &mut State, tx: &mut Tx| s.change_prefs(|p| p.reduced_motion ^= true, tx)),
            k,
        ))
        .child(toggle(k, "keep-interaction-unfocused", "Manter a interação completa quando a janela estiver sem foco", "Manter animações, reprodução de GIFs, efeitos ao passar o mouse e dicas de ferramentas em funcionamento enquanto a janela estiver sem foco.", p.keep_interaction_unfocused, |p| p.keep_interaction_unfocused ^= true))
}

fn speech_controls(s: &State, k: &Kit, popups: &mut Vec<El>) -> El {
    let label = "Velocidade da reprodução de fala";
    let select = Select::new("tts-rate", &TtsRate::OPTIONS.map(|(_, label, _)| label))
        .appearance(SelectAppearance::Field)
        .width(88.)
        .label(label)
        .current(Some(s.prefs.now.tts_rate.label()))
        .open_state(&s.settings.tts_picker, |s: &mut State| {
            &mut s.settings.tts_picker
        })
        .on_choose(|s: &mut State, label, tx| {
            if let Some((rate, _, _)) = TtsRate::OPTIONS
                .into_iter()
                .find(|(_, option, _)| *option == label)
            {
                s.settings.stop_sample();
                s.change_prefs(|p| p.tts_rate = rate, tx);
            }
        })
        .build(k, popups);
    let action = if s.settings.tts_active.is_some() {
        "Silenciar amostra"
    } else {
        "Reproduzir amostra"
    };
    let description = if s.settings.tts_failed {
        if cfg!(target_os = "linux") {
            "A reprodução de fala falhou. Verifique se o Speech Dispatcher (speech-dispatcher) está instalado e em execução e se a saída de áudio está funcionando."
        } else {
            "A reprodução de fala falhou. Tente novamente ou verifique se a saída de áudio está funcionando."
        }
    } else {
        "Ouça a frase de exemplo falada na velocidade escolhida."
    };
    col()
        .w_full()
        .gap(16.)
        .child(
            row()
                .w_full()
                .gap(12.)
                .items_center()
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(4.)
                        .child(text(label).font(k.ty.ui_medium).color(k.c.text_base).wrap())
                        .child(hint("Escolha uma velocidade para o texto falado.", k)),
                )
                .child(select.shrink_by(0.)),
        )
        .child(
            col()
                .w_full()
                .gap(8.)
                .child(
                    row().child(
                        Button::new(action)
                            .on_press(|s: &mut State, tx: &mut Tx| {
                                s.settings.toggle_sample(s.prefs.now.tts_rate, tx);
                            })
                            .build(k)
                            .key("tts-sample"),
                    ),
                )
                .child(hint(description, k)),
        )
}

fn subheading(name: &'static str, k: &Kit) -> El {
    text(name)
        .font(k.ty.body_medium)
        .color(k.c.text_base)
        .w_full()
        .wrap()
}

fn saturation_marks(current: u8, k: &Kit) -> El {
    row()
        .w_full()
        .pr(56.)
        .justify_between()
        .a11y_hidden()
        .children((0..=100).step_by(10).map(|mark| {
            let color = if mark == current {
                k.c.success.icon
            } else {
                k.c.text_muted
            };
            col()
                .items_center()
                .gap(2.)
                .child(
                    text(format!("{mark}%"))
                        .font(TextStyle {
                            size: k.ty.small_medium.size * 0.8,
                            ..k.ty.small_medium
                        })
                        .color(color),
                )
                .child(row().w(1.).h(4.).fill(color))
        }))
}

fn radios<T: Copy + PartialEq + 'static>(
    key: &str,
    label: &str,
    current: T,
    choices: [(T, &str, &str); 3],
    change: fn(&mut Prefs, T),
    k: &Kit,
) -> El {
    let mut group = RadioGroup::new()
        .key(key)
        .label(label)
        .hide_label()
        .gap(22.);
    for (index, (value, name, about)) in choices.into_iter().enumerate() {
        group = group.item(
            RadioItem::new(name, current == value)
                .key(format!("{key}-{index}"))
                .description(about)
                .on_select_tx(move |s: &mut State, tx| s.change_prefs(|p| change(p, value), tx)),
        );
    }
    group.build(k)
}

fn preview(s: &State, k: &Kit) -> El {
    let avatar = |size: f32, color| {
        row()
            .size(size, size)
            .shrink_by(0.)
            .radius(size / 2.)
            .center()
            .fill(color)
            .child(
                canvas(
                    Shape::new()
                        .view_box(512., 512.)
                        .fill_svg(include_str!("../../assets/fluxer-waves.path"), Color::WHITE),
                )
                .size(size, size)
                .a11y_hidden(),
            )
    };
    let mut statuses = row().gap(8.).items_center();
    for (status, color) in [
        ("online", k.c.success.icon),
        ("dnd", k.c.danger.icon),
        ("idle", k.c.warning.icon),
    ] {
        statuses = statuses
            .child(avatar(28., k.c.bg_accent).child(presence_badge(status, color, k.c.page)));
    }
    let lead = "Isto mostra como os links aparecem: ";
    let url = "https://fluxer.com/";
    let mut link = Span::new(lead.len(), lead.len() + url.len()).color(k.c.text_accent);
    if s.prefs.now.always_underline_links {
        link.underline = Some(k.c.text_accent);
    }
    col()
        .key("accessibility-preview")
        .w_full()
        .padding(16.)
        .gap(20.)
        .fill(if k.dark { k.c.page } else { k.c.layer_01 })
        .border(1., k.c.border_base)
        .radius(8.)
        .child(
            col().gap(8.).child(
                row()
                    .gap(10.)
                    .items_center()
                    .child(
                        col()
                            .min_w(0.)
                            .px(10.)
                            .py(8.)
                            .radius(6.)
                            .fill(k.c.bg_accent)
                            .child(
                                text("Botão de pré-visualização")
                                    .font(k.ty.small_medium)
                                    .color(Color::WHITE)
                                    .wrap(),
                            ),
                    )
                    .child(statuses),
            ),
        )
        .child(
            row()
                .w_full()
                .gap(10.)
                .items_start()
                .child(avatar(40., k.c.warning.icon))
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .child(
                            row()
                                .w_full()
                                .flex_wrap()
                                .gap(6.)
                                .items_center()
                                .child(
                                    text("Marina Costa")
                                        .font(k.ty.ui_medium)
                                        .color(k.c.danger.icon),
                                )
                                .child(
                                    text("Hoje às 15:55").font(k.ty.small).color(k.c.text_muted),
                                ),
                        )
                        .child(
                            rich(format!("{lead}{url}"), vec![link])
                                .key("accessibility-preview-link")
                                .font(k.ty.ui)
                                .color(k.c.text_base)
                                .w_full()
                                .wrap(),
                        ),
                ),
        )
}
