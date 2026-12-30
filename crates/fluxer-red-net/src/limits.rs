use serde::Deserialize;

/// What the instance's limits grant, as its discovery document lists them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plans {
    pub(crate) limits: Limits,
    /// Whether this instance sells premium.
    pub premium_sold: bool,
    pub self_hosted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub(crate) struct Limits {
    #[serde(default)]
    rules: Vec<Rule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Rule {
    #[serde(default)]
    filters: Option<Filters>,
    #[serde(default)]
    overrides: std::collections::BTreeMap<String, i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Filters {
    #[serde(default)]
    traits: Vec<String>,
    #[serde(default)]
    guild_features: Vec<String>,
}

impl Plans {
    /// Whether an account with these traits may give a community its own banner, color and
    /// biography.
    pub fn per_guild_profiles(&self, traits: &[String]) -> bool {
        self.grants("feature_per_guild_profiles", traits)
    }

    pub fn animated_avatar(&self, traits: &[String]) -> bool {
        self.grants("feature_animated_avatar", traits)
    }

    /// Whether these traits allow a banner at all, still or moving.
    pub fn banner(&self, traits: &[String]) -> bool {
        self.grants("feature_animated_banner", traits)
    }

    /// Profile features belong to the account, so rules for communities never match.
    fn grants(&self, feature: &str, traits: &[String]) -> bool {
        let mut rules: Vec<&Rule> = self.limits.rules.iter().collect();
        let size = |rule: &&Rule| {
            rule.filters
                .as_ref()
                .map_or(0, |f| f.traits.len() + f.guild_features.len())
        };
        rules.sort_by_key(size);
        let mut value = 0;
        for rule in rules {
            let filtered = size(&rule) > 0;
            let matches = rule.filters.as_ref().is_none_or(|f| {
                f.guild_features.is_empty()
                    && f.traits
                        .iter()
                        .all(|needed| traits.iter().any(|has| has.eq_ignore_ascii_case(needed)))
            });
            if let Some(&granted) = rule.overrides.get(feature)
                && matches
                && granted >= 0
            {
                value = if filtered {
                    value.max(granted)
                } else {
                    granted
                };
            }
        }
        value > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_for_a_trait_adds_to_what_everyone_gets() {
        let plans = Plans {
            limits: serde_json::from_str(
                r#"{"rules":[
                    {"id":"premium","filters":{"traits":["Premium"]},
                     "overrides":{"feature_per_guild_profiles":1,"feature_animated_banner":1}},
                    {"id":"default","overrides":{"feature_per_guild_profiles":0,
                                                 "feature_animated_avatar":1}},
                    {"id":"community","filters":{"guildFeatures":["VERIFIED"]},
                     "overrides":{"feature_animated_banner":1}}]}"#,
            )
            .unwrap(),
            premium_sold: true,
            self_hosted: false,
        };
        let premium = ["premium".to_owned()];
        assert!(plans.per_guild_profiles(&premium) && plans.banner(&premium));
        assert!(!plans.per_guild_profiles(&[]) && !plans.banner(&[]));
        assert!(plans.animated_avatar(&[]));
    }
}
