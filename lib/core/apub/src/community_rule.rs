use serde::{Deserialize, Serialize};
use url::Url;
use sphare_core_common::common::Rule;
use sphare_core_common::errors::AppError;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub enum CommunityRuleType {
    #[default]
    CommunityRule,
}

/// A rule defined for a community
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApubCommunityRule {
    #[serde(rename = "type")]
    pub kind: CommunityRuleType,
    pub id: Url,
    pub name: String,
    pub display_name: Option<String>,
    pub content: Option<String>,
}

impl TryFrom<Rule> for ApubCommunityRule {
    type Error = AppError;

    fn try_from(value: Rule) -> Result<Self, Self::Error> {
        Ok(Self {
            id: Url::parse(&value.rule_apub_id)?,
            name: value.title,
            display_name: None,
            content: Some(value.description),
            kind: Default::default(),
        })
    }
}