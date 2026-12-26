//! Fluxer (fluxerapp/fluxer 7369c27, AGPL-3.0-or-later), fluxer_app/src/media/data/emojis.json
//! in upstream order with Portuguese search terms. Phosphor Icons 2.1.1 (assets/LICENSE-Phosphor.txt).
use rune::Icon;
use std::sync::LazyLock;

pub(super) struct Choice {
    pub group: &'static str,
    pub tone: bool,
    pub glyph: &'static str,
    pub aliases: &'static str,
    pub name: &'static str,
    pub search: String,
}

pub(super) static CHOICES: LazyLock<Vec<Choice>> = LazyLock::new(|| {
    include_str!("../../assets/emoji.tsv")
        .lines()
        .map(|line| {
            let mut fields = line.splitn(6, '\t');
            let group = fields.next().unwrap();
            let tone = fields.next().unwrap() == "1";
            let glyph = fields.next().unwrap();
            let aliases = fields.next().unwrap();
            let name = fields.next().unwrap();
            let keywords = fields.next().unwrap();
            let search = super::reactions::normalize(&format!("{aliases} {name} {keywords}"));
            Choice {
                group,
                tone,
                glyph,
                aliases,
                name,
                search,
            }
        })
        .collect()
});

pub(super) const GROUPS: &[(&str, &str, &Icon)] = &[
    ("frequent", "Usados com frequência", &CLOCK),
    ("people", "Pessoas", &SMILEY),
    ("nature", "Natureza", &LEAF),
    ("food", "Comidas e bebidas", &BOWL_FOOD),
    ("activity", "Atividades", &GAME_CONTROLLER),
    ("travel", "Viagens e lugares", &BICYCLE),
    ("objects", "Objetos", &MAGNET),
    ("symbols", "Símbolos", &HEART),
    ("flags", "Bandeiras", &FLAG),
];
pub(super) static CLOCK: Icon = Icon {
    name: "ph-clock-fill",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M128,24A104,104,0,1,0,232,128,104.11,104.11,0,0,0,128,24Zm56,112H128a8,8,0,0,1-8-8V72a8,8,0,0,1,16,0v48h48a8,8,0,0,1,0,16Z"/></g>"#,
};
pub(super) static SMILEY: Icon = Icon {
    name: "ph-smiley-fill",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M128,24A104,104,0,1,0,232,128,104.11,104.11,0,0,0,128,24ZM92,96a12,12,0,1,1-12,12A12,12,0,0,1,92,96Zm82.92,60c-10.29,17.79-27.39,28-46.92,28s-36.63-10.2-46.92-28a8,8,0,1,1,13.84-8c7.47,12.91,19.21,20,33.08,20s25.61-7.1,33.08-20a8,8,0,1,1,13.84,8ZM164,120a12,12,0,1,1,12-12A12,12,0,0,1,164,120Z"/></g>"#,
};
pub(super) static LEAF: Icon = Icon {
    name: "ph-leaf-fill",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M223.45,40.07a8,8,0,0,0-7.52-7.52C139.8,28.08,78.82,51,52.82,94a87.09,87.09,0,0,0-12.76,49A101.72,101.72,0,0,0,46.7,175.2a4,4,0,0,0,6.61,1.43l85-86.3a8,8,0,0,1,11.32,11.32L56.74,195.94,42.55,210.13a8.2,8.2,0,0,0-.6,11.1,8,8,0,0,0,11.71.43l16.79-16.79c14.14,6.84,28.41,10.57,42.56,11.07q1.67.06,3.33.06A86.93,86.93,0,0,0,162,203.18C205,177.18,227.93,116.21,223.45,40.07Z"/></g>"#,
};
pub(super) static BOWL_FOOD: Icon = Icon {
    name: "ph-bowl-food-fill",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M224,104h-8.37a88,88,0,0,0-175.26,0H32a8,8,0,0,0-8,8,104.35,104.35,0,0,0,56,92.28V208a16,16,0,0,0,16,16h64a16,16,0,0,0,16-16v-3.72A104.35,104.35,0,0,0,232,112,8,8,0,0,0,224,104ZM173.48,56.23q2.75,2.25,5.27,4.75a87.92,87.92,0,0,0-49.15,43H100.1A72.26,72.26,0,0,1,168,56C169.83,56,171.66,56.09,173.48,56.23ZM148.12,104a71.84,71.84,0,0,1,41.27-29.57A71.45,71.45,0,0,1,199.54,104ZM128,40a71.87,71.87,0,0,1,19,2.57A88.36,88.36,0,0,0,83.33,104H56.46A72.08,72.08,0,0,1,128,40Z"/></g>"#,
};
pub(super) static GAME_CONTROLLER: Icon = Icon {
    name: "ph-game-controller-fill",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M247.44,173.75a.68.68,0,0,0,0-.14L231.05,89.44c0-.06,0-.12,0-.18A60.08,60.08,0,0,0,172,40H83.89a59.88,59.88,0,0,0-59,49.52L8.58,173.61a.68.68,0,0,0,0,.14,36,36,0,0,0,60.9,31.71l.35-.37L109.52,160h37l39.71,45.09c.11.13.23.25.35.37A36.08,36.08,0,0,0,212,216a36,36,0,0,0,35.43-42.25ZM104,112H96v8a8,8,0,0,1-16,0v-8H72a8,8,0,0,1,0-16h8V88a8,8,0,0,1,16,0v8h8a8,8,0,0,1,0,16Zm40-8a8,8,0,0,1,8-8h24a8,8,0,0,1,0,16H152A8,8,0,0,1,144,104Zm84.37,87.47a19.84,19.84,0,0,1-12.9,8.23A20.09,20.09,0,0,1,198,194.31L167.8,160H172a60,60,0,0,0,51-28.38l8.74,45A19.82,19.82,0,0,1,228.37,191.47Z"/></g>"#,
};
pub(super) static BICYCLE: Icon = Icon {
    name: "ph-bicycle-fill",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M54.46,164.71,82.33,126.5a48,48,0,1,1-12.92-9.44L41.54,155.29a8,8,0,1,0,12.92,9.42ZM208,112a47.81,47.81,0,0,0-16.93,3.09L214.91,156A8,8,0,1,1,201.09,164l-23.83-40.86A48,48,0,1,0,208,112ZM165.93,72H192a8,8,0,0,1,8,8,8,8,0,0,0,16,0,24,24,0,0,0-24-24H152a8,8,0,0,0-6.91,12l11.65,20H99.26L82.91,60A8,8,0,0,0,76,56H48a8,8,0,0,0,0,16H71.41L85.12,95.51,69.41,117.06a47.87,47.87,0,0,1,12.92,9.44l11.59-15.9L125.09,164A8,8,0,1,0,138.91,156l-30.32-52h57.48l11.19,19.17a48.11,48.11,0,0,1,13.81-8.08Z"/></g>"#,
};
pub(super) static MAGNET: Icon = Icon {
    name: "ph-magnet-fill",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M207,50.25A87.46,87.46,0,0,0,144.6,24h-.33A87.48,87.48,0,0,0,82,49.81L20.61,112a16,16,0,0,0,.06,22.56l28.66,28.66a15.92,15.92,0,0,0,11.32,4.69h.09a16,16,0,0,0,11.36-4.82L133,100.69a16.08,16.08,0,0,1,22.41-.21,15.6,15.6,0,0,1,4.73,11.19,16.89,16.89,0,0,1-4.85,12L93,183.88a16,16,0,0,0-.17,22.79l28.66,28.66a16.06,16.06,0,0,0,22.52.12L205.81,175C240.26,140.5,240.79,84.56,207,50.25ZM60.65,151.89,32,123.24,61.42,93.43,89.9,121.91ZM132.79,224l-28.68-28.65,30.13-29.13,28.49,28.48Z"/></g>"#,
};
pub(super) static HEART: Icon = Icon {
    name: "ph-heart-fill",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M240,102c0,70-103.79,126.66-108.21,129a8,8,0,0,1-7.58,0C119.79,228.66,16,172,16,102A62.07,62.07,0,0,1,78,40c20.65,0,38.73,8.88,50,23.89C139.27,48.88,157.35,40,178,40A62.07,62.07,0,0,1,240,102Z"/></g>"#,
};
pub(super) static FLAG: Icon = Icon {
    name: "ph-flag-fill",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M232,56V176a8,8,0,0,1-2.76,6c-15.28,13.23-29.89,18-43.82,18-18.91,0-36.57-8.74-53-16.85C105.87,170,82.79,158.61,56,179.77V224a8,8,0,0,1-16,0V56a8,8,0,0,1,2.77-6h0c36-31.18,68.31-15.21,96.79-1.12C167,62.46,190.79,74.2,218.76,50A8,8,0,0,1,232,56Z"/></g>"#,
};
pub(super) static PAPERCLIP: Icon = Icon {
    name: "ph-paperclip",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M209.66,122.34a8,8,0,0,1,0,11.32l-82.05,82a56,56,0,0,1-79.2-79.21L147.67,35.73a40,40,0,1,1,56.61,56.55L105,193A24,24,0,1,1,71,159L154.3,74.38A8,8,0,1,1,165.7,85.6L82.39,170.31a8,8,0,1,0,11.27,11.36L192.93,81A24,24,0,1,0,159,47L59.76,147.68a40,40,0,1,0,56.53,56.62l82.06-82A8,8,0,0,1,209.66,122.34Z"/></g>"#,
};
