//! Talks to a Fluxer instance over HTTP and its gateway. Every call blocks, so call it off the UI thread.

mod account;
pub mod discovery;
mod edit;
mod favorite_channels;
mod files;
mod gateway;
mod gifs;
mod handoff;
mod http;
mod inbox;
mod instance;
mod limits;
mod members_search;
mod moderation;
mod own;
mod profile;
mod room;
mod saved;
mod search;
mod secret;
mod social;
mod transfer;
mod write;

pub use account::User;
pub use edit::{
    AVATAR_UNSET, BANNER_UNSET, Badge, BadgeChoice, BadgePreview, MemberEdit, ProfileEdit, data_url,
};
pub use favorite_channels::{FavoriteCategory, FavoriteChannel, FavoriteChannels, FavoriteEdit};
pub use files::Attachment;
pub use fluxer_red_core::{
    Block, BlockKind, Channel, Community, CoreError, CustomStatus, Directory, Embed, EmbedField,
    EmbedMedia, File, Focus, MemberRow, Members, Message, Notice, Own, Page, Person, Reaction,
    Relationship, Reply, Role, Rules, Run, RunKind, ServerEmoji, Sticker, Volume,
};
pub use gateway::{End, News, Pace, Watch};
pub use gifs::{Gif, GifAction, GifPage};
pub use handoff::{Handoff, HandoffStatus};
pub use http::NetError;
pub use inbox::{InboxRequest, MENTION_LIMIT, MentionFilters};
pub use instance::{Asset, Instance};
pub use limits::Plans;
pub use members_search::{
    MemberSearchParams, MemberSearchResponse, MemberSupplemental, SearchableMember,
};
pub use own::Change;
pub use profile::{GuildMemberProfile, MutualGuild, Profile, ProfileDetails, ProfileUser};
pub use room::{Ask, RoomNews};
pub use saved::SavedPage;
pub use search::{SearchHit, SearchOutcome, SearchPage, SearchQuery, SearchScope, SearchSort};
pub use secret::Secret;
pub use social::{InviteAccepted, InviteInfo, parse_invite_code};
pub use transfer::Transfer;
pub use write::{Draft, Emoji};
