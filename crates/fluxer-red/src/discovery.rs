//! The instance's public community directory. Its lifetime follows the Explore route.
use crate::{app::State, avatars, glyphs, session::Session};
use fluxer_red_net::{
    Asset,
    discovery::{Category, DiscoveryQuery, DiscoveryResults, Listing},
};
use rune::{El, ScrollSpec, TextEdit, Tx, col, icon, image::SurfaceFit, row, text};
use rune_kit::{Button, Dialog, Kit, Menu, MenuItem, TextInput};

#[derive(Default)]
pub struct Discovery {
    pub disabled: bool,
    active: bool,
    list_key: u64,
    request: u64,
    input: TextEdit,
    query: DiscoveryQuery,
    categories: Vec<Category>,
    results: DiscoveryResults,
    loading: bool,
    failed: bool,
    languages: bool,
    preview: Option<usize>,
    join_request: u64,
    joining: bool,
    join_failed: bool,
}

fn artwork(g: &Listing) -> [Option<Asset>; 2] {
    [
        g.icon.as_ref().map(|hash| Asset::Icon {
            community: g.id.clone(),
            hash: hash.clone(),
        }),
        g.banner.as_ref().map(|hash| Asset::CommunityBanner {
            community: g.id.clone(),
            hash: hash.clone(),
        }),
    ]
}

impl Discovery {
    pub fn assets(&self) -> impl Iterator<Item = Asset> + '_ {
        self.results.guilds.iter().rev().flat_map(artwork).flatten()
    }

    pub fn reset(&mut self) {
        *self = Self {
            request: self.request + 1,
            join_request: self.join_request + 1,
            ..Default::default()
        };
    }

    pub fn leave(&mut self) {
        if self.active {
            let disabled = self.disabled;
            self.reset();
            self.disabled = disabled;
        }
    }

    pub fn receive(
        &mut self,
        request: u64,
        categories: Option<Vec<Category>>,
        result: Option<DiscoveryResults>,
    ) -> bool {
        if request != self.request || !self.loading {
            return false;
        }
        self.loading = false;
        if let Some(list) = categories {
            self.categories = list;
        }
        let Some(mut page) = result else {
            self.failed = true;
            return false;
        };
        if page.guilds.is_empty() {
            page.total = self.query.offset;
        }
        if self.query.offset > 0 {
            self.results.guilds.append(&mut page.guilds);
            self.results.total = page.total;
        } else {
            self.results = page;
        }
        true
    }
}

impl State {
    fn explore(&mut self, tx: &mut Tx) {
        if self.home.exploring || self.discovery.disabled {
            return;
        }
        self.discovery.reset();
        self.home.explore();
        self.follow_home(tx);
        self.discover(0);
    }

    fn discover(&mut self, offset: usize) {
        let d = &mut self.discovery;
        d.active = true;
        d.request += 1;
        d.query.offset = offset;
        d.loading = true;
        d.failed = false;
        d.languages = false;
        if offset == 0 {
            d.list_key = d.request;
            d.results = Default::default();
        }
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.discover(
                d.request,
                account.token.clone(),
                d.query.clone(),
                d.categories.is_empty(),
            );
        }
    }

    fn submit_discovery(&mut self) {
        let d = &mut self.discovery;
        let mut units = 0;
        let query: String = d
            .input
            .text
            .trim()
            .chars()
            .take_while(|ch| {
                units += ch.len_utf16();
                units <= 100
            })
            .collect();
        if query != d.input.text {
            d.input = TextEdit::new(query.clone());
        }
        d.query.query = query;
        self.discover(0);
    }

    fn open_discovered(&mut self, tx: &mut Tx) {
        let Some(g) = self
            .discovery
            .preview
            .and_then(|index| self.discovery.results.guilds.get(index))
        else {
            return;
        };
        if self.discovery.joining {
            return;
        }
        let id = g.id.clone();
        if self
            .directory()
            .is_some_and(|dir| dir.communities.iter().any(|c| c.id == id))
        {
            self.social.friends_open = false;
            self.home.go_to(Some(id));
            self.follow_home(tx);
        } else if let (Some(service), Session::SignedIn { account, .. }) =
            (&self.service, &self.session)
        {
            self.discovery.joining = true;
            self.discovery.join_failed = false;
            self.discovery.join_request += 1;
            service.join_discovered(self.discovery.join_request, account.token.clone(), id);
        }
    }

    pub fn discovery_joined(&mut self, request: u64, id: String, ok: bool, tx: &mut Tx) {
        if !self.home.exploring || !self.discovery.joining || self.discovery.join_request != request
        {
            return;
        }
        self.discovery.joining = false;
        self.discovery.join_failed = !ok;
        if ok {
            self.discovery.preview = None;
            self.social.pending_community = Some((id, None));
            self.apply_pending_social(tx);
        }
    }
}

pub fn button(active: bool, k: &Kit) -> El {
    let tile = col()
        .key("discover")
        .w(44.)
        .h(44.)
        .shrink_by(0.)
        .center()
        .radius(if active { 13.2 } else { 22. })
        .hover_radius(13.2)
        .role("listitem")
        .a11y_selected(active)
        .label("Explorar comunidades")
        .help("Explorar comunidades")
        .focusable(true)
        .focus_ring(2., 2., k.c.border_focus)
        .on_press(State::explore)
        .child(icon(&glyphs::COMPASS, 20.).color(if active { k.c.white } else { k.c.text_base }));
    if active {
        tile.fill(rune::Color::srgb(0x413cdd))
    } else {
        tile.border(1.5, k.c.border_base)
            .border_dash(4., 4.)
            .hover_fill(k.c.layer_02)
    }
}

pub fn sidebar(k: &Kit) -> El {
    let mut heading = k.ty.body_medium;
    heading.size *= 1.25;
    heading.weight = 700.;
    let mut nav_style = k.ty.body;
    nav_style.weight = 500.;
    let items = [
        ("Comunidades", &glyphs::USERS_THREE),
        ("Aplicativos", &glyphs::APP_WINDOW),
        ("Temas", &glyphs::PALETTE),
    ];
    let nav = items.into_iter().enumerate().map(|(i, (name, glyph))| {
        let color = if i == 0 {
            k.c.text_base
        } else {
            k.c.text_faint
        };
        let item = row()
            .w_full()
            .h(44.)
            .items_center()
            .px(8.)
            .gap(12.)
            .radius(8.)
            .child(icon(glyph, 20.).color(color))
            .child(
                text(name)
                    .font(nav_style)
                    .color(color)
                    .truncate()
                    .grow(1.)
                    .min_w(0.),
            );
        if i == 0 {
            item.fill(k.c.layer_03).a11y_selected(true)
        } else {
            item.child(
                row().px(6.).py(2.).radius(4.).fill(k.c.layer_02).child(
                    text("Em breve")
                        .font(k.ty.small_medium)
                        .color(k.c.text_faint),
                ),
            )
        }
    });
    col()
        .w_full()
        .h_full()
        .child(
            row()
                .w_full()
                .h(56.)
                .items_center()
                .px(16.)
                .border_sides([0., 0., 1., 0.], k.c.border_muted)
                .child(text("Explorar").font(heading).color(k.c.text_base)),
        )
        .child(col().w_full().padding(8.).gap(4.).children(nav))
}

fn category(d: &Discovery, id: Option<u32>, label: String, k: &Kit) -> El {
    let selected = d.query.category == id;
    let mut style = k.ty.ui;
    style.weight = 500.;
    let tab = row()
        .key(format!("discover-category-{id:?}"))
        .h(32.)
        .shrink_by(0.)
        .px(12.)
        .center()
        .radius(8.)
        .role("button")
        .label(label.clone())
        .a11y_selected(selected)
        .focusable(true)
        .focus_ring(2., 0., k.c.border_focus)
        .on_press(move |s: &mut State, _: &mut Tx| {
            s.discovery.query.category = id;
            s.discover(0);
        })
        .child(text(label).font(style).truncate().color(if selected {
            k.c.text_base
        } else {
            k.c.text_faint
        }));
    if selected {
        tab.fill(k.c.layer_03)
    } else {
        tab.hover_fill(k.c.layer_02)
    }
}

fn tabs(d: &Discovery, k: &Kit, counts: bool) -> El {
    let label = |name: &str, id: Option<u32>| {
        if counts && let Some(list) = &d.results.category_counts {
            let n: usize = list
                .iter()
                .filter(|entry| match id {
                    Some(id) => entry.category_type == id,
                    None => d
                        .categories
                        .iter()
                        .any(|c| c.id == entry.category_type && c.listed_in_all != Some(false)),
                })
                .map(|e| e.count)
                .sum();
            format!("{name}  {n}")
        } else {
            name.to_owned()
        }
    };
    let group = if counts {
        col().w_full()
    } else {
        row().grow(1.).min_w(0.).h(34.).items_center().scroll_x()
    };
    group
        .gap(4.)
        .focus_group()
        .child(category(d, None, label("Todos", None), k))
        .children(d.categories.iter().map(|c| {
            category(
                d,
                Some(c.id),
                label(
                    CATEGORY_NAMES
                        .get(c.id as usize)
                        .copied()
                        .unwrap_or(&c.name),
                    Some(c.id),
                ),
                k,
            )
        }))
}

fn clear(s: &mut State, _: &mut Tx) {
    s.discovery.input = Default::default();
    s.submit_discovery();
}

fn header(d: &Discovery, width: f32, k: &Kit) -> El {
    let left = if d.query.query.is_empty() {
        tabs(d, k, false)
    } else {
        row()
            .grow(1.)
            .min_w(0.)
            .gap(8.)
            .items_center()
            .child(
                glyphs::button(&glyphs::ARROW_LEFT, "Voltar", k)
                    .on_press(clear)
                    .build(k),
            )
            .child(
                text(format!("Resultados para “{}”", d.query.query))
                    .font(k.ty.body_medium)
                    .color(k.c.text_base)
                    .truncate()
                    .min_w(0.),
            )
    };
    let field = TextInput::new(&d.input)
        .label("Pesquisar comunidades")
        .placeholder("Pesquisar comunidades")
        .width(None)
        .height(32.)
        .text_style(k.ty.ui)
        .plain()
        .leading_icon(&glyphs::MAGNIFYING_GLASS);
    let field = if d.input.text.is_empty() {
        field
    } else {
        field.clear_button()
    };
    let field = field
        .on_action(clear)
        .on_edit(|s: &mut State| &mut s.discovery.input)
        .on_submit(|s: &mut State, _| s.submit_discovery())
        .build(k);
    let language = LANGUAGES
        .iter()
        .find(|(code, _)| Some(*code) == d.query.language.as_deref())
        .map_or_else(
            || "Filtrar por idioma".to_owned(),
            |(_, name)| format!("Filtrando por {name}"),
        );
    row()
        .w_full()
        .h(56.)
        .shrink_by(0.)
        .px(16.)
        .items_center()
        .gap(12.)
        .border_sides([0., 0., 1., 0.], k.c.border_muted)
        .child(left)
        .child(
            row()
                .key("discover-search")
                .w((width * 0.5).min(244.))
                .shrink_by(0.)
                .h(36.)
                .items_center()
                .radius(12.)
                .fill(k.c.layer_01)
                .border(1., k.c.border_base)
                .child(field),
        )
        .child(
            Menu::new("discover-languages")
                .open(d.languages)
                .trigger(
                    glyphs::button(&glyphs::TRANSLATE, language, k)
                        .on_press(|s: &mut State| s.discovery.languages = !s.discovery.languages)
                        .build(k)
                        .key("discover-language"),
                )
                .build_trigger(k),
        )
}

// Fluxer uses the last decimal digit of the guild ID when no banner is set.
fn tint(id: &str) -> rune::Color {
    const TINTS: [u32; 10] = [
        0xa99adf, 0x93b7e0, 0x8fc9c6, 0x9ac9a4, 0xbfcb92, 0xdfc194, 0xe0a894, 0xdd9caa, 0xcd9ac9,
        0x9ba4dd,
    ];
    let index = id
        .chars()
        .next_back()
        .and_then(|v| v.to_digit(10))
        .unwrap_or(0);
    rune::Color::srgb(TINTS[index as usize])
}

fn count(n: u64) -> String {
    let mut value = n.to_string();
    for pos in (1..value.len()).rev().skip(2).step_by(3) {
        value.insert(pos, '.');
    }
    value
}

fn card(s: &State, g: &Listing, index: usize, width: f32, k: &Kit) -> El {
    let [avatar, banner] = artwork(g);
    let mut top = col().w_full().h(120.).fill(tint(&g.id));
    if let Some(img) = banner.and_then(|asset| s.avatars.get(&asset)) {
        top = top.pixels_fit(img.pixels(), SurfaceFit::Fill);
    }
    let line = rune::Color::srgb(if k.dark { 0x343239 } else { 0xcbced3 });
    let stat = |color, label: String| {
        row()
            .items_center()
            .gap(4.)
            .min_w(0.)
            .child(col().w(8.).h(8.).radius(4.).fill(color))
            .child(
                text(label)
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .truncate(),
            )
    };
    col()
        .key(format!("discover-card-{index}"))
        .w(width)
        .shrink_by(0.)
        .radius(8.)
        .clip_rounded(8.)
        .padding(1.)
        .fill(k.c.page)
        .hover_fill(k.c.layer_01)
        .border(1., line)
        .role("button")
        .focusable(true)
        .focus_ring(2., 0., k.c.border_focus)
        .label(format!("Prévia de {}", g.name))
        .on_press(move |s: &mut State, _: &mut Tx| {
            s.discovery.preview = Some(index);
            s.discovery.join_failed = false;
        })
        .child(top)
        .child(
            col()
                .w_full()
                .pt(40.)
                .px(16.)
                .pb(16.)
                .gap(8.)
                .child(
                    text(g.name.clone())
                        .font(k.ty.body_medium.lh(20.))
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(
                        g.description
                            .clone()
                            .unwrap_or_else(|| "Sem descrição.".into()),
                    )
                    .font(k.ty.ui.lh(21.))
                    .color(rune::Color::srgb(if k.dark { 0xe5e4e9 } else { 0x4e535f }))
                    .max_lines(4)
                    .h(84.),
                ),
        )
        .child(
            row()
                .w_full()
                .h(39.)
                .px(16.)
                .gap(12.)
                .items_center()
                .border_sides([1., 0., 0., 0.], line)
                .child(stat(
                    k.c.success.icon,
                    format!("{} online", count(g.online_count)),
                ))
                .child(stat(
                    k.c.text_faint,
                    format!("{} membros", count(g.member_count)),
                )),
        )
        .child(
            col()
                .w(62.)
                .h(62.)
                .center()
                .absolute(14., 90.)
                .radius(31.)
                .fill(k.c.page)
                .child(
                    if avatar.as_ref().is_some_and(|a| s.avatars.get(a).is_some()) {
                        avatars::face(s, avatar, &g.name, 56., k)
                    } else {
                        let mut font = k.ty.body;
                        font.size *= 1.25;
                        font.weight = 500.;
                        col()
                            .w(56.)
                            .h(56.)
                            .radius(28.)
                            .fill(rune::Color::srgb(if k.dark { 0x2a2730 } else { 0xdee0e4 }))
                            .center()
                            .child(
                                text(crate::home::initials(&g.name))
                                    .font(font)
                                    .color(k.c.text_faint),
                            )
                    },
                ),
        )
}

const LANGUAGES: &[(&str, &str)] = &[
    ("", "Todos os idiomas"),
    ("ar", "العربية"),
    ("bg", "Български"),
    ("cs", "Čeština"),
    ("da", "Dansk"),
    ("de", "Deutsch"),
    ("el", "Ελληνικά"),
    ("en-US", "English"),
    ("es-ES", "Español (España)"),
    ("es-419", "Español (Latinoamérica)"),
    ("fi", "Suomi"),
    ("fr", "Français"),
    ("he", "עברית"),
    ("hi", "हिन्दी"),
    ("hr", "Hrvatski"),
    ("hu", "Magyar"),
    ("id", "Bahasa Indonesia"),
    ("it", "Italiano"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("lt", "Lietuvių"),
    ("nl", "Nederlands"),
    ("no", "Norsk"),
    ("pl", "Polski"),
    ("pt-BR", "Português (Brasil)"),
    ("ro", "Română"),
    ("ru", "Русский"),
    ("sv-SE", "Svenska"),
    ("th", "ไทย"),
    ("tr", "Türkçe"),
    ("uk", "Українська"),
    ("vi", "Tiếng Việt"),
    ("zh-CN", "中文 (简体)"),
    ("zh-TW", "中文 (繁體)"),
];

pub fn page(s: &State, width: f32, window: f32, k: &Kit, inset: f32) -> El {
    let d = &s.discovery;
    let filters = !d.query.query.is_empty();
    let separate = filters && window > 960. && width > 620.;
    let space = (width - 32. - if separate { 252. } else { 0. }).max(190.);
    let columns = (((space + 16.) / 336.) as usize).clamp(1, 4);
    let card_width = ((space + 16.) / columns as f32 - 16.).min(400.);
    let grid_width = columns as f32 * (card_width + 16.) - 16.;
    let mut grid = col().gap(16.).items_center().grow(1.).min_w(0.).children(
        d.results
            .guilds
            .chunks(columns)
            .enumerate()
            .map(|(i, group)| {
                row().w(grid_width).shrink_by(0.).gap(16.).children(
                    group
                        .iter()
                        .enumerate()
                        .map(|(j, g)| card(s, g, i * columns + j, card_width, k)),
                )
            }),
    );
    if d.failed {
        grid = grid
            .child(
                text("Não foi possível carregar as comunidades")
                    .font(k.ty.body_medium)
                    .color(k.c.text_base),
            )
            .child(
                Button::new("Tentar de novo")
                    .on_press(|s: &mut State, _: &mut Tx| s.discover(s.discovery.query.offset))
                    .build(k),
            );
    } else if d.loading {
        grid = grid.child(text("Carregando…").font(k.ty.ui).color(k.c.text_faint));
    } else if d.results.guilds.is_empty() {
        let filtered = filters || d.query.category.is_some() || d.query.language.is_some();
        let (title, help, glyph) = if filtered {
            (
                "Nenhuma comunidade encontrada",
                "Tente outro termo, categoria ou idioma.",
                &glyphs::MAGNIFYING_GLASS,
            )
        } else {
            (
                "Nada para explorar ainda",
                "Não há comunidades listadas agora. Volte mais tarde.",
                &glyphs::COMPASS,
            )
        };
        grid = grid
            .pt(48.)
            .child(icon(glyph, 56.).color(k.c.text_muted))
            .child(text(title).font(k.ty.body_medium).color(k.c.text_base))
            .child(text(help).font(k.ty.ui).color(k.c.text_faint));
    }
    let mut body = if separate { row() } else { col() };
    if filters && !separate {
        body = body.child(row().w_full().h(34.).child(tabs(d, k, false)));
    }
    body = body.child(grid);
    if separate {
        body = body.child(
            col()
                .w(232.)
                .shrink_by(0.)
                .gap(8.)
                .child(
                    text("Categorias")
                        .font(k.ty.body_medium)
                        .color(k.c.text_base),
                )
                .child(tabs(d, k, true)),
        );
    }
    let body = body.w_full().gap(20.).shrink_by(0.);
    let mut scroll = col()
        .key(format!("discover-list-{}", d.list_key))
        .grow(1.)
        .min_h(0.)
        .w_full()
        .px(16.)
        .pt(20.)
        .pb(32.)
        .scroll(ScrollSpec::default())
        .child(body);
    if !d.failed && !d.loading && d.results.guilds.len() < d.results.total {
        scroll = scroll.on_scroll_tail_gap_if(400., |s: &mut State, far| {
            let d = &s.discovery;
            if far || d.loading || d.failed || d.results.guilds.len() >= d.results.total {
                return false;
            }
            s.discover(d.results.guilds.len());
            true
        });
    }
    col()
        .key("page")
        .w_full()
        .h_full()
        .fill(k.c.bg_base)
        .child(header(d, width - inset + 16., k).pl(inset))
        .child(scroll)
}

pub fn overlay(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let d = &s.discovery;
    if !s.home.exploring {
        return;
    }
    if d.languages {
        let mut menu = Menu::new("discover-languages")
            .open(true)
            .on_close(|s: &mut State| s.discovery.languages = false);
        for &(code, name) in LANGUAGES {
            let selected = d.query.language.as_deref().unwrap_or_default() == code;
            menu = menu.item(
                MenuItem::new(name)
                    .key(format!("language-{code}"))
                    .radio(selected)
                    .on_select_tx(move |s: &mut State, _: &mut Tx| {
                        s.discovery.query.language = (!code.is_empty()).then(|| code.to_owned());
                        s.discover(0);
                    }),
            );
        }
        menu.build_overlay(k, layer);
    }
    if let Some(g) = d.preview.and_then(|i| d.results.guilds.get(i)) {
        let member = s
            .directory()
            .is_some_and(|dir| dir.communities.iter().any(|c| c.id == g.id));
        let label = if member {
            "Abrir comunidade"
        } else if d.joining {
            "Entrando…"
        } else {
            "Entrar na comunidade"
        };
        let mut content = col()
            .w_full()
            .padding(20.)
            .gap(12.)
            .child(avatars::face(s, artwork(g)[0].clone(), &g.name, 64., k))
            .child(
                text(g.name.clone())
                    .font(k.ty.body_medium)
                    .color(k.c.text_base),
            )
            .child(
                text(
                    g.description
                        .clone()
                        .unwrap_or_else(|| "Sem descrição.".into()),
                )
                .font(k.ty.ui)
                .color(k.c.text_muted),
            )
            .child(
                text(format!(
                    "{} online   {} membros",
                    count(g.online_count),
                    count(g.member_count)
                ))
                .font(k.ty.ui)
                .color(k.c.text_muted),
            )
            .child(
                text(g.custom_tags.join("  ·  "))
                    .font(k.ty.small_medium)
                    .color(k.c.text_faint),
            );
        if d.join_failed {
            content = content.child(
                text("Não foi possível entrar. Tente de novo.")
                    .font(k.ty.ui)
                    .color(k.c.danger.icon),
            );
        }
        Dialog::new("community-preview", "Prévia da comunidade")
            .open(true)
            .width(440.)
            .fit()
            .on_close(|s: &mut State| s.discovery.preview = None)
            .body_scrollable(true)
            .child(content.shrink_by(0.))
            .footer(
                Button::new(label)
                    .disabled(d.joining)
                    .on_press(State::open_discovered)
                    .build(k)
                    .key("discover-join"),
            )
            .build(k, layer);
    }
}

pub fn sample_scene(s: &mut State) {
    s.home.exploring = true;
    s.discovery.active = true;
    s.discovery.categories = CATEGORY_NAMES
        .into_iter()
        .enumerate()
        .map(|(i, t)| Category {
            id: i as u32,
            name: t.into(),
            listed_in_all: None,
        })
        .collect();
    s.discovery.results.guilds = [
        (
            "1400000000000000000",
            "Pixel Arcade",
            "Find a team and play together on Fridays.",
            12400,
            843,
        ),
        (
            "1400000000000000001",
            "Indie Sound",
            "Discover a new artist every week.",
            11100,
            748,
        ),
        (
            "1400000000000000002",
            "The Lounge",
            "Share memes, chat and make new friends.",
            9800,
            653,
        ),
        (
            "1400000000000000003",
            "Language Café",
            "Practice English, Spanish and Portuguese.",
            8500,
            558,
        ),
        (
            "1400000000000000004",
            "Open Code",
            "Build open source projects together.",
            7200,
            463,
        ),
        (
            "1400000000000000005",
            "Sketch Club",
            "A daily drawing challenge for all levels.",
            5900,
            368,
        ),
        (
            "1400000000000000006",
            "Manga Corner",
            "Read a chapter and join the discussion.",
            4600,
            273,
        ),
        (
            "1400000000000000007",
            "Film Society",
            "Watch classics and share your reviews.",
            3300,
            178,
        ),
        (
            "1400000000000000008",
            "Weekend Hikes",
            "Plan a trip and share your trail photos.",
            2000,
            83,
        ),
    ]
    .into_iter()
    .map(
        |(id, name, description, member_count, online_count)| Listing {
            id: id.into(),
            name: name.into(),
            description: Some(description.into()),
            member_count,
            online_count,
            ..Default::default()
        },
    )
    .collect();
    s.discovery.results.total = s.discovery.results.guilds.len();
}
const CATEGORY_NAMES: [&str; 9] = [
    "Jogos",
    "Música",
    "Entretenimento",
    "Educação",
    "Ciência e tecnologia",
    "Streamers, criadores de vídeo e artistas",
    "Anime e mangá",
    "Filmes e TV",
    "Outros",
];

#[cfg(test)]
mod tests {
    #[test]
    fn search_does_not_split_a_surrogate_pair_at_the_api_limit() {
        let mut s = State::new();
        s.discovery.input = TextEdit::new(format!("{}𐐀", "a".repeat(99)));
        s.submit_discovery();
        assert_eq!(s.discovery.query.query, "a".repeat(99));
        assert_eq!(s.discovery.input.text, s.discovery.query.query);
    }
    #[test]
    fn clearing_a_draft_preserves_language() {
        let mut s = State::new();
        s.discovery.query.language = Some("en-US".into());
        s.submit_discovery();
        assert_eq!(s.discovery.query.language.as_deref(), Some("en-US"));
    }
    use super::*;

    fn page(id: &str) -> DiscoveryResults {
        DiscoveryResults {
            guilds: vec![Listing {
                id: id.into(),
                ..Default::default()
            }],
            total: 2,
            category_counts: None,
        }
    }

    #[test]
    fn stale_search_pages_cannot_replace_a_new_query_or_cross_accounts() {
        let mut s = State::new();
        s.discovery.input.text = " pixel ".into();
        s.submit_discovery();
        let stale = s.discovery.request;
        s.discovery.input.text = "arcade".into();
        s.submit_discovery();
        let current = s.discovery.request;
        assert_eq!(s.discovery.query.query, "arcade");
        assert!(!s.discovery.receive(stale, None, Some(page("1"))));
        assert!(s.discovery.receive(current, None, Some(page("2"))));
        s.discover(1);
        assert!(
            s.discovery
                .receive(s.discovery.request, None, Some(page("3")))
        );
        assert_eq!(s.discovery.results.guilds.len(), 2);
        assert_eq!(s.discovery.results.guilds[0].id, "2");
        s.discover(0);
        let old_account = s.discovery.request;
        s.discovery.reset();
        s.discover(0);
        assert!(!s.discovery.receive(old_account, None, Some(page("4"))));
        assert!(s.discovery.results.guilds.is_empty());
    }

    #[test]
    fn failed_page_keeps_existing_cards_and_retry_stops_at_an_empty_page() {
        let mut s = State::new();
        s.discover(0);
        s.discovery
            .receive(s.discovery.request, None, Some(page("1")));
        s.discover(1);
        s.discovery.receive(s.discovery.request, None, None);
        assert!(s.discovery.failed);
        assert_eq!(s.discovery.results.guilds.len(), 1);
        s.discover(1);
        s.discovery
            .receive(s.discovery.request, None, Some(DiscoveryResults::default()));
        assert!(!s.discovery.failed);
        assert_eq!(s.discovery.results.total, 1);
    }

    #[test]
    fn localised_counts_and_tints_match_the_directory() {
        assert_eq!(count(843), "843");
        assert_eq!(count(12_400), "12.400");
        assert_eq!(count(1_000_001), "1.000.001");
        assert_eq!(tint("1400000000000000001"), rune::Color::srgb(0x93b7e0));
    }
}
