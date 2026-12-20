use url::Url;
use sphare_core_apub::community_rule::load_community_rules;
use sphare_core_sphere::rule::ssr::get_rule_vec;
use sphare_core_sphere::sphere::ssr::create_sphere;
use crate::apub_factory::{get_apub_community_rule};
use crate::apub_utils::{test_sphere_rule_vec};
use crate::common::{create_test_user, get_db_pool};
use crate::utils::{init_local_instance_and_get_apub_config};

mod apub_factory;
mod apub_utils;
mod common;
mod data_factory;
mod utils;

#[tokio::test]
async fn test_load_community_rules() {
    let db_pool = get_db_pool().await;
    let (_, apub_config) = init_local_instance_and_get_apub_config(&db_pool).await;
    let apub_data = apub_config.to_request_data();

    let user = create_test_user(&db_pool).await;
    let sphere = create_sphere("a", "b", false, &user, &db_pool).await.expect("Should create sphere");
    let sphere_apub_id = Url::parse(&sphere.sphere_apub_id).expect("Should parse sphere apub id");

    let mut community_rule_1 = get_apub_community_rule("You shall not pass", None, "Balrogs are restricted", &sphere_apub_id);
    let community_rule_2 = get_apub_community_rule("Original content only", Some("OC only"), "Reposts will be moderated until morale improves." , &sphere_apub_id);
    let community_rule_3 = get_apub_community_rule("No travels", None, "Don'try to say it was a gather step." , &sphere_apub_id);
    let community_rule_vec = vec![
        community_rule_1.clone(),
        community_rule_2.clone(),
        community_rule_3,
    ];

    let sphere_rule_vec = get_rule_vec(Some(&sphere.sphere_name), &db_pool).await.expect("Should load empty rule vec");
    assert!(sphere_rule_vec.is_empty());

    load_community_rules(
        &sphere_apub_id,
        &community_rule_vec,
        &apub_data
    ).await.expect("Should load community rules");

    test_sphere_rule_vec(&sphere, &community_rule_vec, &db_pool).await;

    community_rule_1.display_name = Some(String::from("You shall still not pass."));
    let community_rule_4 = get_apub_community_rule("Only whitelisted sources", None, "The whitelist is updated quarterly." , &sphere_apub_id);
    let community_rule_vec = vec![
        community_rule_1,
        community_rule_2,
        community_rule_4,
    ];

    load_community_rules(
        &sphere_apub_id,
        &community_rule_vec,
        &apub_data
    ).await.expect("Should load community rules");

    test_sphere_rule_vec(&sphere, &community_rule_vec, &db_pool).await;
}