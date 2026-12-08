//! Which notifications a user receives, and on which channel.
//!
//! Every notification kind that reports on day-to-day work belongs to one
//! user-facing *type*; each user can switch the in-app and the email channel
//! of a type on or off. Without a stored choice both channels are on.
//! Kinds outside every type — account and password mails, system error alerts
//! (which have their own admin opt-in) — are always delivered.

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::middleware::auth::User;
use crate::AppState;

/// Who a type is offered to: it only makes sense for people who can receive it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Audience {
    /// Anyone tracking their own time: decisions on and reminders about it.
    TimeTracker,
    /// Team leads and admins: requests and reminders about their team.
    Approver,
    Admin,
}

struct NotificationType {
    key: &'static str,
    audience: Audience,
    kinds: &'static [&'static str],
}

/// Display order of the settings table.
const NOTIFICATION_TYPES: &[NotificationType] = &[
    NotificationType {
        key: "my_absences",
        audience: Audience::TimeTracker,
        kinds: &[
            "absence_approved",
            "absence_rejected",
            "absence_revoked",
            "absence_cancellation_approved",
            "absence_cancellation_rejected",
        ],
    },
    NotificationType {
        key: "my_weeks",
        audience: Audience::TimeTracker,
        kinds: &["timesheet_approved", "timesheet_rejected"],
    },
    NotificationType {
        key: "my_reopen_requests",
        audience: Audience::TimeTracker,
        kinds: &["reopen_approved", "reopen_rejected", "reopen_auto_approved"],
    },
    NotificationType {
        key: "submission_reminders",
        audience: Audience::TimeTracker,
        kinds: &[
            "submission_reminder",
            "month_end_submission_reminder",
            "month_weeks_reminder",
        ],
    },
    NotificationType {
        key: "team_absence_requests",
        audience: Audience::Approver,
        kinds: &[
            "absence_requested",
            "absence_updated",
            "absence_cancelled",
            "absence_cancellation_requested",
        ],
    },
    NotificationType {
        key: "team_auto_approved_absences",
        audience: Audience::Approver,
        kinds: &["absence_auto_approved_notice"],
    },
    NotificationType {
        key: "team_submitted_weeks",
        audience: Audience::Approver,
        kinds: &["timesheet_submitted"],
    },
    NotificationType {
        key: "team_reopen_requests",
        audience: Audience::Approver,
        kinds: &[
            "reopen_request_created",
            "reopen_auto_approved_notice",
            "reopen_approved_by_admin",
            "reopen_rejected_by_admin",
        ],
    },
    NotificationType {
        key: "approval_reminders",
        audience: Audience::Approver,
        kinds: &["approval_reminder", "month_end_approval_reminder"],
    },
    NotificationType {
        key: "payroll_report_blocked",
        audience: Audience::Admin,
        kinds: &["payroll_report_blocked"],
    },
];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NotificationPreference {
    #[serde(rename = "type")]
    pub notification_type: String,
    pub in_app: bool,
    pub email: bool,
}

fn type_for_kind(kind: &str) -> Option<&'static str> {
    NOTIFICATION_TYPES
        .iter()
        .find(|t| t.kinds.contains(&kind))
        .map(|t| t.key)
}

fn is_offered_to(audience: Audience, user: &User) -> bool {
    match audience {
        Audience::TimeTracker => user.tracks_time,
        Audience::Approver => user.is_lead(),
        Audience::Admin => user.is_admin(),
    }
}

/// The types a user can choose for, in display order, with their channels.
pub async fn list(state: &AppState, user: &User) -> AppResult<Vec<NotificationPreference>> {
    let stored = state.db.notifications.list_preferences(user.id).await?;
    Ok(NOTIFICATION_TYPES
        .iter()
        .filter(|t| is_offered_to(t.audience, user))
        .map(|t| {
            let (in_app, email) = stored
                .iter()
                .find(|(key, _, _)| key == t.key)
                .map(|(_, in_app, email)| (*in_app, *email))
                .unwrap_or((true, true));
            NotificationPreference {
                notification_type: t.key.to_string(),
                in_app,
                email,
            }
        })
        .collect())
}

/// Store the user's choices. Types the user is not offered are refused, so
/// nobody can silence something on behalf of a role they do not hold.
pub async fn update(
    state: &AppState,
    user: &User,
    preferences: &[NotificationPreference],
) -> AppResult<Vec<NotificationPreference>> {
    for preference in preferences {
        let offered = NOTIFICATION_TYPES
            .iter()
            .any(|t| t.key == preference.notification_type && is_offered_to(t.audience, user));
        if !offered {
            return Err(AppError::BadRequest("Unknown notification type.".into()));
        }
    }
    for preference in preferences {
        state
            .db
            .notifications
            .save_preference(
                user.id,
                &preference.notification_type,
                preference.in_app,
                preference.email,
            )
            .await?;
    }
    list(state, user).await
}

/// The channels a user wants for a notification kind as `(in_app, email)`.
/// Both are on for kinds outside every type, without a stored choice, and if
/// the choice cannot be read — a lost notification is worse than an unwanted one.
pub async fn channels_for(state: &AppState, user_id: i64, kind: &str) -> (bool, bool) {
    let Some(notification_type) = type_for_kind(kind) else {
        return (true, true);
    };
    match state
        .db
        .notifications
        .find_preference(user_id, notification_type)
        .await
    {
        Ok(choice) => choice.unwrap_or((true, true)),
        Err(error) => {
            tracing::warn!(
                target: "zerf::notifications",
                "could not read notification preferences of user {user_id}: {error}"
            );
            (true, true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_notification_event_has_a_type() {
        for kind in crate::i18n::notification_events() {
            assert!(type_for_kind(kind).is_some(), "{kind} has no type");
        }
    }

    #[test]
    fn transactional_mail_is_not_configurable() {
        for kind in [
            "password_reset",
            "admin_password_reset",
            "account_created",
            "system_error",
        ] {
            assert_eq!(type_for_kind(kind), None);
        }
    }
}
