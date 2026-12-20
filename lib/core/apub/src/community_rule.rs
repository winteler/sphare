use activitypub_federation::config::Data;
use serde::{Deserialize, Serialize};
use url::Url;
use sphare_core_common::activity_pub::ApubHelper;
use sphare_core_common::common::Rule;
use sphare_core_common::errors::AppError;
use sphare_core_user::user::FunctionUserType;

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

pub async fn load_community_rules(
    sphere_apub_id: &Url,
    community_rule_vec: &[ApubCommunityRule],
    context: &Data<ApubHelper>,
) -> Result<(), AppError> {
    let apub_id_vec: Vec<String> = community_rule_vec.iter().map(|r| r.id.to_string()).collect();
    let rule_title_vec: Vec<String> = community_rule_vec.iter().map(|r| r.display_name.clone().unwrap_or(r.name.clone())).collect();
    let description_vec: Vec<String> = community_rule_vec.iter().map(|r| r.content.clone().unwrap_or_default()).collect();

    let function_user_type: &'static str = FunctionUserType::AdminBot.into();


    // TODO check handling of apub id for internal and external rules
    sqlx::query!(
        r#"
        WITH remote_sphere AS (
            SELECT *
            FROM spheres
            WHERE sphere_apub_id = $4
        ), input_rules AS (
            SELECT *
            FROM UNNEST($1::text[], $2::text[], $3::text[]) WITH ORDINALITY AS ir(rule_apub_id, title, description, ord)
        ), deleted_rules AS (
            UPDATE rules r
            SET delete_timestamp = NOW()
            WHERE r.sphere_id = (SELECT sphere_id FROM remote_sphere)
              AND r.delete_timestamp IS NULL
              AND NOT EXISTS (
                  SELECT 1
                  FROM input_rules ir
                  WHERE
                      ir.rule_apub_id = r.rule_apub_id AND
                      ir.title = r.title AND
                      ir.description = r.description AND
                      ir.ord = r.priority
              )
            RETURNING *
        ),
        rules_to_insert AS (
            SELECT ir.rule_apub_id, ir.title, ir.description, ir.ord, old.rule_key
            FROM input_rules ir
            CROSS JOIN (SELECT count(*) FROM deleted_rules) AS done  -- forces materializing all the rows from the deleted_rules CTE, to avoid violating the unique constraint
            LEFT JOIN rules r ON
                r.rule_apub_id = ir.rule_apub_id AND
                r.title = ir.title AND
                r.priority = ir.ord AND
                r.instance_id = (SELECT instance_id FROM remote_sphere) AND
                r.sphere_id = (SELECT sphere_id FROM remote_sphere) AND
                r.delete_timestamp IS NULL
            LEFT JOIN deleted_rules old ON old.rule_apub_id = ir.rule_apub_id
            WHERE r.rule_id IS NULL
        )
        INSERT INTO rules
            (rule_key, rule_apub_id, sphere_id, instance_id, priority, title, description, person_id)
        SELECT
            COALESCE(rti.rule_key, nextval(pg_get_serial_sequence('rules', 'rule_key'))),
            rti.rule_apub_id,
            (SELECT sphere_id FROM remote_sphere),
            (SELECT instance_id FROM remote_sphere),
            rti.ord::smallint,
            rti.title,
            rti.description,
            (
                SELECT person_id FROM users
                WHERE function_user_type = $5
            )
        FROM rules_to_insert rti
        "#,
        &apub_id_vec,
        &rule_title_vec,
        &description_vec,
        sphere_apub_id.to_string(),
        function_user_type,
    )
        .execute(context.get_db_pool())
        .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::community_rule::{ApubCommunityRule, CommunityRuleType};
    use sphare_core_common::common::Rule;
    use sphare_core_sphere::rule::ssr::get_rule_apub_id;

    #[test]
    fn test_apub_community_rule_try_from_rule() {

        let rule_title = "test rule";
        let rule = Rule {
            rule_id: 1,
            rule_key: 1,
            rule_apub_id: get_rule_apub_id(Some("test_sphere"), rule_title).expect("Should get apub id").to_string(),
            sphere_id: Some(12),
            instance_id: 1,
            priority: 4,
            title: rule_title.to_string(),
            description: "test description".to_string(),
            markdown_description: None,
            person_id: 0,
            create_timestamp: Default::default(),
            delete_timestamp: None,
        };

        let apub_community_rule = ApubCommunityRule::try_from(rule.clone()).expect("Should convert SphereCategory to ApubCommunityTag");
        assert_eq!(apub_community_rule.id.to_string(), rule.rule_apub_id);
        assert_eq!(apub_community_rule.name, rule.title);
        assert_eq!(apub_community_rule.display_name, None);
        assert_eq!(apub_community_rule.content, Some(rule.description));
        assert_eq!(apub_community_rule.kind, CommunityRuleType::default());
    }
}