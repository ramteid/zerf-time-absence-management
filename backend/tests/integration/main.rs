//! Zerf integration tests.
//!
//! Tests are organized by domain area. Each module focuses on a specific
//! feature or API surface. The `full_suite` module contains an end-to-end
//! sequential test that exercises the full happy path in a single container.
//!
//! # Requirements
//!
//! By default, a Docker daemon must be available: the run starts one
//! Postgres container (not one per test) and removes it when it ends.
//!
//! If Docker is not available, start a local PostgreSQL instance manually and
//! set `TEST_DATABASE_URL` to a local Postgres admin database URL (for example,
//! `postgres://postgres:postgres@127.0.0.1:5432/postgres`). The test harness
//! then skips containers, creates an isolated database on that Postgres
//! instance, and runs migrations there.
//!
//! ```sh
//! cargo test --test integration
//! ```

#[path = "../common/mod.rs"]
mod common;
mod helpers;

mod absences;
mod admin;
mod app_logs;
mod approval_reminders;
mod archiving;
mod audit;
mod auth;
mod carryover;
mod categories;
mod email_queue;
mod error_notifications;
mod flextime_adjustments;
mod full_suite;
mod holidays;
mod medical_certificate;
mod notifications;
mod payroll_report;
mod reopen;
mod reports;
mod repository_paths;
mod start_date;
mod submission_reminders;
mod team_settings;
mod team_users;
mod time_entries;
mod tracks_time;
mod users;
mod work_stretch;
