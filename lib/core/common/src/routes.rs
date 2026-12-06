#[cfg(feature = "ssr")]
use std::sync::LazyLock;

use const_format::concatcp;
use leptos::prelude::*;
use leptos_router::hooks::use_location;
use leptos_router::params::ParamsMap;
use url::Url;

use crate::errors::AppError;

pub const APP_ORIGIN_ENV: &str = "APP_ORIGIN";
pub const AUTH_CALLBACK_ROUTE: &str = "/authback";
pub const POPULAR_ROUTE: &str = "/popular";
pub const PUBLISH_ROUTE: &str = "/publish";
pub const USER_ROUTE_PREFIX: &str = "/users";
pub const USER_ROUTE_PARAM_NAME: &str = "username";
pub const SPHERE_ROUTE_PREFIX: &str = "/spheres";
pub const SPHERE_ROUTE_PARAM_NAME: &str = "sphere_name";
pub const CREATE_SPHERE_SUFFIX: &str = "/sphere";
pub const CREATE_SPHERE_ROUTE: &str = concatcp!(PUBLISH_ROUTE, CREATE_SPHERE_SUFFIX);
pub const SATELLITE_ROUTE_PREFIX: &str = "/satellites";
pub const SATELLITE_ROUTE_PARAM_NAME: &str = "satellite_id";
pub const CREATE_POST_SUFFIX: &str = "/post";
pub const CREATE_POST_ROUTE: &str = concatcp!(PUBLISH_ROUTE, CREATE_POST_SUFFIX);
pub const CREATE_POST_SPHERE_QUERY_PARAM: &str = "sphere";
pub const POST_ROUTE_PREFIX: &str = "/posts";
pub const POST_ROUTE_PARAM_NAME: &str = "post_name";
pub const COMMENT_ID_QUERY_PARAM: &str = "comment_id";
pub const SEARCH_ROUTE: &str = "/search";
pub const NOTIFICATION_ROUTE: &str = "/notification";
pub const SEARCH_TAB_QUERY_PARAM: &str = "type";
pub const ABOUT_SPHARE_ROUTE: &str = "/about_sphare";
pub const TERMS_AND_CONDITIONS_ROUTE: &str = "/terms_and_conditions";
pub const PRIVACY_POLICY_ROUTE: &str = "/privacy_policy";
pub const CONTENT_POLICY_ROUTE: &str = "/content_policy";
pub const RULES_ROUTE: &str = "/rules";
pub const FAQ_ROUTE: &str = "/faq";
pub const GITHUB_REPO_URL: &str = "https://github.com/winteler/sphare";

pub const ACTIVITY_PUB_INBOX_PATH: &str = "/inbox";
pub const ACTIVITY_PUB_OUTBOX_PATH: &str = "/outbox";
pub const ACTIVITY_PUB_BASE_RULE_PATH: &str = "/rules";
pub const ACTIVITY_PUB_MODERATORS_PATH: &str = "/moderators";
pub const ACTIVITY_PUB_FOLLOWERS_PATH: &str = "/followers";

#[cfg(feature = "ssr")]
static APP_ORIGIN: LazyLock<Result<Url, AppError>> = LazyLock::new(|| {
    let app_origin = std::env::var(APP_ORIGIN_ENV)?;
    let app_origin = Url::parse(&app_origin)?;
    Ok(app_origin)
});

#[cfg(feature = "ssr")]
pub fn get_app_origin() -> Result<String, AppError> {
    Ok(std::env::var(APP_ORIGIN_ENV)?)
}

#[cfg(feature = "ssr")]
pub fn get_apub_shared_inbox() -> Result<Url, AppError> {
    let app_origin = APP_ORIGIN.clone()?;
    let shared_inbox = app_origin.join(ACTIVITY_PUB_INBOX_PATH)?;
    Ok(shared_inbox)
}

#[cfg(not(feature = "ssr"))]
pub fn get_app_origin() -> Result<String, AppError> {
    window().location().origin().map_err(|_| AppError::new("Failed to get base url"))
}

pub fn get_current_url() -> Signal<String> {
    Signal::derive(|| {
        format!("{}{}", get_app_origin().unwrap_or_default(), use_location().pathname.get())
    })
}

/// # Returns the path to a user's profile
///
/// ```
/// use url::Url;
/// use sphare_core_common::routes::append_path_segment_to_url;
///
/// assert_eq!(
///     append_path_segment_to_url(Url::parse("https://www.sphare.space/test").expect("Should parse 1st url"), "append").to_string(),
///     "https://www.sphare.space/test/append"
/// );
/// assert_eq!(
///     append_path_segment_to_url(Url::parse("https://www.sphare.space/test/").expect("Should parse 2nd url"), "append").to_string(),
///     "https://www.sphare.space/test/append"
/// );
/// ```
pub fn append_path_segment_to_url(mut url: Url, segment: &str) -> Url {
    let path = url.path();
    let separator = if path.ends_with('/') { "" } else { "/" };
    url.set_path(&format!("{}{}{}", path, separator, segment));
    url
}

/// # Returns the path to a user's profile
///
/// ```
/// use sphare_core_common::routes::get_profile_path;
///
/// assert_eq!(get_profile_path("test"), "/users/test");
/// ```
pub fn get_profile_path(
    username: &str,
) -> String {
    format!("{USER_ROUTE_PREFIX}/{username}")
}

/// # Returns the url to a user's profile
///
/// ```
/// use sphare_core_common::routes::get_profile_path;
///
/// assert_eq!(get_profile_path("test"), "/users/test");
/// ```
pub fn get_profile_link(
    username: &str,
) -> Result<Url, AppError> {
    let base_url = get_app_origin().unwrap_or_default();
    let profile_path = get_profile_path(username);
    let profile_link = Url::parse(&base_url)?.join(&profile_path)?;
    Ok(profile_link)
}

/// Get a memo returning the last valid user id from the url. Used to avoid triggering resources when leaving pages.
pub fn get_username_memo(params: Memo<ParamsMap>) -> Memo<String> {
    Memo::new(move |current_username: Option<&String>| {
        if let Some(new_username) = params.read().get_str(USER_ROUTE_PARAM_NAME) {
            new_username.to_string()
        } else {
            log::trace!("Could not find new user id, reuse current user id: {current_username:?}");
            current_username.cloned().unwrap_or_default()
        }
    })
}

/// # Returns the path to a sphere given its name
///
/// ```
/// use sphare_core_common::routes::get_sphere_path;
///
/// assert_eq!(get_sphere_path("test"), "/spheres/test");
/// ```
pub fn get_sphere_path(
    sphere_name: &str,
) -> String {
    format!("{SPHERE_ROUTE_PREFIX}/{sphere_name}")
}

/// # Returns the link to a sphere given its name
pub fn get_sphere_url(
    sphere_name: &str,
) -> Result<Url, AppError> {
    let base_url = get_app_origin().unwrap_or_default();
    let sphere_path = get_sphere_path(sphere_name);
    let sphere_url = Url::parse(&base_url)?.join(&sphere_path)?;
    Ok(sphere_url)
}

/// # Extract the sphere name from the current path, if it exists
///
/// ```
/// use sphare_core_common::routes::get_sphere_from_path;
///
/// assert_eq!(get_sphere_from_path("test"), None);
/// assert_eq!(get_sphere_from_path("/spheres/test"), Some(String::from("test")));
/// ```
pub fn get_sphere_from_path(path: &str) -> Option<String> {
    if path.starts_with(SPHERE_ROUTE_PREFIX) {
        let mut path_part_it = path.split("/");
        Some(String::from(path_part_it.nth(2).unwrap_or("")))
    } else {
        None
    }
}

pub fn get_sphere_name(sphere_name: RwSignal<String>) {
    let path = window().location().pathname().unwrap_or_default();
    sphere_name.update(|name| *name = get_sphere_from_path(&path).unwrap_or_default());
}

/// Get the current sphere name from the path. When the current path does not contain a sphere, returns the last valid sphere. Used to avoid sending a request when leaving a page
pub fn get_sphere_name_memo(params: Memo<ParamsMap>) -> Memo<String> {
    Memo::new(move |current_sphere_name: Option<&String>| {
        if let Some(new_sphere_name) = params.read().get_str(SPHERE_ROUTE_PARAM_NAME) {
            log::trace!("Current sphere name {current_sphere_name:?}, new sphere name: {new_sphere_name}");
            new_sphere_name.to_string()
        } else {
            log::trace!("No valid sphere name, keep current value: {current_sphere_name:?}");
            current_sphere_name.cloned().unwrap_or_default()
        }
    })
}

/// # Returns a signal containing the path to a satellite given its id and sphere name
///
/// ```
/// use sphare_core_common::routes::get_satellite_path;
/// assert_eq!(get_satellite_path("test".into(), 1), "/spheres/test/satellites/1".to_string());
/// ```
pub fn get_satellite_path(
    sphere_name: &str,
    satellite_id: i64
) -> String {
    format!("{SPHERE_ROUTE_PREFIX}/{}{SATELLITE_ROUTE_PREFIX}/{}", sphere_name, satellite_id)
}

/// # Returns a signal containing the path to a satellite given its id and sphere name
///
/// ```
/// use sphare_core_common::routes::get_satellite_path_signal;
/// use leptos::prelude::*;
/// let owner = Owner::new();
/// owner.set();
/// assert_eq!(get_satellite_path_signal("test".into(), 1).get_untracked(), "/spheres/test/satellites/1".to_string());
/// ```
pub fn get_satellite_path_signal(
    sphere_name: Signal<String>,
    satellite_id: i64
) -> Signal<String> {
    Signal::derive(move || get_satellite_path(&sphere_name.read(), satellite_id))
}

/// # Returns the url to a satellite given its id and sphere name
pub fn get_satellite_link(
    sphere_name: &str,
    satellite_id: i64,
) -> Result<String, AppError> {
    let base_url = get_app_origin().unwrap_or_default();
    let satellite_path = get_satellite_path(sphere_name, satellite_id);
    let satellite_url = Url::parse(&base_url)?.join(&satellite_path)?.to_string();
    Ok(satellite_url)
}

/// Get a memo returning the last valid satellite_id from the url. Used to avoid triggering resources when leaving pages
pub fn get_satellite_id_memo(params: Memo<ParamsMap>) -> Memo<i64> {
    Memo::new(move |current_satellite_id: Option<&i64>| {
        if let Some(new_satellite_id_str) = params.read().get_str(SATELLITE_ROUTE_PARAM_NAME) {
            if let Ok(new_satellite_id) = new_satellite_id_str.parse::<i64>() {
                log::trace!("Current satellite id: {current_satellite_id:?}, new satellite id: {new_satellite_id}");
                new_satellite_id
            } else {
                log::trace!("Could not parse new satellite id: {new_satellite_id_str}, reuse current satellite id: {current_satellite_id:?}");
                current_satellite_id.cloned().unwrap_or_default()
            }
        } else {
            log::trace!("Could not find new satellite id, reuse current satellite id: {current_satellite_id:?}");
            current_satellite_id.cloned().unwrap_or_default()
        }
    })
}

pub fn get_create_post_path() -> Signal<String> {
    Signal::derive(|| {
        let current_sphere = get_sphere_from_path(&*use_location().pathname.read());
        if let Some(sphere_name) = current_sphere {
            format!("{CREATE_POST_ROUTE}?{CREATE_POST_SPHERE_QUERY_PARAM}={sphere_name}")
        } else {
            String::from(CREATE_POST_ROUTE)
        }
    })
}

/// # Returns the path to a post given its id, sphere and optional satellite
///
/// ```
/// use sphare_core_common::routes::get_post_path;
///
/// assert_eq!(get_post_path("test", None, 1), "/spheres/test/posts/1");
/// assert_eq!(get_post_path("test", Some(1), 2), "/spheres/test/satellites/1/posts/2");
/// ```
pub fn get_post_path(
    sphere_name: &str,
    satellite_id: Option<i64>,
    post_id: i64,
) -> String {
    match satellite_id {
        Some(satellite_id) => format!(
            "{SPHERE_ROUTE_PREFIX}/{sphere_name}{SATELLITE_ROUTE_PREFIX}/{satellite_id}{POST_ROUTE_PREFIX}/{}",
            post_id
        ),
        None => format!("{SPHERE_ROUTE_PREFIX}/{sphere_name}{POST_ROUTE_PREFIX}/{}", post_id)
    }
}

/// Returns the url to a post given its id, sphere and optional satellite
pub fn get_post_link(
    sphere_name: &str,
    satellite_id: Option<i64>,
    post_id: i64,
) -> Result<String, AppError> {
    let base_url = get_app_origin().unwrap_or_default();
    let post_path = get_post_path(sphere_name, satellite_id, post_id);
    let post_url = Url::parse(&base_url)?.join(&post_path)?.to_string();
    Ok(post_url)
}

/// Returns the path to a comment given its id, post_id, sphere and optional satellite
///
/// ```
/// use sphare_core_common::routes::get_comment_path;
///
/// assert_eq!(get_comment_path("test", None, 1, 2), "/spheres/test/posts/1?comment_id=2");
/// assert_eq!(get_comment_path("test", Some(1), 2, 3), "/spheres/test/satellites/1/posts/2?comment_id=3");
/// ```
pub fn get_comment_path(
    sphere_name: &str,
    satellite_id: Option<i64>,
    post_id: i64,
    comment_id: i64,
) -> String {
    match satellite_id {
        Some(satellite_id) => format!(
            "{SPHERE_ROUTE_PREFIX}/{sphere_name}{SATELLITE_ROUTE_PREFIX}/{satellite_id}{POST_ROUTE_PREFIX}/{post_id}?{COMMENT_ID_QUERY_PARAM}={comment_id}"
        ),
        None => format!("{SPHERE_ROUTE_PREFIX}/{sphere_name}{POST_ROUTE_PREFIX}/{post_id}?{COMMENT_ID_QUERY_PARAM}={comment_id}")
    }
}

/// # Returns the url to a comment given its id, post_id, sphere and optional satellite
pub fn get_comment_link(
    sphere_name: &str,
    satellite_id: Option<i64>,
    post_id: i64,
    comment_id: i64,
) -> Result<String, AppError> {
    let base_url = get_app_origin().unwrap_or_default();
    let comment_path = get_comment_path(sphere_name, satellite_id, post_id, comment_id);
    let comment_url = Url::parse(&base_url)?.join(&comment_path)?.to_string();
    Ok(comment_url)
}

/// Get a memo returning the last valid post id from the url. Used to avoid triggering resources when leaving pages
pub fn get_post_id_memo(params: Memo<ParamsMap>) -> Memo<i64> {
    Memo::new(move |current_post_id: Option<&i64>| {
        if let Some(new_post_id_string) = params.read().get_str(POST_ROUTE_PARAM_NAME) {
            if let Ok(new_post_id) = new_post_id_string.parse::<i64>() {
                log::trace!("Current post id: {current_post_id:?}, new post id: {new_post_id}");
                new_post_id
            } else {
                log::trace!("Could not parse new post id: {new_post_id_string}, reuse current post id: {current_post_id:?}");
                current_post_id.cloned().unwrap_or_default()
            }
        } else {
            log::trace!("Could not find new post id, reuse current post id: {current_post_id:?}");
            current_post_id.cloned().unwrap_or_default()
        }
    })
}

#[cfg(test)]
mod tests {
    use sealed_test::prelude::*;

    use crate::routes::{get_app_origin, get_comment_link, get_post_link, APP_ORIGIN_ENV};

    #[sealed_test]
    fn test_get_post_link() {
        unsafe {
            std::env::set_var(APP_ORIGIN_ENV, "https://sphare.space");
        }
        let origin = get_app_origin().expect("Should get origin");
        assert_eq!(get_post_link("test", None, 1), Ok(format!("{origin}/spheres/test/posts/1")));
        assert_eq!(get_post_link("test", Some(1), 2), Ok(format!("{origin}/spheres/test/satellites/1/posts/2")));
    }

    #[sealed_test]
    fn test_get_comment_link() {
        unsafe {
            std::env::set_var(APP_ORIGIN_ENV, "https://sphare.space");
        }
        let origin = get_app_origin().expect("Should get origin");
        assert_eq!(get_comment_link("test", None, 1, 2), Ok(format!("{origin}/spheres/test/posts/1?comment_id=2")));
        assert_eq!(get_comment_link("test", Some(1), 2, 3), Ok(format!("{origin}/spheres/test/satellites/1/posts/2?comment_id=3")));
    }
}