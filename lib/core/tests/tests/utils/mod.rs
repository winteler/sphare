#![allow(dead_code)]
use std::cmp::Ordering;
use std::convert::Infallible;
use std::iter::zip;

use activitypub_federation::config::FederationConfig;
use activitypub_federation::fetch::object_id::ObjectId;
use bytes::Bytes;
use chrono::Utc;
use float_cmp::approx_eq;
use futures_util::stream::once;
use leptos::serde_json::json;
use leptos::server_fn::codec::MultipartData;
use multer::Multipart;
use rand::prelude::StdRng;
use rand::rngs::SysRng;
use rand::SeedableRng;
use rsa::{RsaPrivateKey, RsaPublicKey};
use rsa::pkcs1::LineEnding;
use rsa::pkcs8::EncodePublicKey;
use sqlx::PgPool;
use url::Url;
use sphare_core_apub::group::ApubSphere;
use sphare_core_apub::page::ApubPost;
use sphare_core_apub::person::ApubPerson;
use sphare_core_common::activity_pub::ApubHelper;
use sphare_core_common::constants::RSA_KEY_SIZE;
use sphare_core_common::errors::AppError;
use sphare_core_common::instance::{ssr::init_local_instance, Instance};
use sphare_core_common::routes::append_path_segment_to_url;
use sphare_core_content::comment::Comment;
use sphare_core_content::comment::{CommentWithChildren, CommentWithContext};
use sphare_core_content::post::Post;
use sphare_core_content::post::PostWithSphereInfo;
use sphare_core_content::ranking::{CommentSortType, PostSortType, Vote, VoteValue};
use sphare_core_user::notification::Notification;
use sphare_core_user::role::UserSphereRole;
use sphare_core_user::user::UserBan;

pub const POST_SORT_TYPE_ARRAY: [PostSortType; 4] = [
    PostSortType::Hot,
    PostSortType::Trending,
    PostSortType::Best,
    PostSortType::Recent,
];

pub const COMMENT_SORT_TYPE_ARRAY: [CommentSortType; 2] = [
    CommentSortType::Best,
    CommentSortType::Recent,
];

pub fn sort_post_vec(
    post_vec: &mut [PostWithSphereInfo],
    sort_type: PostSortType,
    consider_pinned: bool,
) {
    post_vec.sort_by(|l, r| {
        match (consider_pinned, l.post.is_pinned, r.post.is_pinned) {
            (true, true, false) => Ordering::Less,
            (true, false, true) => Ordering::Greater,
            _ => match sort_type {
                PostSortType::Hot => r.post.recommended_score.partial_cmp(&l.post.recommended_score).unwrap(),
                PostSortType::Trending => r.post.trending_score.partial_cmp(&l.post.trending_score).unwrap(),
                PostSortType::Best => r.post.score.partial_cmp(&l.post.score).unwrap(),
                PostSortType::Recent => r.post.create_timestamp.partial_cmp(&l.post.create_timestamp).unwrap(),

            }
        }
    });
}

/// Helper function to help identify the difference between two post vectors
pub fn test_post_vec(
    post_vec: &[PostWithSphereInfo],
    expected_post_vec: &[PostWithSphereInfo],
) {
    assert_eq!(post_vec.len(), expected_post_vec.len());
    for (i, (post, expected_post)) in zip(post_vec, expected_post_vec).enumerate() {
        println!("test_post_vec, index: {i}");
        assert_eq!(post, expected_post);
    }
}

fn post_score_mapping(score: i32) -> f64 {
    match score {
        score if score >= 0 => (score + 1) as f64,
        score => 1.0/(1.0 - score as f64),
    }
}

pub fn test_post_score(post: &Post) {
    let ms_delta = post
        .scoring_timestamp
        .signed_duration_since(post.create_timestamp)
        .num_milliseconds();
    let num_hours_old = (ms_delta as f64) / 3600000.0;
    let num_days_old = (ms_delta as f64) / 86400000.0;

    println!(
        "Scoring timestamp: {}, create timestamp: {}, ms delta: {ms_delta}, num_days_old: {num_days_old}",
        post.scoring_timestamp,
        post.create_timestamp,
    );

    let expected_recommended_score = f64::log10(post_score_mapping(post.score)) - 3.0 * num_days_old/2.0;
    let expected_trending_score = f64::log10(post_score_mapping(post.score)) - num_hours_old/2.0;

    println!("Recommended: {}, expected: {}", post.recommended_score, expected_recommended_score);
    assert!(approx_eq!(f32, post.recommended_score, expected_recommended_score as f32, epsilon = f32::EPSILON, ulps = 5));
    println!("Trending: {}, expected: {}", post.trending_score, expected_trending_score);
    assert!(approx_eq!(f32, post.trending_score, expected_trending_score as f32, epsilon = f32::EPSILON, ulps = 5));
}

pub fn get_vote_from_comment_num(comment_num: usize) -> Option<VoteValue> {
    match comment_num % 3 {
        0 => Some(VoteValue::Down),
        1 => None,
        _ => Some(VoteValue::Up),
    }
}

pub fn sort_comment_vec(
    comment_vec: &mut [CommentWithContext],
    sort_type: CommentSortType,
    consider_pinned: bool,
) {
    comment_vec.sort_by(|l, r| {
        match (consider_pinned, l.comment.is_pinned, r.comment.is_pinned) {
            (true, true, false) => Ordering::Less,
            (true, false, true) => Ordering::Greater,
            _ => match sort_type {
                CommentSortType::Best => r.comment.score.partial_cmp(&l.comment.score).unwrap(),
                CommentSortType::Recent => r.comment.create_timestamp.partial_cmp(&l.comment.create_timestamp).unwrap(),
            }
        }
    });
}

pub fn sort_comment_tree(
    comment_vec: &mut [CommentWithChildren],
    sort_type: CommentSortType,
    consider_pinned: bool,
) {
    comment_vec.sort_by(|l, r| {
        match (consider_pinned, l.comment.is_pinned, r.comment.is_pinned) {
            (true, true, false) => Ordering::Less,
            (true, false, true) => Ordering::Greater,
            _ => match sort_type {
                CommentSortType::Best => r.comment.score.partial_cmp(&l.comment.score).unwrap(),
                CommentSortType::Recent => r.comment.create_timestamp.partial_cmp(&l.comment.create_timestamp).unwrap(),
            }
        }
    });

    for comment in comment_vec.iter_mut() {
        sort_comment_tree(&mut comment.child_comments, sort_type, consider_pinned);
    }
}

/// Helper function to help identify the difference between two comment vectors

pub fn test_comment_vec(
    comment_vec: &[CommentWithContext],
    expected_comment_vec: &[CommentWithContext],
) {
    assert_eq!(comment_vec.len(), expected_comment_vec.len());
    for (comment, expected_comment) in zip(comment_vec, expected_comment_vec) {
        assert_eq!(comment, expected_comment);
    }
}

/// Helper function to help identify the difference between two comment trees

pub fn test_comment_tree(
    comment_vec: &[CommentWithChildren],
    expected_comment_vec: &[CommentWithChildren],
) {
    assert_eq!(comment_vec.len(), expected_comment_vec.len());
    for (comment, expected_comment) in zip(comment_vec, expected_comment_vec) {
        assert_eq!(comment, expected_comment);
        test_comment_tree(&comment.child_comments, &expected_comment.child_comments);
    }
}

pub async fn get_user_post_vote(
    post_id: i64,
    person_id: i64,
    db_pool: &PgPool,
) -> Result<Vote, AppError> {
    let vote = sqlx::query_as!(
            Vote,
            "SELECT *
            FROM votes
            WHERE
                post_id = $1 AND
                comment_id IS NULL AND
                person_id = $2",
            post_id,
            person_id,
        )
        .fetch_one(db_pool)
        .await?;

    Ok(vote)
}

pub async fn get_user_comment_vote(
    comment: &Comment,
    person_id: i64,
    db_pool: &PgPool,
) -> Result<Vote, AppError> {
    let vote = sqlx::query_as!(
            Vote,
            "SELECT *
            FROM votes
            WHERE
                post_id = $1 AND
                comment_id = $2 AND
                person_id = $3",
            comment.post_id,
            comment.comment_id,
            person_id,
        )
        .fetch_one(db_pool)
        .await?;

    Ok(vote)
}

pub async fn get_user_role_by_id(
    role_id: i64,
    db_pool: &PgPool,
) -> Result<UserSphereRole, AppError> {
    let role = sqlx::query_as!(
        UserSphereRole,
        "SELECT r.*, p.username, s.sphere_name FROM user_sphere_roles r
         JOIN persons p ON p.person_id = r.person_id
         JOIN spheres s ON s.sphere_id = r.sphere_id
         WHERE r.role_id = $1",
        role_id
    ).fetch_one(db_pool).await?;

    Ok(role)
}

pub async fn get_user_ban_by_id(
    ban_id: i64,
    db_pool: &PgPool,
) -> Result<UserBan, AppError> {
    let user_ban = sqlx::query_as!(
        UserBan,
        "SELECT b.*, p.username, s.sphere_name FROM user_bans b
         JOIN persons p ON p.person_id = b.person_id
         JOIN spheres s ON s.sphere_id = b.sphere_id
         WHERE b.ban_id = $1",
        ban_id
    ).fetch_one(db_pool).await?;

    Ok(user_ban)
}

pub async fn get_notification(
    notification_id: i64,
    db_pool: &PgPool,
) -> Result<Notification, AppError> {
    let notification = sqlx::query_as::<_, Notification>(
        "SELECT n.*, p.username AS trigger_username, s.sphere_name, s.icon_url, s.is_nsfw
        FROM notifications n
        JOIN persons p ON p.person_id = n.trigger_person_id
        JOIN spheres s ON s.sphere_id = n.sphere_id
        WHERE n.notification_id = $1",
    )
        .bind(notification_id)
        .fetch_one(db_pool)
        .await?;

    Ok(notification)
}

pub async fn init_local_instance_and_get_apub_config(db_pool: &PgPool) -> (Instance, FederationConfig<ApubHelper>) {
    let instance_url = Url::parse("https://www.sphare.space/").expect("App origin url should be valid");
    let instance = init_local_instance(&instance_url, db_pool).await.expect("Failed to upsert own-instance");
    let database_handle = ApubHelper::new(db_pool.clone(), instance_url.to_string());
    let apub_config = FederationConfig::builder()
        .domain(instance_url)
        .app_data(database_handle)
        .debug(true)
        .build()
        .await
        .expect("Failed to build config");
    (instance, apub_config)
}

pub fn get_apub_person() -> ApubPerson {
    let mut rng = StdRng::try_from_rng(&mut SysRng).expect("Should get rng");
    let priv_key = RsaPrivateKey::new(&mut rng, RSA_KEY_SIZE).expect("Should get private key");
    let pub_key_pem = RsaPublicKey::from(&priv_key).to_public_key_pem(LineEnding::default()).expect("Should get public key pem");

    ApubPerson::new(
        Url::parse("https://mastodon.social/users/SphareDev").expect("Should be valid apub_id").into(),
        String::from("SphareDev"),
        Some(String::from("Sphare")),
        Url::parse("https://mastodon.social/users/SphareDev/inbox").expect("Should be valid inbox url"),
        Url::parse("https://mastodon.social/users/SphareDev/outbox").expect("Should be valid outbox url"),
        pub_key_pem,
        Some(priv_key),
    )
}

pub fn get_apub_sphere() -> ApubSphere {
    let mut rng = StdRng::try_from_rng(&mut SysRng).expect("Should get rng");
    let priv_key = RsaPrivateKey::new(&mut rng, RSA_KEY_SIZE).expect("Should get private key");
    let pub_key_pem = RsaPublicKey::from(&priv_key).to_public_key_pem(LineEnding::default()).expect("Should get public key pem");

    ApubSphere::new(
        Url::parse("https://www.sphare.space/c/SomeSphere").expect("Should be valid apub_id").into(),
        String::from("SomeSphere"),
        String::from("The description"),
        false,
        Url::parse("https://www.sphare.space/inbox").expect("Should be valid inbox"),
        pub_key_pem,
        Some(priv_key),
        Utc::now(),
    )
}

pub fn get_mocked_apub_sphere(mock_server_uri: &str) -> ApubSphere {
    let mut rng = StdRng::try_from_rng(&mut SysRng).expect("Should get rng");
    let priv_key = RsaPrivateKey::new(&mut rng, RSA_KEY_SIZE).expect("Should get private key");
    let pub_key_pem = RsaPublicKey::from(&priv_key).to_public_key_pem(LineEnding::default()).expect("Should get public key pem");

    let mock_server_url = Url::parse(mock_server_uri).expect("Mock server uri should be valid");
    let apub_sphere_url = mock_server_url.join("/c/SomeSphere").expect("Should join sphere path");
    let inbox_url = mock_server_url.join("/inbox").expect("Should join inbox path");

    ApubSphere::new(
        apub_sphere_url.into(),
        String::from("SomeSphere"),
        String::from("The description"),
        false,
        inbox_url,
        pub_key_pem,
        Some(priv_key),
        Utc::now(),
    )
}

pub fn get_apub_post(sphere_apub_id: &Url, creator_apub_id: &ObjectId<ApubPerson>) -> ApubPost {
    let mut post_apub_id = sphere_apub_id.clone();
    post_apub_id = append_path_segment_to_url(post_apub_id, "p/11");
    ApubPost {
        apub_id: post_apub_id.into(),
        sphere_apub_id: sphere_apub_id.clone().into(),
        person_id: creator_apub_id.clone(),
        title: "Believe it or not".to_string(),
        content: "straight to jail".to_string(),
        markdown_content: None,
        is_nsfw: false,
        is_spoiler: false,
        apub_tag_vec: vec![],
        update_timestamp: None,
    }
}

pub fn get_apub_post_with_options(
    post_id: i64,
    sphere_apub_id: &Url,
    creator_apub_id: &ObjectId<ApubPerson>,
    with_community_rules: bool,
    with_apub_tags: bool,
) -> ApubPost {
    let mut post_apub_id = sphere_apub_id.clone();
    post_apub_id = append_path_segment_to_url(post_apub_id, &format!("p/{post_id}"));
    // TODO add community tags
    let apub_community_rules = match with_community_rules {
        true => json!([
            {
                "type": "CommunityRule",
                "id": format!("{mock_server_url}c/tenforward/rule/whitelisted-sources-only"),
                "name": "whitelisted sources only",
                "content": "Only the sources listed in the pinned post are accepted."
            }
        ]),
        false => json!([]),
    };
    let apub_tags = match with_apub_tags {
        true => json!([
            {
                "type": "CommunityPostTag",
                "id": format!("{mock_server_url}c/tenforward/tag/news"),
                "name": "news",
            }
        ]),
        false => json!([]),
    };

    ApubPost {
        apub_id: post_apub_id.into(),
        sphere_apub_id: sphere_apub_id.clone().into(),
        person_id: creator_apub_id.clone(),
        title: "Believe it or not".to_string(),
        content: "straight to jail".to_string(),
        markdown_content: None,
        is_nsfw: false,
        is_spoiler: false,
        apub_tag_vec: vec![],
        update_timestamp: None,
    }
}

pub fn get_updated_apub_post(base_url: &Url, creator_apub_id: &ObjectId<ApubPerson>) -> ApubPost {
    ApubPost {
        apub_id: base_url.join("/c/news/p/11").expect("Should get post url").into(),
        sphere_apub_id: base_url.join("/c/news").expect("Should get sphere url").into(),
        person_id: creator_apub_id.clone(),
        title: "Believe it or not".to_string(),
        content: "straight to jail".to_string(),
        markdown_content: Some("markdown content".to_string()),
        is_nsfw: false,
        is_spoiler: false,
        apub_tag_vec: vec![],
        update_timestamp: Some(Utc::now()),
    }
}

pub async fn get_local_instance(db_pool: &PgPool) -> Instance {
    sqlx::query_as!(
        Instance,
        "SELECT *
        FROM instances
        WHERE is_local = TRUE",
    )
        .fetch_one(db_pool)
        .await
        .expect("Should get local instance")
}

pub async fn update_notification_timestamp(
    notification_id: i64,
    day_delta: f64,
    db_pool: &PgPool,
) -> Result<Notification, AppError> {
    let notification = sqlx::query_as::<_, Notification>(
        "WITH updated_notif AS (
            UPDATE notifications
            SET create_timestamp = NOW() - (INTERVAL '1 day' * $1)
            WHERE notification_id = $2
            RETURNING *
        )
        SELECT n.*, p.username AS trigger_username, s.sphere_name, s.icon_url, s.is_nsfw
        FROM updated_notif n
        JOIN persons p ON p.person_id = n.trigger_person_id
        JOIN spheres s ON s.sphere_id = n.sphere_id",
    )
        .bind(day_delta)
        .bind(notification_id)
        .fetch_one(db_pool)
        .await?;

    Ok(notification)
}

pub async fn set_apub_sphere_stale(sphere_apub_id: &ObjectId<ApubSphere>, db_pool: &PgPool) {
    sqlx::query!(
        "UPDATE spheres
        SET timestamp = '1970-01-01'
        WHERE sphere_apub_id = $1",
        sphere_apub_id.to_string(),
    ).execute(db_pool).await.expect("Should make sphere stale");
}

pub fn get_png_data() -> &'static[u8] {
    &[
        // PNG signature
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
        // IHDR chunk (Image Header)
        0x00, 0x00, 0x00, 0x0D, // Length of the IHDR data
        0x49, 0x48, 0x44, 0x52, // Chunk type: IHDR
        0x00, 0x00, 0x00, 0x01, // Width: 1 pixel
        0x00, 0x00, 0x00, 0x01, // Height: 1 pixel
        0x01, // Bit depth: 1 bit per sample (since it's a palette image)
        0x03, // Color type: Indexed-color (palette-based)
        0x00, 0x00, 0x00, // Compression method, filter method, and interleaving method
        0x25, 0xDB, 0x56, 0xCA, // CRC for the IHDR chunk
        // PLTE chunk (Palette)
        0x00, 0x00, 0x00, 0x03, // Length of the PLTE data
        0x50, 0x4C, 0x54, 0x45, // Chunk type: PLTE
        0x00, 0x00, 0x00, // Palette entry for index 0: Black
        0xA7, 0x7A, 0x3D, // Palette entry for index 1: Some color
        0xDA, 0x00, 0x00, // Palette entry for index 2: Another color
        // tRNS chunk (Transparency)
        0x00, 0x01, // Length of the tRNS data
        0x74, 0x52, 0x4E, 0x53, // Chunk type: tRNS
        0x00, // Alpha value for palette index 0
        0x40, 0xE6, 0xD8, 0x66, // CRC for the tRNS chunk
        // IDAT chunk (Image Data)
        0x00, 0x00, 0x00, 0x0A, // Length of the IDAT data
        0x49, 0x44, 0x41, 0x54, // Chunk type: IDAT
        0x08, 0xD7, 0x63, 0x60, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01, // Compressed image data
        0xE2, 0x21, 0xBC, 0x33, // CRC for the IDAT chunk
        // IEND chunk (Image End)
        0x00, 0x00, 0x00, 0x00, // Length of the IEND data
        0x49, 0x45, 0x4E, 0x44, // Chunk type: IEND
        0xAE, 0x42, 0x60, 0x82, // CRC for the IEND chunk
    ]
}

pub async fn get_multipart_string(
    string_field_name: &str,
    string_value: &str,
) -> MultipartData {
    let boundary = "boundary-test";
    let body = format!(
        "--{boundary}\r\n\
         Content-Disposition: form-data; name=\"{string_field_name}\"\r\n\r\n\
         {string_value}\r\n\
         --{boundary}--\r\n"
    );

    let stream = once(async move { Result::<Bytes, Infallible>::Ok(Bytes::from(body)) });
    let multipart = Multipart::new(stream, boundary);
    MultipartData::Server(multipart)
}

pub async fn get_multipart_image(
    image_field_name: &str,
) -> MultipartData {
    let mut body = Vec::new();
    let boundary = "boundary-test";

    body.extend_from_slice(format!(
        "--{boundary}\r\n\
         Content-Disposition: form-data; name=\"{image_field_name}\"; filename=\"test.png\"\r\n\
         Content-Type: image/png\r\n\r\n"
    ).as_bytes());
    body.extend_from_slice(get_png_data());
    body.extend_from_slice(
        format!("\r\n--{boundary}--\r\n").as_bytes(),
    );

    let stream = once(async move { Result::<Bytes, Infallible>::Ok(Bytes::from(body)) });
    let multipart = Multipart::new(stream, boundary);
    MultipartData::Server(multipart)
}

pub async fn get_multipart_pdf_with_string(
    pdf_field_name: &str,
    string_field_name: &str,
    string_value: &str,
) -> MultipartData {
    let boundary = "boundary-test";

    let body = format!(
        "--{boundary}\r\n\
         Content-Disposition: form-data; name=\"{string_field_name}\"\r\n\r\n\
         {string_value}\r\n\
         --{boundary}\r\n\
         Content-Disposition: form-data; name=\"{pdf_field_name}\"; filename=\"test.pdf\"\r\n\
         Content-Type: application/pdf\r\n\r\n\
         %PDF-1.4\r\n\
         --{boundary}--\r\n"
    );

    let stream = once(async move { Result::<Bytes, Infallible>::Ok(Bytes::from(body)) });
    let multipart = Multipart::new(stream, boundary);
    MultipartData::Server(multipart)
}

pub async fn get_multipart_image_with_string(
    image_field_name: &str,
    string_field_name: &str,
    string_value: &str,
) -> MultipartData {
    let mut body = Vec::new();
    let boundary = "boundary-test";

    body.extend_from_slice(format!(
        "--{boundary}\r\n\
         Content-Disposition: form-data; name=\"{string_field_name}\"\r\n\r\n\
         {string_value}\r\n\
         --{boundary}\r\n\
         Content-Disposition: form-data; name=\"{image_field_name}\"; filename=\"test.png\"\r\n\
         Content-Type: image/png\r\n\r\n"
    ).as_bytes());
    body.extend_from_slice(get_png_data()); // PNG magic bytes
    body.extend_from_slice(
        format!("\r\n--{boundary}--\r\n").as_bytes(),
    );
    
    let stream = once(async move { Result::<Bytes, Infallible>::Ok(Bytes::from(body)) });
    let multipart = Multipart::new(stream, boundary);
    MultipartData::Server(multipart)
}

pub async fn get_invalid_multipart_image_with_string(
    image_field_name: &str,
    string_field_name: &str,
    string_value: &str,
) -> MultipartData {
    let mut body = Vec::new();
    let boundary = "boundary-test";

    body.extend_from_slice(format!(
        "--{boundary}\r\n\
         Content-Disposition: form-data; name=\"{string_field_name}\"\r\n\r\n\
         {string_value}\r\n\
         --{boundary}\r\n\
         Content-Disposition: form-data; name=\"{image_field_name}\"; filename=\"test.png\"\r\n\
         Content-Type: image/png\r\n\r\n"
    ).as_bytes());
    body.extend_from_slice(b"invalid png data."); // PNG magic bytes
    body.extend_from_slice(
        format!("\r\n--{boundary}--\r\n").as_bytes(),
    );

    let stream = once(async move { Result::<Bytes, Infallible>::Ok(Bytes::from(body)) });
    let multipart = Multipart::new(stream, boundary);
    MultipartData::Server(multipart)
}