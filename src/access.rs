use serde::Serialize;
use uuid::Uuid;

use crate::app::AppState;
use crate::auth::User;
use crate::error::AppResult;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Viewer,
    Editor,
    Owner,
}

impl Role {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "viewer" => Some(Self::Viewer),
            "editor" => Some(Self::Editor),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Access {
    pub role: Role,
    /// An admin reached the item only through the admin role, which the audit log records.
    pub admin_override: bool,
}

/// The highest grant `user_id` holds on the item or any folder above it.
pub async fn granted_role(app: &AppState, user_id: Uuid, item_id: Uuid) -> AppResult<Option<Role>> {
    let roles: Vec<String> = sqlx::query_scalar(
        "WITH RECURSIVE a AS (SELECT id, parent_id FROM items WHERE id = $1 \
         UNION ALL SELECT i.id, i.parent_id FROM items i JOIN a ON i.id = a.parent_id) \
         SELECT g.role FROM grants g JOIN a ON a.id = g.item_id WHERE g.user_id = $2",
    )
    .bind(item_id)
    .bind(user_id)
    .fetch_all(&app.db)
    .await?;
    Ok(roles.iter().filter_map(|r| Role::parse(r)).max())
}

pub fn effective(user: &User, owner_id: Uuid, granted: Option<Role>) -> Option<Access> {
    if user.id == owner_id {
        // A user moved to Read-only keeps their files but can no longer change them.
        let role = if user.has_drive() {
            Role::Owner
        } else {
            Role::Viewer
        };
        return Some(Access {
            role,
            admin_override: false,
        });
    }
    if user.is_admin() {
        return Some(Access {
            role: Role::Owner,
            admin_override: granted.is_none(),
        });
    }
    let role = granted?;
    // Read-only accounts can be granted editor, but only ever act as viewers.
    let role = if user.has_drive() { role } else { Role::Viewer };
    Some(Access {
        role,
        admin_override: false,
    })
}

pub async fn access(
    app: &AppState,
    user: &User,
    item_id: Uuid,
    owner_id: Uuid,
) -> AppResult<Option<Access>> {
    if user.id == owner_id {
        return Ok(effective(user, owner_id, None));
    }
    let granted = granted_role(app, user.id, item_id).await?;
    let mut found = effective(user, owner_id, granted);
    // Nobody can change files in a Read-only user's drive, the same rule the folder listing shows.
    if let Some(a) = found.as_mut().filter(|a| a.role > Role::Viewer) {
        let owner_role: String = sqlx::query_scalar("SELECT role FROM users WHERE id = $1")
            .bind(owner_id)
            .fetch_one(&app.db)
            .await?;
        if owner_role == "readonly" {
            a.role = Role::Viewer;
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(role: &str) -> User {
        User {
            id: Uuid::new_v4(),
            username: "u".into(),
            display_name: "U".into(),
            role: role.into(),
            disabled: false,
            must_change_password: false,
        }
    }

    #[test]
    fn roles() {
        let owner = Uuid::new_v4();
        let u = user("user");
        assert!(effective(&u, owner, None).is_none());
        assert_eq!(
            effective(&u, owner, Some(Role::Editor)).unwrap().role,
            Role::Editor
        );
        assert_eq!(effective(&u, u.id, None).unwrap().role, Role::Owner);

        let ro = user("readonly");
        assert_eq!(
            effective(&ro, owner, Some(Role::Editor)).unwrap().role,
            Role::Viewer
        );
        assert_eq!(effective(&ro, ro.id, None).unwrap().role, Role::Viewer);

        let admin = user("admin");
        let a = effective(&admin, owner, None).unwrap();
        assert!(a.role == Role::Owner && a.admin_override);
        assert!(
            !effective(&admin, owner, Some(Role::Viewer))
                .unwrap()
                .admin_override
        );
        assert!(Role::Viewer < Role::Editor && Role::Editor < Role::Owner);
    }
}
