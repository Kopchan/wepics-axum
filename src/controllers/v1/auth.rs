//! `POST /api/v1/auth/*` handlers.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::auth::{
    AuthResponse, LoginRequest, SignupRequest, UserRole, Viewer, authenticate, create_user,
    find_user, issue_token, revoke_token,
};
use crate::error::{AppError, ValidationErrors};
use crate::state::AppState;

/// `POST /api/v1/auth/signup`.
#[utoipa::path(post, path = "/api/v1/auth/signup", tag = "Auth",
    request_body = SignupRequest,
    responses(
        (status = 200, description = "Account created", body = AuthResponse),
        (status = 422, description = "Field validation errors"),
        (status = 403, description = "Registration disabled", body = String, content_type = "text/plain"),
    ))]
pub async fn signup(
    State(state): State<AppState>,
    Json(request): Json<SignupRequest>,
) -> Result<Json<AuthResponse>, AppError> {
    if !state.config.auth.allow_signup {
        return Err(AppError::Forbidden("registration is disabled".into()));
    }

    let login = request.login.trim();
    let nickname = request.nickname.trim();
    let mut errors = ValidationErrors::new();

    if login.len() < 3 || login.len() > 64 {
        errors
            .entry("login".into())
            .or_default()
            .push("login must be between 3 and 64 characters".into());
    } else if !login
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || "_-.".contains(character))
    {
        errors
            .entry("login".into())
            .or_default()
            .push("login may contain letters, digits, `_`, `-` and `.`".into());
    } else if find_user(&state.db, login).await?.is_some() {
        errors
            .entry("login".into())
            .or_default()
            .push("login is already taken".into());
    }

    if nickname.is_empty() || nickname.len() > 64 {
        errors
            .entry("nickname".into())
            .or_default()
            .push("nickname must be between 1 and 64 characters".into());
    }
    if request.password.chars().count() < 8 {
        errors
            .entry("password".into())
            .or_default()
            .push("password must be at least 8 characters".into());
    }

    if !errors.is_empty() {
        return Err(AppError::Validation(errors));
    }

    let user = create_user(
        &state.db,
        login,
        nickname,
        &request.password,
        UserRole::User,
    )
    .await
    .map_err(|err| match err {
        AppError::BadRequest(_) => AppError::field("login", "login is already taken"),
        other => other,
    })?;
    let token = issue_token(&state.db, user.id, state.config.auth.token_days).await?;

    Ok(Json(AuthResponse {
        token,
        is_admin: user.role.is_admin(),
        nickname: user.nickname,
    }))
}

/// `POST /api/v1/auth/login`.
#[utoipa::path(post, path = "/api/v1/auth/login", tag = "Auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Logged in", body = AuthResponse),
        (status = 401, description = "Invalid login or password", body = String, content_type = "text/plain"),
    ))]
pub async fn login(
    State(state): State<AppState>,
    Json(request): Json<LoginRequest>,
) -> Result<Json<AuthResponse>, AppError> {
    let key = request.login.trim().to_ascii_lowercase();
    if !state.login_allowed(&key) {
        return Err(AppError::TooManyRequests(
            "too many failed login attempts, try again later".into(),
        ));
    }

    let Some(user) = authenticate(&state.db, &request.login, &request.password).await? else {
        state.login_failed(&key);
        return Err(AppError::Unauthorized("invalid login or password".into()));
    };
    state.login_succeeded(&key);
    let token = issue_token(&state.db, user.id, state.config.auth.token_days).await?;
    Ok(Json(AuthResponse {
        token,
        is_admin: user.role.is_admin(),
        nickname: user.nickname,
    }))
}

/// `POST /api/v1/auth/logout`.
#[utoipa::path(post, path = "/api/v1/auth/logout", tag = "Auth",
    responses((status = 204, description = "Token revoked")))]
pub async fn logout(State(state): State<AppState>, viewer: Viewer) -> Result<StatusCode, AppError> {
    if let Some(token) = viewer.token {
        revoke_token(&state.db, &token).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}
