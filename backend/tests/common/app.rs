use std::sync::Arc;
use zerf::services::{categories, holidays};
use zerf::{build_app, config::Config, AppState};

use super::client::TestClient;
use super::containers::shared_postgres_port;
use super::helpers::{create_isolated_database, init_test_database, reference_date, seed_admin};
use zerf::time_calc::CalendarNumbers;

/// A running test application with its own database and HTTP client.
pub struct TestApp {
    pub base_url: String,
    pub admin_password: String,
    pub state: AppState,
    /// Admin URL used to drop the test database again when the app is dropped.
    admin_database_url: String,
    /// Name of the isolated test database, dropped when the app is dropped.
    database_name: String,
}

impl TestApp {
    /// Boot a fully isolated test application.
    ///
    /// Creates an isolated database in the run's shared Postgres container,
    /// migrates it, seeds initial data, and starts the Axum server on a
    /// random port.
    pub async fn spawn() -> Self {
        Self::spawn_inner(None, false).await
    }

    /// Like [`spawn`] but configured as if behind the reverse proxy
    /// (`trust_proxy`), so a test can choose each request's client address
    /// with the `X-Real-IP` header.
    pub async fn spawn_behind_proxy() -> Self {
        Self::spawn_inner(None, true).await
    }

    /// Like [`spawn`] but with a `public_url` set in the config.
    /// Used to test that the app URL is appended to email bodies but not to
    /// in-app notification bodies.
    pub async fn spawn_with_public_url(public_url: &str) -> Self {
        Self::spawn_inner(Some(public_url.to_string()), false).await
    }

    /// Like [`spawn`] but skips the admin seed step, leaving the database
    /// completely empty of users.  Use this when testing the initial-setup
    /// endpoint (`POST /api/v1/auth/setup`) so the call can actually succeed.
    pub async fn spawn_unseeded() -> (Self, String) {
        Self::spawn_unseeded_inner().await
    }

    async fn spawn_unseeded_inner() -> (Self, String) {
        let (admin_database_url, database_url_base) = postgres_endpoint();

        let database_name = create_isolated_database(&admin_database_url)
            .await
            .expect("failed to create isolated test database");
        let database_url = format!("{}/{}", database_url_base, database_name);

        let cfg = Config {
            database_url: database_url.clone(),
            session_secret: "integration-test-secret-do-not-use-in-prod-32-characters".into(),
            app_version: "test".into(),
            git_commit: "test".into(),
            bind: "127.0.0.1:0".into(),
            static_dir: "static".into(),
            public_url: None,
            allowed_origins: vec![],
            secure_cookies: false,
            enforce_origin: false,
            enforce_csrf: false,
            trust_proxy: false,
        };

        let pool = init_test_database(&cfg.database_url)
            .await
            .expect("failed to init test database");
        categories::ensure_initial(&pool)
            .await
            .expect("failed to seed categories");
        sqlx::query(
            "INSERT INTO app_settings(key, value) \
             VALUES ('country', 'DE'), ('region', 'DE-BW') \
             ON CONFLICT (key) DO NOTHING",
        )
        .execute(&pool)
        .await
        .expect("failed to seed country settings");
        let year = reference_date().year_number();
        holidays::ensure_holidays(&pool, year)
            .await
            .expect("failed to seed holidays");
        holidays::ensure_holidays(&pool, year + 1)
            .await
            .expect("failed to seed holidays+1");

        // Intentionally skip seed_admin so the DB has no users.

        let broadcaster = zerf::services::notifications::broadcaster();
        let db = zerf::repository::Db::new(pool.clone(), broadcaster.clone());
        let state = AppState {
            pool: pool.clone(),
            db,
            cfg: Arc::new(cfg),
            notifications: broadcaster,
            email_circuit_breaker: Arc::new(zerf::email::CircuitBreaker::new()),
        };

        let app = build_app(state.clone());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("failed to bind test listener");
        let addr = listener.local_addr().unwrap();
        let server_url = format!("http://{}", addr);

        tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await
            .ok();
        });

        let client = reqwest::Client::new();
        for _ in 0..50 {
            if client
                .get(format!("{}/healthz", server_url))
                .send()
                .await
                .is_ok()
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }

        // Return a dummy password for the unseeded app (the caller will set the real
        // password via the setup endpoint).
        let dummy_password = String::new();
        (
            Self {
                base_url: server_url,
                admin_password: dummy_password.clone(),
                state,
                admin_database_url,
                database_name,
            },
            dummy_password,
        )
    }

    async fn spawn_inner(public_url: Option<String>, trust_proxy: bool) -> Self {
        let (admin_database_url, database_url_base) = postgres_endpoint();

        let database_name = create_isolated_database(&admin_database_url)
            .await
            .expect("failed to create isolated test database");
        let database_url = format!("{}/{}", database_url_base, database_name);

        let cfg = Config {
            database_url: database_url.clone(),
            session_secret: "integration-test-secret-do-not-use-in-prod-32-characters".into(),
            app_version: "test".into(),
            git_commit: "test".into(),
            bind: "127.0.0.1:0".into(),
            static_dir: "static".into(),
            public_url,
            allowed_origins: vec![],
            secure_cookies: false,
            enforce_origin: false,
            enforce_csrf: false,
            trust_proxy,
        };

        let pool = init_test_database(&cfg.database_url)
            .await
            .expect("failed to init test database");
        categories::ensure_initial(&pool)
            .await
            .expect("failed to seed categories");
        // Seed country/region so that ensure_holidays can fetch from the API.
        // A fresh database has no app_settings rows for country or region.
        sqlx::query(
            "INSERT INTO app_settings(key, value) \
             VALUES ('country', 'DE'), ('region', 'DE-BW') \
             ON CONFLICT (key) DO NOTHING",
        )
        .execute(&pool)
        .await
        .expect("failed to seed country settings");
        let year = reference_date().year_number();
        holidays::ensure_holidays(&pool, year)
            .await
            .expect("failed to seed holidays");
        holidays::ensure_holidays(&pool, year + 1)
            .await
            .expect("failed to seed holidays+1");

        let admin_password = seed_admin(&pool, "admin@example.com")
            .await
            .expect("failed to seed admin")
            .expect("admin should have been created");

        let broadcaster = zerf::services::notifications::broadcaster();
        let db = zerf::repository::Db::new(pool.clone(), broadcaster.clone());
        let state = AppState {
            pool: pool.clone(),
            db,
            cfg: Arc::new(cfg),
            notifications: broadcaster,
            email_circuit_breaker: Arc::new(zerf::email::CircuitBreaker::new()),
        };

        let app = build_app(state.clone());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("failed to bind test listener");
        let addr = listener.local_addr().unwrap();
        let server_url = format!("http://{}", addr);

        tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await
            .ok();
        });

        // Wait for the server to be ready.
        let client = reqwest::Client::new();
        for _ in 0..50 {
            if client
                .get(format!("{}/healthz", server_url))
                .send()
                .await
                .is_ok()
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }

        Self {
            base_url: server_url,
            admin_password,
            state,
            admin_database_url,
            database_name,
        }
    }

    /// Create a new [`TestClient`] with its own cookie jar (= fresh session).
    pub fn client(&self) -> TestClient {
        TestClient::new(&self.base_url)
    }

    /// Remove this test's database now. Dropping the app does the same, so
    /// calling this is optional; it only makes the point explicit in a test.
    pub async fn cleanup(self) {
        drop(self);
    }
}

impl Drop for TestApp {
    /// Drop the test's database. All tests of a run share one Postgres
    /// container (see `containers.rs`), and every test migrates its own
    /// database inside it; without this the databases of a whole run would pile
    /// up in the container's memory-backed data directory.
    ///
    /// Runs on a thread of its own: the test's runtime may be single-threaded
    /// or already shutting down. `WITH (FORCE)` closes the app's own
    /// connections first. Best effort: a failure only leaves a database behind,
    /// and the container is removed with all of them when the run ends.
    fn drop(&mut self) {
        let admin_database_url = self.admin_database_url.clone();
        let database_name = self.database_name.clone();
        let _ = std::thread::spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(async {
                let Ok(pool) = sqlx::postgres::PgPoolOptions::new()
                    .max_connections(1)
                    .acquire_timeout(std::time::Duration::from_secs(10))
                    .connect(&admin_database_url)
                    .await
                else {
                    return;
                };
                let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
                    "DROP DATABASE IF EXISTS \"{database_name}\" WITH (FORCE)"
                )))
                .execute(&pool)
                .await;
            });
        })
        .join();
    }
}

/// Where the test database is created: the admin URL (a database on the server
/// the tests may create databases on) and the server URL without a database
/// name. `TEST_DATABASE_URL` points at an existing Postgres; otherwise the
/// run's shared container is used (started by the first test that asks).
fn postgres_endpoint() -> (String, String) {
    if let Ok(url) = std::env::var("TEST_DATABASE_URL") {
        let base = url
            .rsplit_once('/')
            .map(|(before, _)| before)
            .unwrap_or(&url)
            .to_string();
        (url, base)
    } else {
        let host_port = shared_postgres_port();
        let base = format!("postgres://postgres:postgres@127.0.0.1:{host_port}");
        (format!("{base}/postgres"), base)
    }
}
