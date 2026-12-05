//! Shared test infrastructure for Zerf integration tests.
//!
//! Provides [`TestApp`] which creates an isolated database in one Postgres
//! container shared by the whole test run, runs migrations, seeds initial data,
//! and starts the Axum server on a random port. If `TEST_DATABASE_URL` is set,
//! the harness skips the container and provisions isolated databases on that
//! existing, manually started Postgres instance instead. Each test gets its own
//! database, which is dropped when the test ends.

pub mod app;
pub mod client;
pub mod containers;
pub mod helpers;

pub use app::TestApp;
pub use client::TestClient;
