//! Public community directory of the signed-in instance.
use crate::{Instance, NetError, Secret};
use serde::Deserialize;
use ureq::http::Method;

#[derive(Debug, Default, Clone)]
pub struct DiscoveryQuery {
    pub query: String,
    pub category: Option<u32>,
    pub language: Option<String>,
    pub offset: usize,
}

impl DiscoveryQuery {
    fn path(&self) -> String {
        let mut form = form_urlencoded::Serializer::new(String::new());
        form.append_pair("limit", "36")
            .append_pair("offset", &self.offset.to_string())
            .append_pair("sort_by", "member_count");
        if !self.query.trim().is_empty() {
            form.append_pair("query", self.query.trim());
        }
        if let Some(category) = self.category {
            form.append_pair("category", &category.to_string());
        }
        if let Some(language) = &self.language {
            form.append_pair("language", language);
        }
        format!("/discovery/guilds?{}", form.finish())
    }
}

#[derive(Debug, Deserialize, Default, Clone)]
pub struct Listing {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub banner: Option<String>,
    pub description: Option<String>,
    pub member_count: u64,
    pub online_count: u64,
    #[serde(default)]
    pub custom_tags: Vec<String>,
    pub primary_language: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct DiscoveryResults {
    pub guilds: Vec<Listing>,
    pub total: usize,
    pub category_counts: Option<Vec<CategoryCount>>,
}

#[derive(Debug, Deserialize)]
pub struct CategoryCount {
    pub category_type: u32,
    pub count: usize,
}

#[derive(Debug, Deserialize)]
pub struct Category {
    pub id: u32,
    pub name: String,
    pub listed_in_all: Option<bool>,
}

impl Instance {
    pub fn discover_categories(&self, token: &Secret) -> Result<Vec<Category>, NetError> {
        self.http.json(
            Method::GET,
            &self.url("/discovery/categories"),
            Some(token),
            None,
        )
    }

    pub fn discover_communities(
        &self,
        token: &Secret,
        query: &DiscoveryQuery,
    ) -> Result<DiscoveryResults, NetError> {
        self.http
            .json(Method::GET, &self.url(&query.path()), Some(token), None)
    }

    pub fn join_discovered(&self, token: &Secret, id: &str) -> Result<(), NetError> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(NetError::BadAnswer("invalid community id".into()));
        }
        self.http.empty(
            Method::POST,
            &self.url(&format!("/discovery/guilds/{id}/join")),
            Some(token),
            None,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discovery_encodes_filters_and_omits_unset_ones() {
        assert_eq!(
            DiscoveryQuery::default().path(),
            "/discovery/guilds?limit=36&offset=0&sort_by=member_count"
        );
        let q = DiscoveryQuery {
            query: " café & games ".into(),
            category: Some(0),
            language: Some("pt-BR".into()),
            offset: 36,
        };
        assert_eq!(
            q.path(),
            "/discovery/guilds?limit=36&offset=36&sort_by=member_count&query=caf%C3%A9+%26+games&category=0&language=pt-BR"
        );
    }

    #[test]
    fn discovery_accepts_listings_without_artwork() {
        let results: DiscoveryResults = serde_json::from_str(r#"{"guilds":[{"id":"123","name":"Fluxer","member_count":10,"online_count":2}],"total":1}"#).unwrap();
        assert_eq!(results.guilds[0].online_count, 2);
        assert!(results.guilds[0].banner.is_none());
    }
}
