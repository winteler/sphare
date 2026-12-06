use std::num::NonZeroUsize;
use std::str::FromStr;
use std::sync::{Arc};

use activitypub_federation::config::{FederationConfig, FederationMiddleware};
use activitypub_federation::FEDERATION_CONTENT_TYPE;
use axum::body::Body;
use axum::http::HeaderValue;
use axum::{body::Body as AxumBody, extract::{Path, State}, http::Request, response::{IntoResponse, Response}, routing::get, Router};
use axum::http::header::ACCEPT;
use axum_session::{Key, SessionConfig, SessionLayer, SessionStore};
use axum_session_auth::{AuthConfig, AuthSessionLayer};
use axum_session_sqlx::SessionPgPool;
use base64::{engine::general_purpose, Engine};
use leptos::prelude::*;
use leptos_axum::{generate_route_list, handle_server_fns_with_context, LeptosRoutes};
use sqlx::PgPool;
use tower::ServiceExt;
use url::Url;
use sphare_core_common::db_utils::create_db_pool;
use sphare_core_common::env::ssr::LEPTOS_ENV;
use sphare_core_common::instance::ssr::{init_local_instance};
use sphare_core_user::session::ssr::{AuthSession};
use sphare_core_user::user::ssr::UserLockCache;
use sphare_core_user::user::User;
use sphare_core_sphere::rule::ssr::init_base_rules;

use sphare_iface_user::user::ssr::http_get_user;

use sphare_app::app::*;
use sphare_core_common::activity_pub::ApubHelper;
use sphare_core_common::routes::{get_app_origin};

use crate::fallback::file_and_error_handler;
use crate::state::{AppState, RouterState};

mod fallback;
mod state;

pub const SESSION_KEY_ENV : &str = "SESSION_KEY";
pub const SESSION_DB_KEY_ENV : &str = "SESSION_DB_KEY";
pub const USER_LOCK_CACHE_SIZE_ENV : &str = "USER_LOCK_CACHE_SIZE";
pub const POST_SCORE_UPDATE_INTERVAL_S_ENV : &str = "POST_SCORE_UPDATE_INTERVAL_S";
const LD_JSON_MEDIA_TYPE: &str = "application/ld+json";
const AP_LD_PROFILE: &str = "https://www.w3.org/ns/activitystreams";

pub fn get_session_key() -> Key {
    match std::env::var(SESSION_KEY_ENV) {
        Ok(key) => {
            log::debug!("Got session key from env variable.");
            Key::from(&general_purpose::STANDARD.decode(key).expect("Failed to decode session key"))
        },
        Err(_) => {
            log::info!("Could not find session key in env variable, generate one.");
            Key::generate()
        }
    }
}

pub fn get_session_db_key() -> Key {
    match std::env::var(SESSION_DB_KEY_ENV) {
        Ok(key) => {
            log::debug!("Got session db key from env variable.");
            Key::from(&general_purpose::STANDARD.decode(key).expect("Failed to decode session db key"))
        },
        Err(_) => {
            log::info!("Could not find session db key in env variable, generate one.");
            Key::generate()
        }
    }
}

pub fn get_user_lock_cache_size() -> NonZeroUsize {
    let default_size = NonZeroUsize::new(1000000).expect("Should initialize NonZeroUsize");
    match std::env::var(USER_LOCK_CACHE_SIZE_ENV) {
        Ok(value) => {
            log::debug!("Got session db key from env variable.");
            match NonZeroUsize::from_str(&value) {
                Ok(value) => value,
                Err(_) => {
                    log::error!("Could not parse user lock cache size as NonZeroUsize.");
                    default_size
                }
            }
        },
        Err(_) => {
            log::debug!("Could not find user lock cache size in env variable, take default value.");
            default_size
        }
    }
}

async fn get_federation_config(db_pool: PgPool) -> Result<FederationConfig<ApubHelper>, Error> {
    let database_handle = ApubHelper::new(db_pool, get_app_origin()?);
    let config = FederationConfig::builder()
        .domain(get_app_origin()?)
        .app_data(database_handle)
        .build()
        .await?;
    Ok(config)
}

async fn get_activitypub_router(db_pool: &PgPool) -> Router {
    let federation_config = get_federation_config(db_pool.clone()).await.expect("Should be able to get federation config");

    Router::new()
        .route("/users/{name}", get(http_get_user))
        .layer(FederationMiddleware::new(federation_config))
}

fn wants_activity_pub_format(accept_header: &str) -> bool {
    accept_header.split(',').any(|part| {
        let media_type = part.split(';').next().unwrap_or("").trim();
        if media_type == FEDERATION_CONTENT_TYPE {
            return true;
        }
        if media_type == LD_JSON_MEDIA_TYPE {
            // check for the activitystreams profile parameter
            return part.contains(AP_LD_PROFILE);
        }
        false
    })
}

async fn root_dispatch(
    State(router_state): State<RouterState>,
    req: Request<AxumBody>,
) -> Response {
    let is_federation = req
        .headers()
        .get(ACCEPT)
        .and_then(|v| v.to_str().ok())
        .map(wants_activity_pub_format)
        .unwrap_or(false);

    let router = match is_federation {
        true => {
            log::debug!("Handling ActivityPub request, uri: {}", req.uri());
            router_state.activity_pub_router
        },
        false => router_state.leptos_router
    };
    router.clone().oneshot(req).await.into_response()
}

async fn server_fn_handler(
    State(app_state): State<AppState>,
    auth_session: AuthSession,
    path: Path<String>,
    request: Request<AxumBody>,
) -> impl IntoResponse {
    log::debug!("{path:?}");

    handle_server_fns_with_context(
        move || {
            provide_context(auth_session.clone());
            provide_context(app_state.db_pool.clone());
            provide_context(app_state.user_lock_cache.clone());
        },
        request,
    ).await
}

async fn leptos_routes_handler(
 auth_session: AuthSession,
 app_state: State<AppState>,
 req: Request<AxumBody>,
) -> Response {
    let leptos_options = app_state.leptos_options.clone();
    let db_pool = app_state.db_pool.clone();
    let user_lock_cache = app_state.user_lock_cache.clone();
    let user_agent= UserAgentHeader {
        value: req.headers().get("User-Agent").map(|value: &HeaderValue| value.to_str().unwrap_or_default().to_string())
    };
    let handler = leptos_axum::render_route_with_context(
        app_state.routes.clone(),
        move || {
            provide_context(auth_session.clone());
            provide_context(db_pool.clone());
            provide_context(user_lock_cache.clone());
            provide_context(user_agent.clone());
        },
        move || shell(leptos_options.clone()),
    );
    let mut response = handler(app_state, req).await.into_response();
    add_security_headers(&mut response);
    response
}

fn add_security_headers(response: &mut Response<Body>) {
    let headers = response.headers_mut();

    headers.insert("X-Content-Type-Options", HeaderValue::from_static("nosniff"));
    headers.insert("X-Frame-Options", HeaderValue::from_static("DENY"));
    headers.insert("Referrer-Policy", HeaderValue::from_static("strict-origin-when-cross-origin"));
    headers.insert("Permissions-Policy", HeaderValue::from_static("geolocation=(), microphone=(), camera=(), fullscreen=(self)"));
    headers.insert("Cross-Origin-Opener-Policy", HeaderValue::from_static("same-origin"));
    headers.insert("Cross-Origin-Resource-Policy", HeaderValue::from_static("same-origin"));
    headers.insert("X-XSS-Protection", HeaderValue::from_static("0")); // legacy, but harmless
    headers.insert(
        "Strict-Transport-Security",
        HeaderValue::from_static("max-age=31536000; includeSubDomains; preload"),
    );
}

#[tokio::main]
async fn main() {
    simple_logger::init_with_level(log::Level::Info).expect("Should be able to initialize logging.");

    let subscriber = tracing_subscriber::fmt().with_max_level(tracing::Level::ERROR).finish();
    tracing::subscriber::set_global_default(subscriber).expect("setting tracing default failed");

    let pool = create_db_pool().await.expect("Failed to create db pool");

    sqlx::migrate!("../../migrations/")
        .run(&pool)
        .await
        .expect("Should be able to run SQLx migrations.");

    let app_origin = &get_app_origin().expect("App origin should be set");
    let instance_url = Url::parse(&app_origin).expect("App origin url should be valid");
    init_local_instance(&instance_url, &pool).await.expect("Failed to upsert own-instance");
    init_base_rules(&pool).await.expect("Failed to initialize base rules");

    let session_config = SessionConfig::default()
        .with_table_name("sessions")
        // 'Key::generate()' will generate a new key each restart of the server.
        // If you want it to be more permanent then generate and set it to a config file.
        // If with_key() is used it will set all cookies as private, which guarantees integrity, and authenticity.
        .with_key(get_session_key())
        // This is how we would Set a Database Key to encrypt as store our per session keys.
        // This MUST be set in order to use SecurityMode::PerSession.
        .with_database_key(get_session_db_key())
        .with_secure(*LEPTOS_ENV == Env::PROD);

    let auth_config = AuthConfig::<i64>::default();
    let session_store = SessionStore::<SessionPgPool>::new(
        Some(pool.clone().into()), session_config
    ).await.unwrap();

    let activity_pub_router = get_activitypub_router(&pool).await;

    // Setting get_configuration(None) means we'll be using cargo-leptos's env values
    // For deployment these variables are:
    // <https://github.com/leptos-rs/start-axum#executing-a-server-on-a-remote-machine-without-the-toolchain>
    // Alternately a file can be specified such as Some("Cargo.toml")
    // The file would need to be included with the executable when moved to deployment
    let conf = get_configuration(None).unwrap();
    let leptos_options = conf.leptos_options;
    let addr = leptos_options.site_addr;
    let routes = generate_route_list(App);

    let app_state = AppState {
        leptos_options: leptos_options.clone(),
        db_pool: pool.clone(),
        user_lock_cache: Arc::new(UserLockCache::new(get_user_lock_cache_size())),
        routes: routes.clone(),
    };

    // build our application with a route
    let leptos_router = Router::new()
        .route(
            "/api/{id}",
            get(server_fn_handler).post(server_fn_handler)
        )
        .leptos_routes_with_handler(routes, get(leptos_routes_handler))
        .fallback(file_and_error_handler)
        .layer(
            AuthSessionLayer::<User, i64, SessionPgPool, PgPool>::new(
                Some(pool.clone())
            ).with_config(auth_config)
        )
        .layer(SessionLayer::new(session_store))
        .with_state(app_state);

    let router_state = RouterState {
        activity_pub_router,
        leptos_router,
    };

    let app = Router::new()
        .fallback(root_dispatch)
        .with_state(router_state);

    // run our app with hyper
    // `axum::Server` is a re-export of `hyper::Server`
    log::info!("listening on http://{}", &addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app.into_make_service())
        .await
        .unwrap();
}

#[cfg(test)]
mod tests {
    use activitypub_federation::FEDERATION_CONTENT_TYPE;
    use crate::{wants_activity_pub_format, AP_LD_PROFILE, LD_JSON_MEDIA_TYPE};

    #[test]
    fn test_wants_activity_pub_format() {
        let ld_json_ap_header = format!("{LD_JSON_MEDIA_TYPE};{AP_LD_PROFILE}");
        assert_eq!(wants_activity_pub_format(""), false);
        assert_eq!(wants_activity_pub_format("text/html,application/xhtml+xml"), false);
        assert_eq!(wants_activity_pub_format(FEDERATION_CONTENT_TYPE), true);
        assert_eq!(wants_activity_pub_format(&format!("text/html,application/xhtml+xml,{FEDERATION_CONTENT_TYPE}")), true);
        assert_eq!(wants_activity_pub_format(&ld_json_ap_header), true);
        assert_eq!(wants_activity_pub_format(&format!("text/html,application/xhtml+xml,{ld_json_ap_header}")), true);
    }
}