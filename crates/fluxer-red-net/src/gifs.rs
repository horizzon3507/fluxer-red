//! The provider is selected by the instance. Only the Fluxer API gets a token.
use crate::{Instance, NetError, Secret, write::escape};
use serde_json::Value;
use ureq::http::{Method, Uri};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GifPage {
    Featured,
    Trending,
    Search(String),
    Favorites,
}

#[derive(Clone, Debug)]
pub struct Gif {
    pub title: String,
    pub preview: String,
    pub action: GifAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GifAction {
    Browse(GifPage),
    Share(String),
}

impl Instance {
    pub fn gifs(&self, token: &Secret, page: &GifPage) -> Result<Vec<Gif>, NetError> {
        let mut path = match page {
            GifPage::Featured => "/gifs/featured?locale=pt-BR".into(),
            GifPage::Trending => "/gifs/trending?locale=pt-BR".into(),
            GifPage::Search(q) => format!("/gifs/search?locale=pt-BR&q={}", escape(q)),
            GifPage::Favorites => "/users/@me/favorites/boot".into(),
        };
        let mut results = Vec::new();
        let mut seen = std::collections::HashSet::new();
        loop {
            let value: Value = self
                .http
                .json(Method::GET, &self.url(&path), Some(token), None)?;
            results.extend(parse(page, &value)?);
            if page != &GifPage::Favorites {
                break;
            }
            let Some(cursor) = value["next_cursor"].as_str().filter(|v| !v.is_empty()) else {
                break;
            };
            if !seen.insert(cursor.to_owned()) {
                return Err(NetError::BadAnswer("repeated favorites cursor".into()));
            }
            path = format!("/users/@me/favorites/boot?cursor={}", escape(cursor));
        }
        Ok(results)
    }
}

fn preview(item: &Value) -> String {
    for key in [
        "tinywebp",
        "tinygif",
        "mediumwebp",
        "mediumgif",
        "webp",
        "gif",
        "nanowebp",
        "nanogif",
    ] {
        if let Some(url) = item["media"][key]["proxy_src"].as_str() {
            return url.into();
        }
    }
    item["proxy_src"]
        .as_str()
        .or_else(|| item["proxy_url"].as_str())
        .unwrap_or_default()
        .into()
}

fn parse(page: &GifPage, v: &Value) -> Result<Vec<Gif>, NetError> {
    let list = match page {
        GifPage::Featured => &v["categories"],
        GifPage::Favorites => &v["items"],
        _ => v,
    }
    .as_array()
    .ok_or_else(|| NetError::BadAnswer("expected GIF list".into()))?;
    let mut out = Vec::new();
    if page == &GifPage::Featured {
        out.push(Gif {
            title: "Favoritos".into(),
            preview: String::new(),
            action: GifAction::Browse(GifPage::Favorites),
        });
        out.push(Gif {
            title: "GIFs em alta".into(),
            preview: preview(&v["gifs"][0]),
            action: GifAction::Browse(GifPage::Trending),
        });
    }
    for item in list {
        let title = item["title"]
            .as_str()
            .or_else(|| item["name"].as_str())
            .unwrap_or("GIF")
            .to_owned();
        let mut image = preview(item);
        let action = if page == &GifPage::Featured {
            let nested = preview(&item["gif"]);
            if !nested.is_empty() {
                image = nested;
            }
            GifAction::Browse(GifPage::Search(title.clone()))
        } else {
            let Some(url) = item["url"].as_str() else {
                continue;
            };
            let url = match (item["provider"].as_str(), item["slug"].as_str()) {
                (Some("klipy"), Some(slug)) if !slug.is_empty() => {
                    format!("https://klipy.com/gifs/{}", escape(slug))
                }
                _ => url.to_owned(),
            };
            if !url
                .parse::<Uri>()
                .is_ok_and(|u| u.scheme_str() == Some("https") && u.host().is_some())
            {
                continue;
            }
            if image.is_empty() && page == &GifPage::Favorites {
                image = url.clone();
            }
            GifAction::Share(url)
        };
        out.push(Gif {
            title,
            preview: image,
            action,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn shares_the_page_not_the_proxy_or_a_video() {
        let gif = json!({"title":"Olá","url":"https://klipy.com/example","provider":"klipy","slug":"ola","proxy_src":"movie","media":{"tinygif":{"proxy_src":"thumb"}}});
        let results = parse(&GifPage::Trending, &json!([gif,{"url":"file:///bad"}])).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].preview, "thumb");
        assert_eq!(
            results[0].action,
            GifAction::Share("https://klipy.com/gifs/ola".into())
        );
    }
    #[test]
    fn categories_search_instead_of_sending() {
        let results = parse(
            &GifPage::Featured,
            &json!({"categories":[{"name":"A & B"}]}),
        )
        .unwrap();
        assert_eq!(
            results[2].action,
            GifAction::Browse(GifPage::Search("A & B".into()))
        );
    }
}
