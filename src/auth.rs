//! Users, bearer tokens and the optional `admin create` command.

use std::str::FromStr;

use argon2::Argon2;
use argon2::password_hash::phc::{PasswordHash, SaltString};
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use utoipa::ToSchema;

use crate::error::AppError;
use crate::state::AppState;

/// Account role. `admin` bypasses album access rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum UserRole {
    Admin,
    User,
}

impl UserRole {
    pub fn is_admin(self) -> bool {
        matches!(self, Self::Admin)
    }
}

/// A stored account. The password hash never leaves this module.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct User {
    pub id: i64,
    pub login: String,
    pub nickname: String,
    pub role: UserRole,
    pub created_at: DateTime<Utc>,
}

/// Public account data returned by the auth endpoints.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(rename_all = "camelCase")]
pub struct UserItem {
    pub id: i64,
    pub login: String,
    pub nickname: String,
    pub is_admin: bool,
}

impl From<User> for UserItem {
    fn from(user: User) -> Self {
        Self {
            id: user.id,
            login: user.login,
            nickname: user.nickname,
            is_admin: user.role.is_admin(),
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SignupRequest {
    pub nickname: String,
    pub login: String,
    pub password: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LoginRequest {
    pub login: String,
    pub password: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(rename_all = "camelCase")]
pub struct AuthResponse {
    pub token: String,
    pub is_admin: bool,
    pub nickname: String,
}

/// The caller's identity. Constructed from `Authorization: Bearer ...`.
///
/// A missing header means an anonymous guest. A present but invalid or expired
/// token is rejected with `403`, so a stale client does not silently lose
/// access to its own data.
#[derive(Debug, Clone)]
pub struct Viewer {
    pub user: Option<User>,
    /// The bearer token that authenticated this request, if any.
    pub token: Option<String>,
    /// Local IPC owner: trusted OS user, admin rights without a database row.
    pub local_owner: bool,
}

impl Viewer {
    pub fn guest() -> Self {
        Self {
            user: None,
            token: None,
            local_owner: false,
        }
    }

    /// Local named-pipe/socket peer running as the same OS user.
    pub fn local_owner() -> Self {
        Self {
            user: Some(User {
                id: 0,
                login: "local".to_string(),
                nickname: "Local".to_string(),
                role: UserRole::Admin,
                created_at: Utc::now(),
            }),
            token: None,
            local_owner: true,
        }
    }

    pub fn require_user(&self) -> Result<&User, AppError> {
        self.user
            .as_ref()
            .ok_or_else(|| AppError::Forbidden("authentication required".into()))
    }

    pub fn require_admin(&self) -> Result<&User, AppError> {
        match &self.user {
            Some(user) if user.role.is_admin() => Ok(user),
            Some(_) => Err(AppError::Forbidden("administrator rights required".into())),
            None => Err(AppError::Forbidden("administrator rights required".into())),
        }
    }

    pub fn user_id(&self) -> Option<i64> {
        if self.local_owner {
            None
        } else {
            self.user.as_ref().map(|user| user.id)
        }
    }

    pub fn is_admin(&self) -> bool {
        self.user.as_ref().is_some_and(|user| user.role.is_admin())
    }

    pub fn is_authenticated(&self) -> bool {
        self.user.is_some()
    }
}

impl FromRequestParts<AppState> for Viewer {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let Some(header) = parts.headers.get(AUTHORIZATION) else {
            return Ok(Self::guest());
        };
        let header = header
            .to_str()
            .map_err(|_| AppError::Unauthorized("invalid Authorization header".into()))?;
        let token = header
            .strip_prefix("Bearer ")
            .or_else(|| header.strip_prefix("bearer "))
            .ok_or_else(|| AppError::Unauthorized("expected a Bearer token".into()))?;

        match user_for_token(&state.db, token).await? {
            Some(user) => Ok(Self {
                user: Some(user),
                token: Some(token.to_string()),
                local_owner: false,
            }),
            None => Err(AppError::Unauthorized(
                "invalid or expired token".to_string(),
            )),
        }
    }
}

pub fn hash_password(password: &str) -> Result<String, AppError> {
    let salt = SaltString::generate();
    let salt_text: &str = salt.as_ref();
    Argon2::default()
        .hash_password_with_salt(password.as_bytes(), salt_text.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|err| AppError::Internal(format!("cannot hash the password: {err}")))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(hash) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &hash)
        .is_ok()
}

fn random_token() -> Result<String, AppError> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|err| AppError::Internal(format!("cannot generate a token: {err}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn token_hash(token: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(token.as_bytes()))
}

pub async fn create_user(
    pool: &SqlitePool,
    login: &str,
    nickname: &str,
    password: &str,
    role: UserRole,
) -> Result<User, AppError> {
    let hash = hash_password(password)?;
    let user = sqlx::query_as::<_, User>(
        "INSERT INTO users (login, nickname, password_hash, role) VALUES (?1, ?2, ?3, ?4) \
         RETURNING id, login, nickname, role, created_at",
    )
    .bind(login.trim())
    .bind(nickname.trim())
    .bind(hash)
    .bind(role)
    .fetch_one(pool)
    .await
    .map_err(|err| match err {
        sqlx::Error::Database(database) if database.is_unique_violation() => {
            AppError::BadRequest(format!("login `{login}` is already taken"))
        }
        other => AppError::Database(other),
    })?;

    // Every user starts with the two personal tags the client expects.
    for name in ["favorite", "watch_later"] {
        let _ = sqlx::query(
            "INSERT OR IGNORE INTO tags (name, category, state, owner_id) \
             VALUES (?1, 'personal', 'personal', ?2)",
        )
        .bind(name)
        .bind(user.id)
        .execute(pool)
        .await;
    }

    Ok(user)
}

pub async fn find_user(pool: &SqlitePool, login: &str) -> Result<Option<User>, AppError> {
    Ok(sqlx::query_as::<_, User>(
        "SELECT id, login, nickname, role, created_at FROM users WHERE login = ?1",
    )
    .bind(login.trim())
    .fetch_optional(pool)
    .await?)
}

async fn password_hash(pool: &SqlitePool, user_id: i64) -> Result<String, AppError> {
    sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?1")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .map_err(AppError::from)
}

/// Authenticates a login/password pair and returns the user when they match.
pub async fn authenticate(
    pool: &SqlitePool,
    login: &str,
    password: &str,
) -> Result<Option<User>, AppError> {
    let Some(user) = find_user(pool, login).await? else {
        return Ok(None);
    };
    let hash = password_hash(pool, user.id).await?;
    Ok(verify_password(password, &hash).then_some(user))
}

pub async fn issue_token(pool: &SqlitePool, user_id: i64, days: u32) -> Result<String, AppError> {
    let token = random_token()?;
    let expires_at = Utc::now() + Duration::days(i64::from(days.max(1)));
    sqlx::query("INSERT INTO auth_tokens (user_id, token_hash, expires_at) VALUES (?1, ?2, ?3)")
        .bind(user_id)
        .bind(token_hash(&token))
        .bind(expires_at)
        .execute(pool)
        .await?;
    Ok(token)
}

pub async fn revoke_token(pool: &SqlitePool, token: &str) -> Result<(), AppError> {
    sqlx::query("DELETE FROM auth_tokens WHERE token_hash = ?1")
        .bind(token_hash(token))
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn user_for_token(pool: &SqlitePool, token: &str) -> Result<Option<User>, AppError> {
    let now = Utc::now();
    let user = sqlx::query_as::<_, User>(
        "SELECT users.id, users.login, users.nickname, users.role, users.created_at \
         FROM auth_tokens JOIN users ON users.id = auth_tokens.user_id \
         WHERE auth_tokens.token_hash = ?1 AND auth_tokens.expires_at > ?2",
    )
    .bind(token_hash(token))
    .bind(now)
    .fetch_optional(pool)
    .await?;
    Ok(user)
}

/// Creates the configured administrator when no administrator exists yet.
pub async fn bootstrap_admin(
    pool: &SqlitePool,
    config: &crate::config::AuthConfig,
) -> Result<(), AppError> {
    let admins: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'admin'")
        .fetch_one(pool)
        .await?;
    if admins > 0 {
        return Ok(());
    }

    let Some(admin) = &config.bootstrap_admin else {
        return Ok(());
    };

    if let Some(existing) = find_user(pool, &admin.login).await? {
        sqlx::query("UPDATE users SET role = 'admin' WHERE id = ?1")
            .bind(existing.id)
            .execute(pool)
            .await?;
        return Ok(());
    }

    create_user(
        pool,
        &admin.login,
        &admin.nickname,
        &admin.password,
        UserRole::Admin,
    )
    .await?;
    Ok(())
}

fn arg_value(args: &[String], index: &mut usize, name: &str) -> Result<String, AppError> {
    let value = args
        .get(*index)
        .ok_or_else(|| AppError::BadRequest(format!("missing value for `{name}`")))?;
    *index += 1;
    Ok(value.clone())
}

/// `wepics-server admin create --login <login> --password <password> [--nickname <name>]`.
pub async fn admin_create_command(state: &AppState, args: &[String]) -> Result<(), AppError> {
    let mut login = None;
    let mut password = None;
    let mut nickname = None;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        index += 1;
        match arg.as_str() {
            "--login" => login = Some(arg_value(args, &mut index, "--login")?),
            "--password" => password = Some(arg_value(args, &mut index, "--password")?),
            "--nickname" => nickname = Some(arg_value(args, &mut index, "--nickname")?),
            "--path-config"
            | "--path-data"
            | "--path-media"
            | "--path-cache"
            | "--path-site"
            | "--path-public"
            | "--path-site-override"
            | "--path-certificate"
            | "--path-logs"
            | "--path-runtime"
            | "--path-database"
            | "--path-database-url" => {
                // Consumed by the config loader; the admin command ignores it.
                index += 1;
            }
            "--help" | "-h" => {
                print!("{ADMIN_CREATE_USAGE}");
                return Ok(());
            }
            other => {
                return Err(AppError::BadRequest(format!(
                    "unknown admin option `{other}`"
                )));
            }
        }
    }

    let login = login.ok_or_else(|| AppError::BadRequest("--login is required".into()))?;
    let password = password.ok_or_else(|| AppError::BadRequest("--password is required".into()))?;
    let nickname = nickname.unwrap_or_else(|| login.clone());

    if find_user(&state.db, &login).await?.is_some() {
        return Err(AppError::BadRequest(format!(
            "login `{login}` is already taken"
        )));
    }

    create_user(&state.db, &login, &nickname, &password, UserRole::Admin).await?;
    println!("administrator `{login}` created");
    Ok(())
}

/// Parses `admin ...` and its alias `cli admin ...` from `std::env::args()`.
/// Returns the arguments after `admin`.
pub fn admin_subcommand() -> Option<Vec<String>> {
    let mut args = std::env::args().skip(1);
    let first = args.next()?;
    let command = if first == "cli" { args.next()? } else { first };
    if command == "admin" {
        Some(args.collect())
    } else {
        None
    }
}

pub const ADMIN_USAGE: &str = "\
Usage: wepics-server admin <COMMAND>

Commands:
  create    Create an administrator account

Options:
  -h, --help    Show this help without starting the server
";

pub const ADMIN_CREATE_USAGE: &str = "\
Usage: wepics-server admin create --login <login> --password <password> [--nickname <name>]

Options:
  --login <LOGIN>        Administrator login
  --password <PASSWORD>  Administrator password (at least 8 characters)
  --nickname <NAME>      Display name (defaults to the login)
  --path-config <PATH>   Config file location
  --path-data <PATH>     Data root
  -h, --help             Show this help
";

/// Returns help text for `admin`, `admin -h` and `admin create -h`.
/// Unknown admin commands are handled by the caller and never start the server.
pub fn admin_help(args: &[String]) -> Option<&'static str> {
    match args {
        [] => Some(ADMIN_USAGE),
        [flag] if flag == "-h" || flag == "--help" => Some(ADMIN_USAGE),
        [command, flag] if command == "create" && (flag == "-h" || flag == "--help") => {
            Some(ADMIN_CREATE_USAGE)
        }
        _ => None,
    }
}

/// Formats a parsed user role for logs and tests.
impl std::fmt::Display for UserRole {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Admin => "admin",
            Self::User => "user",
        })
    }
}

impl FromStr for UserRole {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "admin" => Ok(Self::Admin),
            "user" => Ok(Self::User),
            other => Err(format!("unknown role `{other}`")),
        }
    }
}
