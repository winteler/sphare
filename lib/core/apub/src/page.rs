use activitypub_federation::protocol::helpers::deserialize_one_or_many;
use activitypub_federation::{
    config::Data,
    fetch::object_id::ObjectId,
    protocol::{
        helpers::{deserialize_skip_error},
        verification::verify_domains_match
    },
    traits::Object,
};
use activitypub_federation::kinds::link::LinkType as ApubLinkType;
use activitypub_federation::kinds::object::{DocumentType, ImageType};
use activitypub_federation::protocol::values::{MediaTypeMarkdown, MediaTypeMarkdownOrHtml};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_with::{skip_serializing_none};
use sqlx::PgPool;
use url::Url;

use sphare_core_common::activity_pub::{ApubHelper, AttributedTo, PersonOrGroupType};
use sphare_core_common::editor::ssr::get_html_and_markdown_strings;
use sphare_core_common::errors::AppError;
use sphare_core_common::to_app_error;
use sphare_core_content::embed::{Link, LinkType};
use sphare_core_content::post::Post;
use sphare_core_sphere::sphere_category::SphereCategory;
use crate::community_rule::ApubCommunityRule;
use crate::group::{ApubSphere};
use crate::person::ApubPerson;
use crate::tag::{identify_missing_apub_community_tags, ApubCommunityTag, ApubTag};
use crate::utils::{convert_plaintext_to_html, ImageObject, LanguageTag, Source, convert_plaintext_to_md};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum PageType {
    Page,
    Article,
    Note,
    Video,
    Event,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApubLink {
    href: Url,
    media_type: Option<String>,
    r#type: ApubLinkType,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApubImage {
    #[serde(rename = "type")]
    kind: ImageType,
    url: Url,
    /// Used for alt_text
    name: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApubDocument {
    #[serde(rename = "type")]
    kind: DocumentType,
    url: Url,
    media_type: Option<String>,
    /// Used for alt_text
    name: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Attachment {
    Link(ApubLink),
    Image(ApubImage),
    Document(ApubDocument),
}

#[skip_serializing_none]
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    #[serde(rename = "type")]
    pub kind: PageType,
    pub id: ObjectId<ApubPost>,
    pub attributed_to: AttributedTo,
    #[serde(deserialize_with = "deserialize_one_or_many", default)]
    pub to: Vec<Url>,
    // If there is inReplyTo field this is actually a comment and must not be parsed
    #[serde(deserialize_with = "deserialize_skip_error", default)]
    pub in_reply_to: Option<String>,
    pub name: Option<String>,
    #[serde(deserialize_with = "deserialize_one_or_many", default)]
    pub cc: Vec<Url>,
    pub content: Option<String>,
    pub media_type: Option<MediaTypeMarkdownOrHtml>,
    #[serde(deserialize_with = "deserialize_skip_error", default)]
    pub source: Option<Source>,
    pub plaintext_source: Option<String>,
    /// most software uses array type for attachment field, so we do the same. nevertheless, we only
    /// use the first item
    #[serde(default)]
    pub attachment: Vec<Attachment>,
    pub image: Option<ImageObject>,
    pub sensitive: Option<bool>,
    pub spoiler: Option<bool>,
    pub published: Option<DateTime<Utc>>,
    pub updated: Option<DateTime<Utc>>,
    pub language: Option<LanguageTag>,
    pub audience: Option<ObjectId<ApubSphere>>,
    // TODO add field for sattelite
    /// Contains hashtags and post tags.
    /// https://www.w3.org/TR/activitystreams-vocabulary/#dfn-tag
    #[serde(deserialize_with = "deserialize_skip_error", default)]
    pub tag: Vec<ApubTag>,
    #[serde(deserialize_with = "deserialize_skip_error", default)]
    pub infringed_rule: Option<ApubCommunityRule>,
    pub context: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct ApubPost {
    pub apub_id: ObjectId<ApubPost>,
    pub sphere_apub_id: ObjectId<ApubSphere>,
    pub person_id: ObjectId<ApubPerson>,
    pub title: String,
    pub content: String,
    pub markdown_content: Option<String>,
    pub is_nsfw: bool,
    pub is_spoiler: bool,
    pub apub_tag_vec: Vec<ApubTag>,
    pub update_timestamp: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
pub struct PostJoinApubInfo {
    #[cfg_attr(feature = "ssr", sqlx(flatten))]
    pub post: Post,
    pub sphere_apub_id: String,
}

impl ApubPost {

    fn new(post: PostJoinApubInfo, apub_tag_vec: Vec<ApubTag>) -> Result<Self, AppError> {
        Ok(Self {
            apub_id: Url::parse(&post.post.post_apub_id)?.into(),
            sphere_apub_id: Url::parse(&post.sphere_apub_id)?.into(),
            person_id: Url::parse(&post.post.creator_apub_id)?.into(),
            title: post.post.title,
            content: post.post.body,
            markdown_content: post.post.markdown_body,
            is_nsfw: post.post.is_nsfw,
            is_spoiler: post.post.is_spoiler,
            apub_tag_vec,
            update_timestamp: post.post.edit_timestamp,
        })
    }
}

#[async_trait::async_trait]
impl Object for ApubPost {
    type DataType = ApubHelper;
    type Kind = Page;
    type Error = AppError;

    fn id(&self) -> &Url {
        self.apub_id.inner()
    }

    async fn read_from_id(
        object_id: Url,
        data: &Data<Self::DataType>,
    ) -> Result<Option<Self>, Self::Error> {
        let post = load_post_by_apub_id(&object_id, data.get_db_pool()).await?;
        let post = match post {
            Some(post) => {
                let apub_tag_vec = load_post_apub_tag_vec(post.post.post_id, data.get_db_pool()).await?;
                Some(ApubPost::new(post, apub_tag_vec)?)
            },
            None => None,
        };
        Ok(post)
    }

    async fn into_json(self, data: &Data<Self::DataType>) -> Result<Self::Kind, Self::Error> {
        let creator = self.person_id.dereference(data).await.map_err(to_app_error!("Failed domain verification"))?;
        let (html_content, markdown_content) = self.get_html_and_markdown_content();
        let plaintext_source = match &self.markdown_content {
            Some(_) => None,
            None => Some(self.content.clone())
        };
        Ok(Page {
            kind: PageType::Page,
            id: self.apub_id,
            attributed_to: AttributedTo::Forum(creator.apub_id.inner().clone().into()),
            to: vec![],
            in_reply_to: None,
            name: Some(self.title),
            cc: vec![],
            content: Some(html_content),
            media_type: Some(MediaTypeMarkdownOrHtml::Html),
            source: Some(Source {
                content: markdown_content,
                media_type: MediaTypeMarkdown::Markdown,
            }),
            plaintext_source,
            attachment: vec![],
            image: None,
            sensitive: Some(self.is_nsfw),
            spoiler: Some(self.is_spoiler),
            published: None,
            updated: self.update_timestamp,
            language: None,
            audience: Some(self.sphere_apub_id),
            tag: self.apub_tag_vec,
            context: None,
        })
    }

    async fn verify(
        json: &Self::Kind,
        expected_domain: &Url,
        _data: &Data<Self::DataType>,
    ) -> Result<(), Self::Error> {
        verify_domains_match(json.id.inner(), expected_domain).map_err(to_app_error!("Failed domain verification"))?;
        json.check_valid_post()?;
        Ok(())
    }

    async fn from_json(json: Self::Kind, data: &Data<Self::DataType>) -> Result<Self, Self::Error> {
        let creator = json.creator()?.dereference(data).await?;
        let apub_sphere = json.apub_sphere_id()?.dereference(data).await?;
        let post = insert_or_update_post(&json, &creator, &apub_sphere, data).await?;
        Ok(ApubPost::new(post, json.tag)?)
    }
}

impl ApubPost {
    pub fn get_html_and_markdown_content(&self) -> (String, String) {
        match &self.markdown_content {
            Some(markdown_content) => (self.content.clone(), markdown_content.clone()),
            None => (
                convert_plaintext_to_html(&self.content),
                convert_plaintext_to_md(&self.content),
            ),
        }
    }
}

impl Page {
    pub fn apub_sphere_id(&self) -> Result<&ObjectId<ApubSphere>, AppError> {
        match &self.audience {
            Some(sphere_apub_id) => Ok(sphere_apub_id),
            None => Err(AppError::ApubError(String::from("Missing sphere apub id."))),
        }
    }

    pub fn check_valid_post(&self) -> Result<(), AppError> {
        self.check_is_post()?;
        self.check_valid_post_title()?;
        self.check_valid_post_content()
    }

    fn check_is_post(&self) -> Result<(), AppError> {
        match self.in_reply_to {
            Some(_) => Err(AppError::new("Page is a comment, not a post.")),
            None => Ok(()),
        }
    }

    fn check_valid_post_title(&self) -> Result<(), AppError> {
        match &self.name {
            None => Err(AppError::new("Invalid apub post: title missing.")),
            Some(name) if name.is_empty() => Err(AppError::new("Invalid apub post: title missing.")),
            _ => Ok(())
        }
    }

    fn check_valid_post_content(&self) -> Result<(), AppError> {
        match (&self.plaintext_source, &self.source, &self.content, &self.media_type) {
            (Some(plaintext), _, _, _) if !plaintext.is_empty() => Ok(()),
            (_, Some(source), _, _) if !source.content.is_empty() && source.media_type == MediaTypeMarkdown::Markdown => Ok(()),
            (_, _, Some(content), Some(MediaTypeMarkdownOrHtml::Markdown)) if !content.is_empty() => Ok(()),
            (_, _, Some(_), Some(MediaTypeMarkdownOrHtml::Html)) | (_, _, Some(_), None) => Err(AppError::new("Html content is not accepted.")),
            _ => Err(AppError::new("Post without content.")),
        }
    }

    pub fn get_main_and_md_content(&self) -> Result<(String, Option<&str>), AppError> {
        match (&self.plaintext_source, &self.source, &self.content, &self.media_type) {
            (Some(plaintext), _, _, _) if !plaintext.is_empty() => {
                Ok((plaintext.clone(), None))
            },
            (_, Some(source), _, _) if !source.content.is_empty() && source.media_type == MediaTypeMarkdown::Markdown => {
                get_html_and_markdown_strings(&source.content, true)
            },
            (_, _, Some(content), Some(MediaTypeMarkdownOrHtml::Markdown)) if !content.is_empty() => {
                get_html_and_markdown_strings(content, true)
            },
            (_, _, Some(_), Some(MediaTypeMarkdownOrHtml::Html)) | (_, _, Some(_), None) => Err(AppError::new("Html content is not accepted.")),
            _ => Err(AppError::new("Post without content, cannot get bodies.")),
        }
    }

    pub fn creator(&self) -> Result<ObjectId<ApubPerson>, AppError> {
        match &self.attributed_to {
            AttributedTo::Forum(l) => Ok(l.url().into()),
            AttributedTo::Peertube(p) => p
                .iter()
                .find(|a| a.kind == PersonOrGroupType::Person)
                .map(|a| ObjectId::<ApubPerson>::from(a.id.clone()))
                .ok_or_else(|| AppError::ApubError(String::from("Missing creator."))),
        }
    }

    pub fn get_link(&self) -> Option<Link> {
        let first_attachment = self.attachment.first();
        // TODO check handling for videos and image embedding
        if let Some(attachment) = first_attachment.cloned() {
            match attachment {
                Attachment::Document(doc) => Some(Link::new(LinkType::Link, Some(doc.url.to_string()), None, None)),
                Attachment::Link(link) => Some(Link::new(LinkType::Link, Some(link.href.to_string()), None, None)),
                Attachment::Image(image) => Some(Link::new(LinkType::Image, Some(image.url.to_string()), None, None)),
            }
        } else if self.kind == PageType::Video {
            // we cant display videos directly, so insert a link to external video page
            Some(Link::new(LinkType::Link, Some(self.id.inner().clone().to_string()), None, None))
        } else {
            None
        }
    }

    pub fn get_apub_community_tags(&self) -> Vec<ApubCommunityTag> {
        self.tag.iter().filter_map(|tag| match tag {
            ApubTag::CommunityTag(tag) => Some(tag.clone()),
            ApubTag::Unknown(_) => None
        }).collect()
    }
}

pub async fn load_post_by_apub_id(
    post_apub_id: &Url,
    db_pool: &PgPool
) -> Result<Option<PostJoinApubInfo>, AppError> {
    let post = sqlx::query_as::<_, PostJoinApubInfo>(
        "SELECT p.*, pe.actor_id as creator_apub_id, pe.username as creator_name, s.sphere_apub_id, sc.category_apub_id
        FROM posts p
        JOIN persons pe ON pe.person_id = p.creator_id
        JOIN spheres s ON p.sphere_id = s.sphere_id
        LEFT JOIN sphere_categories sc ON p.sphere_id = sc.category_id
        WHERE post_apub_id = $1",
    )
        .bind(post_apub_id.to_string())
        .fetch_optional(db_pool)
        .await?;

    Ok(post)
}

pub async fn load_post_apub_tag_vec(
    post_id: i64,
    db_pool: &PgPool
) -> Result<Vec<ApubTag>, AppError> {
    let post_category_vec = sqlx::query_as::<_, SphereCategory>(
        "SELECT c.*
        FROM sphere_categories c
        JOIN post_categories pc ON pc.category_id = c.category_id
        WHERE pc.post_id = $1",
    )
        .bind(post_id)
        .fetch_all(db_pool)
        .await?;

    let apub_tag_vec = post_category_vec.into_iter().filter_map(|category| {
        let community_tag = category.try_into();
        match community_tag {
            Ok(community_tag) => Some(ApubTag::CommunityTag(community_tag)),
            Err(_) => None,
        }
    }).collect();

    Ok(apub_tag_vec)
}

pub async fn insert_or_update_post(
    page: &Page,
    creator: &ApubPerson,
    sphere: &ApubSphere,
    apub_helper: &Data<ApubHelper>,
) -> Result<PostJoinApubInfo, AppError> {
    // TODO handle satellites
    let (body, markdown_body) = page.get_main_and_md_content()?;
    let link = page.get_link().unwrap_or_default();
    let apub_community_tags = page.get_apub_community_tags();
    // Check if community tags are already loaded, if not fetch them from the source and insert them in the database
    let missing_community_tag_vec = identify_missing_apub_community_tags(&apub_community_tags, &sphere.name, apub_helper.get_db_pool()).await?;
    if !missing_community_tag_vec.is_empty() {
        log::info!("Apub community tags are missing, refetch community {}. Missing tags: {missing_community_tag_vec:?}", sphere.apub_id);
        let refreshed_result = sphere.apub_id.dereference(apub_helper).await;
        if let Err(e) = refreshed_result {
            log::error!("Failed to refresh community. Continue without missing tags. Error: {e}");
        }
    }
    let post = sqlx::query_as::<_, PostJoinApubInfo>(
        "WITH upserted_post AS (
                INSERT INTO posts (
                    post_apub_id, title, body, markdown_body, link_type, link_url, link_embed, link_thumbnail_url, is_nsfw, is_spoiler,
                    sphere_id, satellite_id, is_pinned, creator_id, is_creator_moderator
                )
                VALUES (
                    $1, $2, $3, $4, $5, $6, $7, $8,
                    (
                        CASE
                            WHEN $9 THEN TRUE
                            ELSE (
                                (SELECT is_nsfw FROM spheres s WHERE s.sphere_apub_id = $11) OR
                                COALESCE(
                                    (SELECT is_nsfw FROM satellites sa WHERE sa.satellite_id = $12),
                                    FALSE
                                )
                            )
                        END
                    ),
                    (
                        CASE
                            WHEN $10 THEN TRUE
                            ELSE COALESCE(
                                (SELECT is_spoiler FROM satellites sa WHERE sa.satellite_id = $12),
                                FALSE
                            )
                        END
                    ),
                    (SELECT sphere_id FROM spheres s WHERE s.sphere_apub_id = $11),
                    $12, FALSE,
                    (SELECT person_id FROM  persons WHERE actor_id = $13),
                    EXISTS (
                        SELECT 1 FROM user_sphere_roles r
                        JOIN persons p ON p.person_id = r.person_id
                        WHERE p.actor_id = $14 AND r.permission_level != 'None'
                    )
                )
                ON CONFLICT (post_apub_id)
                DO UPDATE SET
                    title = EXCLUDED.title,
                    body = EXCLUDED.body,
                    markdown_body = EXCLUDED.markdown_body,
                    link_type = EXCLUDED.link_type,
                    link_url = EXCLUDED.link_url,
                    link_embed = EXCLUDED.link_embed,
                    link_thumbnail_url = EXCLUDED.link_thumbnail_url,
                    is_nsfw = EXCLUDED.is_nsfw,
                    is_spoiler = EXCLUDED.is_spoiler,
                    sphere_id = EXCLUDED.sphere_id,
                    satellite_id = EXCLUDED.satellite_id,
                    is_pinned = EXCLUDED.is_pinned,
                    creator_id = EXCLUDED.creator_id,
                    is_creator_moderator = EXCLUDED.is_creator_moderator
                RETURNING *
            ),
            input_post_categories AS (
                SELECT p.post_id, p.sphere_id, c.category_id FROM
                    upserted_post p, unnest($16::text[]) AS t(category_apub_id)
                JOIN sphere_categories c ON c.category_apub_id = t.category_apub_id
            ),
            deleted_post_categories AS (
                DELETE FROM post_categories pc
                USING input_post_categories c
                WHERE pc.post_id = c.post_id
                  AND pc.sphere_id = c.sphere_id
                  AND pc.category_id <> c.category_id
            ), inserted_post_categories AS (
                INSERT INTO post_categories (post_id, sphere_id, category_id)
                SELECT post_id, sphere_id, category_id
                FROM input_post_categories c
                ON CONFLICT (post_id, category_id) DO NOTHING
            )
            SELECT p.*, $13 as creator_apub_id, $14 as creator_name, s.sphere_apub_id, sc.category_apub_id
            FROM upserted_post p
            JOIN spheres s ON p.sphere_id = s.sphere_id
            LEFT JOIN sphere_categories sc ON p.sphere_id = sc.category_id",
    )
        .bind(page.id.to_string())
        .bind(page.name.clone().ok_or(AppError::new("Apub post is missing a title."))?)
        .bind(body)
        .bind(markdown_body)
        .bind(link.link_type as i16)
        .bind(link.link_url)
        .bind(link.link_embed)
        .bind(link.link_thumbnail_url)
        .bind(page.sensitive.unwrap_or_default())
        .bind(page.spoiler.unwrap_or_default())
        .bind(sphere.apub_id.to_string())
        .bind(None::<i64>) // satellite id
        .bind(creator.apub_id.inner().to_string())
        .bind(match &creator.name {
            Some(name) => name,
            None => &creator.preferred_username,
        })
        .bind(creator.apub_id.inner().to_string())
        .bind(apub_community_tags.iter().map(|c| c.id.to_string()).collect::<Vec<String>>())
        .fetch_one(apub_helper.get_db_pool())
        .await?;

    Ok(post)
}

#[cfg(test)]
mod tests {
    use activitypub_federation::protocol::values::{MediaTypeMarkdown, MediaTypeMarkdownOrHtml};
    use url::Url;
    use sphare_core_common::activity_pub::{AttributedTo, AttributedToPeertube, PersonOrGroupType};
    use sphare_core_common::editor::ssr::get_html_and_markdown_strings;
    use sphare_core_content::embed::{Link, LinkType};
    use crate::page::{ApubDocument, ApubImage, ApubLink, ApubPost, Attachment, Page, PageType};
    use crate::utils::{convert_plaintext_to_html, Source, convert_plaintext_to_md};

    fn get_apub_post(content: &str, markdown_content: Option<&str>) -> ApubPost {
        ApubPost {
            apub_id: Url::parse("https://test.com/c/news/p/11").expect("Should get post url").into(),
            sphere_apub_id: Url::parse("https://test.com/c/news").expect("Should get sphere url").into(),
            person_id: Url::parse("https://test.com/u/author").expect("Should get post url").into(),
            title: "test".to_string(),
            content: content.to_string(),
            markdown_content: markdown_content.map(|s| s.to_string()),
            is_nsfw: false,
            is_spoiler: false,
            apub_tag_vec: vec![],
            update_timestamp: None,
        }
    }

    fn get_post_page(
        title: Option<String>,
        plaintext_source: Option<String>,
        markdown_source: Option<String>,
        content: Option<String>,
        media_type: Option<MediaTypeMarkdownOrHtml>,
        in_reply_to: Option<String>,
    ) -> Page {
        Page {
            kind: PageType::Page,
            id: Url::parse("https://test.com/c/news/p/11").expect("Should get post url").into(),
            attributed_to: AttributedTo::Forum(Url::parse("https://test.com/u/randomdude").expect("Should get user url").into()),
            to: vec![],
            in_reply_to,
            name: title,
            cc: vec![],
            content,
            media_type,
            source: markdown_source.map(|content| Source {
                content,
                media_type: MediaTypeMarkdown::Markdown,
            }),
            plaintext_source,
            attachment: vec![],
            image: None,
            sensitive: None,
            spoiler: None,
            published: None,
            updated: None,
            language: None,
            audience: Some(Url::parse("https://test.com/c/news").expect("Should get sphere url").into()),
            tag: vec![],
            context: None,
        }
    }

    #[test]
    fn test_apub_post_get_html_and_markdown_content() {
        let plaintext_apub_post = get_apub_post("plaintext", None);
        let markdown_apub_post = get_apub_post("markdown", Some("markdown"));
        assert_eq!(
            plaintext_apub_post.get_html_and_markdown_content(),
            (convert_plaintext_to_html(&plaintext_apub_post.content), convert_plaintext_to_md(&plaintext_apub_post.content),)
        );
        assert_eq!(
            markdown_apub_post.get_html_and_markdown_content(),
            (markdown_apub_post.content, markdown_apub_post.markdown_content.expect("Should get markdown content"))
        )
    }

    #[test]
    fn test_page_apub_sphere_id() {
        let mut page = get_post_page(Some(String::from("title")), None, None, Some(String::from("content")), Some(MediaTypeMarkdownOrHtml::Markdown), None);
        assert_eq!(page.apub_sphere_id(), Ok(&page.audience.clone().expect("Should get sphere apub id")));
        page.audience = None;
        assert!(page.apub_sphere_id().is_err());
    }

    #[test]
    fn test_page_check_valid_post() {
        let valid_plaintext_page = get_post_page(Some(String::from("title")), Some(String::from("content")), None, None, None, None);
        assert!(valid_plaintext_page.check_valid_post().is_ok());
        assert!(valid_plaintext_page.check_is_post().is_ok());
        assert!(valid_plaintext_page.check_valid_post_title().is_ok());
        assert!(valid_plaintext_page.check_valid_post_content().is_ok());

        let valid_md_source_page = get_post_page(Some(String::from("title")), None, Some(String::from("content")), None, None, None);
        assert!(valid_md_source_page.check_valid_post().is_ok());
        assert!(valid_md_source_page.check_is_post().is_ok());
        assert!(valid_md_source_page.check_valid_post_title().is_ok());
        assert!(valid_md_source_page.check_valid_post_content().is_ok());

        let valid_md_page = get_post_page(Some(String::from("title")), None, None, Some(String::from("content")), Some(MediaTypeMarkdownOrHtml::Markdown), None);
        assert!(valid_md_page.check_valid_post().is_ok());
        assert!(valid_md_page.check_is_post().is_ok());
        assert!(valid_md_page.check_valid_post_title().is_ok());
        assert!(valid_md_page.check_valid_post_content().is_ok());

        let not_a_post_page = get_post_page(Some(String::from("title")), Some(String::from("content")), None, None, None, Some(String::from("parent_id")));
        assert!(not_a_post_page.check_valid_post().is_err());
        assert!(not_a_post_page.check_is_post().is_err());
        assert!(not_a_post_page.check_valid_post_title().is_ok());
        assert!(not_a_post_page.check_valid_post_content().is_ok());

        let missing_title_page = get_post_page(None, Some(String::from("content")), None, None, None, None);
        assert!(missing_title_page.check_valid_post().is_err());
        assert!(missing_title_page.check_is_post().is_ok());
        assert!(missing_title_page.check_valid_post_title().is_err());
        assert!(missing_title_page.check_valid_post_content().is_ok());

        let empty_title_page = get_post_page(None, Some(String::from("content")), None, None, None, None);
        assert!(empty_title_page.check_valid_post().is_err());
        assert!(empty_title_page.check_is_post().is_ok());
        assert!(empty_title_page.check_valid_post_title().is_err());
        assert!(empty_title_page.check_valid_post_content().is_ok());

        let missing_content_page = get_post_page(Some(String::from("title")), None, None, None, None, None);
        assert!(missing_content_page.check_valid_post().is_err());
        assert!(missing_content_page.check_is_post().is_ok());
        assert!(missing_content_page.check_valid_post_title().is_ok());
        assert!(missing_content_page.check_valid_post_content().is_err());

        let empty_content_page = get_post_page(Some(String::from("title")), Some(String::from("")), Some(String::from("")), Some(String::from("")), Some(MediaTypeMarkdownOrHtml::Html), None);
        assert!(empty_content_page.check_valid_post().is_err());
        assert!(empty_content_page.check_is_post().is_ok());
        assert!(empty_content_page.check_valid_post_title().is_ok());
        assert!(empty_content_page.check_valid_post_content().is_err());

        let invalid_html_page = get_post_page(Some(String::from("title")), None, None, Some(String::from("")), Some(MediaTypeMarkdownOrHtml::Html), None);
        assert!(invalid_html_page.check_valid_post().is_err());
        assert!(invalid_html_page.check_is_post().is_ok());
        assert!(invalid_html_page.check_valid_post_title().is_ok());
        assert!(invalid_html_page.check_valid_post_content().is_err());

        let invalid_html_page = get_post_page(Some(String::from("title")), None, None, Some(String::from("test")), None, None);
        assert!(invalid_html_page.check_valid_post().is_err());
        assert!(invalid_html_page.check_is_post().is_ok());
        assert!(invalid_html_page.check_valid_post_title().is_ok());
        assert!(invalid_html_page.check_valid_post_content().is_err());
    }

    #[test]
    fn test_page_get_main_and_md_content() {
        let plaintext_page = get_post_page(Some(String::from("title")), Some(String::from("content")), None, None, None, None);
        assert_eq!(
            plaintext_page.get_main_and_md_content(),
            Ok((plaintext_page.plaintext_source.clone().expect("Should have plaintext content"), None))
        );
        let source_page = get_post_page(Some(String::from("title")), None, Some(String::from("content")), None, None, None);
        assert_eq!(
            source_page.get_main_and_md_content(),
            get_html_and_markdown_strings(&source_page.source.clone().expect("Should have source").content, true)
        );
        let markdown_page = get_post_page(Some(String::from("title")), None, None, Some(String::from("content")), Some(MediaTypeMarkdownOrHtml::Markdown), None);
        assert_eq!(
            markdown_page.get_main_and_md_content(),
            get_html_and_markdown_strings(&markdown_page.content.clone().expect("Should have content"), true)
        );
        let html_page = get_post_page(Some(String::from("title")), None, None, Some(String::from("content")), Some(MediaTypeMarkdownOrHtml::Html), None);
        assert!(html_page.get_main_and_md_content().is_err());

        let none_media_type_page = get_post_page(Some(String::from("title")), None, None, Some(String::from("content")), None, None);
        assert!(none_media_type_page.get_main_and_md_content().is_err());

        let empty_source_page = get_post_page(Some(String::from("title")), Some(String::from("")), None, None, None, None);
        assert!(empty_source_page.get_main_and_md_content().is_err());

        let empty_content_page = get_post_page(Some(String::from("title")), Some(String::from("")), Some(String::from("")), Some(String::from("")), Some(MediaTypeMarkdownOrHtml::Markdown), None);
        assert!(empty_content_page.get_main_and_md_content().is_err());
    }

    #[test]
    fn test_page_creator() {
        let mut page = get_post_page(Some(String::from("title")), Some(String::from("content")), None, None, None, None);
        let expected_url = match page.attributed_to.clone() {
            AttributedTo::Forum(url) => Some(url.url().into()),
            _ => None,
        };
        assert_eq!(page.creator(), Ok(expected_url.expect("Should have creator url")));

        let creator_url = Url::parse("https://test.com/u/author").expect("Should be valid url");
        page.attributed_to = AttributedTo::Peertube(vec![
            AttributedToPeertube {
                kind: PersonOrGroupType::Person,
                id: creator_url.clone(),
            }
        ]);
        assert_eq!(page.creator(), Ok(creator_url.into()));

        page.attributed_to = AttributedTo::Peertube(vec![]);
        assert!(page.creator().is_err());
    }

    #[test]
    fn test_page_get_link() {
        let mut page = get_post_page(Some(String::from("title")), Some(String::from("content")), None, None, None, None);
        let attachment_url = Url::parse("https://test.com/link").expect("Should be valid url");
        let link_attachment = Attachment::Link(
            ApubLink {
                href: attachment_url.clone(),
                media_type: None,
                r#type: Default::default(),
            }
        );
        let image_attachment = Attachment::Image(
            ApubImage {
                kind: Default::default(),
                url: attachment_url.clone(),
                name: None,
            }
        );
        let document_attachment = Attachment::Document(
            ApubDocument {
                kind: Default::default(),
                url: attachment_url.clone(),
                media_type: None,
                name: None,
            }
        );
        let simple_link = Link::new(LinkType::Link, Some(attachment_url.to_string()), None, None);
        let image_link = Link::new(LinkType::Image, Some(attachment_url.to_string()), None, None);

        page.attachment = vec![];
        assert!(page.get_link().is_none());

        page.attachment = vec![
            link_attachment.clone(),
            image_attachment.clone(),
            document_attachment.clone(),
        ];
        assert_eq!(page.get_link(), Some(simple_link.clone()));

        page.attachment = vec![
            document_attachment.clone(),
            link_attachment.clone(),
            image_attachment.clone(),
        ];
        assert_eq!(page.get_link(), Some(simple_link));

        page.attachment = vec![
            image_attachment.clone(),
            document_attachment.clone(),
            link_attachment.clone(),
        ];
        assert_eq!(page.get_link(), Some(image_link));
    }
}