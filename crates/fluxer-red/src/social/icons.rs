// Phosphor Icons 2.1.1 (MIT), as used by the Fluxer friends view.
use rune::Icon;
pub static ADD: Icon = Icon {
    name: "social-user-circle-plus-fill",
    view: 256.,
    body: r#"<path d="M128,76a44,44,0,1,1-44,44A44,44,0,0,1,128,76Zm48-12h16V80a8,8,0,0,0,16,0V64h16a8,8,0,0,0,0-16H208V32a8,8,0,0,0-16,0V48H176a8,8,0,0,0,0,16Zm45.35,40.11a8,8,0,0,0-6.57,9.21A88.85,88.85,0,0,1,216,128a87.62,87.62,0,0,1-22.24,58.41A79.86,79.86,0,0,0,172,165.1a4,4,0,0,0-4.84.32,59.81,59.81,0,0,1-78.27,0A4,4,0,0,0,84,165.1a79.71,79.71,0,0,0-21.79,21.31A88,88,0,0,1,128,40a88.76,88.76,0,0,1,14.68,1.22,8,8,0,0,0,2.64-15.78,103.92,103.92,0,1,0,85.24,85.24A8,8,0,0,0,221.35,104.11Z"/>"#,
};
pub static DM: Icon = Icon {
    name: "social-chat-teardrop-fill",
    view: 256.,
    body: r#"<path d="M232,124A100.11,100.11,0,0,1,132,224H48a16,16,0,0,1-16-16V124a100,100,0,0,1,200,0Z"/>"#,
};
pub static MORE: Icon = Icon {
    name: "social-dots-three-vertical-bold",
    view: 256.,
    body: r#"<path d="M112,60a16,16,0,1,1,16,16A16,16,0,0,1,112,60Zm16,52a16,16,0,1,0,16,16A16,16,0,0,0,128,112Zm0,68a16,16,0,1,0,16,16A16,16,0,0,0,128,180Z"/>"#,
};
pub static CHECK: Icon = Icon {
    name: "social-check-bold",
    view: 256.,
    body: r#"<path d="M232.49,80.49l-128,128a12,12,0,0,1-17,0l-56-56a12,12,0,1,1,17-17L96,183,215.51,63.51a12,12,0,0,1,17,17Z"/>"#,
};
pub static X: Icon = Icon {
    name: "social-x-bold",
    view: 256.,
    body: r#"<path d="M208.49,191.51a12,12,0,0,1-17,17L128,145,64.49,208.49a12,12,0,0,1-17-17L111,128,47.51,64.49a12,12,0,0,1,17-17L128,111l63.51-63.52a12,12,0,0,1,17,17L145,128Z"/>"#,
};

pub static SLEEP: Icon = Icon {
    name: "social-sleep",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" d="M4 13h7l-7 8h7M13 4h7l-7 8h7"/>"#,
};

// Steve Schoger, I Like Food (CC BY 4.0), rendered as a white mask.
pub static FOOD: Icon = Icon {
    name: "social-food",
    view: 260.,
    body: include_str!("../../assets/i-like-food.svg"),
};
