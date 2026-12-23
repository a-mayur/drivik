mod access;
mod activity;
mod admin;
mod app;
mod app_passwords;
mod audit;
mod auth;
mod config;
mod crypto;
mod dav;
mod db;
mod error;
mod history;
mod items;
mod jobs;
mod links;
mod marks;
mod previews;
mod setup;
mod shares;
mod shrink;
mod storage;
mod tls;
mod uploads;
mod web;

use std::collections::HashSet;
use std::io::IsTerminal;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::middleware::{from_fn, from_fn_with_state};
use axum::routing::{any, delete, get, patch, post, put};

use app::{App, AppState, Settings};
use auth::Attempts;
use config::Config;
use crypto::MasterKey;
use storage::Storage;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_target(false)
        .with_ansi(std::io::stdout().is_terminal())
        .init();
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        std::process::exit(healthcheck().await);
    }
    if let Err(message) = run().await {
        tracing::error!("startup failed: {message}");
        std::process::exit(1);
    }
}

async fn healthcheck() -> i32 {
    let bind = std::env::var("DRIVIK_BIND").unwrap_or_else(|_| "0.0.0.0:8443".into());
    let port = bind.rsplit(':').next().unwrap_or("8443");
    match tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::TcpStream::connect(format!("127.0.0.1:{port}")),
    )
    .await
    {
        Ok(Ok(_)) => 0,
        _ => 1,
    }
}

async fn run() -> Result<(), String> {
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .map_err(|_| "cannot install the TLS crypto provider".to_string())?;
    let config = Config::from_env()?;
    std::fs::create_dir_all(&config.config_dir)
        .map_err(|e| format!("cannot create {}: {e}", config.config_dir.display()))?;
    let storage = Storage::prepare(&config.data_dir)?;
    let master = MasterKey::load_or_create(&config.config_dir.join("master.key"))?;
    let db = db::connect(&config.database_url).await?;
    db::check_master_key(&db, &master, &storage).await?;
    let settings: Settings = sqlx::query_as(app::SETTINGS_SELECT)
        .fetch_one(&db)
        .await
        .map_err(|e| format!("cannot read settings: {e}"))?;
    let shrinker = tokio::task::spawn_blocking(shrink::Shrinker::start)
        .await
        .map_err(|e| e.to_string())??;
    if let Some(hw) = shrinker.missing_hw(&settings.hw_accel) {
        tracing::warn!(
            "hardware video encoding is set to {hw}, but it was not found; video shrink jobs will fail"
        );
    }
    let tls = tls::load(&config).await?;
    if tls.self_signed {
        tracing::info!(
            "using the self-signed certificate in {}",
            tls::self_signed_cert_path(&config).display()
        );
    }

    let setup_code = if setup::admin_exists(&db)
        .await
        .map_err(|e| format!("cannot read users: {e}"))?
    {
        None
    } else {
        let code = setup::new_setup_code();
        tracing::warn!(
            "no admin yet. Open https://<this server>:{}/ and enter this setup code: {code}",
            config.bind.port()
        );
        Some(code)
    };
    let dummy_hash = auth::hash_password(crypto::random_token())
        .await
        .map_err(|e| e.message)?;

    let bind = config.bind;
    drop(config);
    let app: AppState = Arc::new(App {
        db,
        master,
        storage,
        settings: RwLock::new(settings),
        setup_code: Mutex::new(setup_code),
        tls_self_signed: tls.self_signed,
        dummy_hash,
        login_attempts: Attempts::default(),
        busy_uploads: Mutex::new(HashSet::new()),
        link_attempts: Attempts::default(),
        shrink: shrinker,
        renderers: Arc::new(tokio::sync::Semaphore::new(previews::RENDERERS)),
        previews_seen: Attempts::default(),
        dav_refusals: Attempts::default(),
        dav_locks: dav::Locks::default(),
    });
    tokio::spawn(jobs::run(app.clone()));
    tokio::spawn(shrink::run(app.clone()));

    let handle = axum_server::Handle::new();
    tokio::spawn(shutdown_on_signal(handle.clone()));
    tracing::info!(
        "Drivik {} listening on https://{bind}",
        env!("CARGO_PKG_VERSION")
    );
    let mut server = axum_server::bind_rustls(bind, tls.config).handle(handle);
    // The default windows of 1 MiB leave uploads over HTTP/2 waiting most of the time.
    server
        .http_builder()
        .http2()
        .initial_stream_window_size(HTTP2_WINDOW)
        .initial_connection_window_size(HTTP2_WINDOW);
    server
        .serve(router(app).into_make_service_with_connect_info::<SocketAddr>())
        .await
        .map_err(|e| format!("server error: {e}"))
}

/// How much of an upload may be on its way before the server has read it.
const HTTP2_WINDOW: u32 = 4 << 20;

fn router(app: AppState) -> Router {
    let admin = Router::new()
        .route("/overview", get(admin::overview))
        .route("/users", get(admin::list_users).post(admin::create_user))
        .route("/users/{id}", patch(admin::update_user))
        .route("/users/{id}/password", post(admin::reset_password))
        .route("/users/{id}/sessions", get(admin::user_sessions))
        .route("/users/{id}/sessions/revoke", post(admin::revoke_sessions))
        .route("/users/{id}/app-passwords", get(app_passwords::of_user))
        .route(
            "/settings",
            get(admin::get_settings).put(admin::put_settings),
        )
        .route("/access", get(shares::admin_access))
        .route("/links", get(links::admin_links))
        .route("/links/{id}/approve", post(links::approve_link))
        .route("/links/{id}/reject", post(links::reject_link))
        .route("/jobs", get(shrink::admin_jobs))
        .route("/jobs/{id}/cancel", post(shrink::cancel_job))
        .route("/jobs/{id}/retry", post(shrink::retry_job))
        .route("/audit", get(admin::audit_list))
        .route("/audit.csv", get(admin::audit_csv))
        .route_layer(from_fn(auth::require_admin));

    let user = Router::new()
        .route("/me", get(auth::me))
        .route("/me/sessions", get(auth::my_sessions))
        .route("/me/sessions/{id}", delete(auth::revoke_my_session))
        .route(
            "/me/app-passwords",
            get(app_passwords::mine).post(app_passwords::create),
        )
        .route("/me/app-passwords/{id}", delete(app_passwords::revoke))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/password", post(auth::change_password))
        .route("/folders", post(items::create_folder))
        .route("/folders/{id}/children", get(items::list))
        .route(
            "/items/{id}",
            get(items::item_details).delete(items::delete_forever),
        )
        .route("/items/{id}/content", get(items::download))
        .route("/items/{id}/thumbnail", get(previews::thumbnail))
        .route("/items/{id}/preview/{part}", get(previews::preview))
        .route("/items/{id}/activity", get(activity::list))
        .route("/items/{id}/star", put(marks::star).delete(marks::unstar))
        .route("/starred", get(marks::starred))
        .route("/recent", get(marks::recent))
        .route(
            "/items/{id}/shrink",
            get(shrink::state).post(shrink::request),
        )
        .route("/items/{id}/versions", get(history::list))
        .route(
            "/items/{id}/versions/{version}/content",
            get(history::download),
        )
        .route(
            "/items/{id}/versions/{version}/restore",
            post(history::restore),
        )
        .route("/shrink/options", get(shrink::options))
        .route("/items/{id}/rename", post(items::rename))
        .route("/items/{id}/move", post(items::move_item))
        .route("/items/{id}/trash", post(items::trash))
        .route("/items/{id}/restore", post(items::restore))
        .route("/trash", get(items::list_trash))
        .route("/trash/empty", post(items::empty_trash))
        .route("/search", get(items::search))
        .route("/users/lookup", get(shares::lookup_user))
        .route("/shared", get(shares::shared_with_me))
        .route("/shared/unseen", get(shares::shared_unseen))
        .route("/items/{id}/shares", get(shares::list_shares))
        .route(
            "/items/{id}/shares/{user_id}",
            put(shares::put_share).delete(shares::delete_share),
        )
        .route(
            "/items/{id}/links",
            get(links::list_item_links).post(links::request_link),
        )
        .route(
            "/links/{id}",
            patch(links::update_link).delete(links::revoke_link),
        )
        .route("/uploads", post(uploads::create))
        .route(
            "/uploads/{id}",
            get(uploads::status)
                .put(uploads::append)
                .delete(uploads::cancel)
                .layer(DefaultBodyLimit::disable()),
        )
        .route("/uploads/{id}/complete", post(uploads::complete))
        .nest("/admin", admin)
        .route_layer(from_fn_with_state(app.clone(), auth::require_user));

    let public = Router::new()
        .route("/s/{token}", get(links::public_info))
        .route("/s/{token}/unlock", post(links::unlock))
        .route("/s/{token}/folders/{id}/children", get(links::public_list))
        .route("/s/{token}/items/{id}/content", get(links::public_download))
        .route(
            "/s/{token}/items/{id}/preview/{part}",
            get(links::public_preview),
        )
        .route("/s/{token}/items/{id}/rename", post(links::public_rename))
        .route("/s/{token}/items/{id}/trash", post(links::public_trash))
        .route("/s/{token}/uploads", post(links::public_upload_create))
        .route(
            "/s/{token}/uploads/{id}",
            get(links::public_upload_status)
                .put(links::public_upload_append)
                .delete(links::public_upload_cancel)
                .layer(DefaultBodyLimit::disable()),
        )
        .route(
            "/s/{token}/uploads/{id}/complete",
            post(links::public_upload_complete),
        );

    let api = Router::new()
        .route("/setup", get(setup::status).post(setup::create_admin))
        .route("/auth/login", post(auth::login))
        .merge(public)
        .merge(user)
        .layer(from_fn(auth::csrf));

    Router::new()
        .nest("/api/v1", api)
        .route("/dav", any(dav::handle))
        .route("/dav/", any(dav::handle))
        .route("/dav/{*path}", any(dav::handle))
        .route("/healthz", get(|| async { "ok" }))
        .fallback(web::static_file)
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(from_fn(web::security_headers))
        .with_state(app)
}

async fn shutdown_on_signal(handle: axum_server::Handle) {
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .expect("cannot install SIGTERM handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
    tracing::info!("shutting down");
    handle.graceful_shutdown(Some(Duration::from_secs(10)));
}
