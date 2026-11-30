//! Business logic for authentication. No HTTP here: takes plain values,
//! returns Result, so it can be tested without a server.
//!
//! Security events are logged with `target: "security"`, so they can be
//! filtered out of the rest (`RUST_LOG=warn,security=info`). The client IP
//! is added by the `request{ip=...}` span (client_ip.rs). Rules:
//! - log the user id, NEVER the password, the session token, or the email
//!   typed at login (people sometimes type their password in the email
//!   field: logging it would write a password in clear in the logs);
//! - failures at `warn`, normal events (login, logout, sign-up) at `info`.

use chrono::{Duration, Utc};
use sea_orm::{
    ActiveModelTrait,
    ColumnTrait,
    ConnectionTrait,
    DatabaseConnection,
    DbErr,
    EntityTrait,
    NotSet,
    QueryFilter,
    Set,
    SqlErr,
    TransactionTrait,
    entity::prelude::DateTimeWithTimeZone,
    sea_query::{Expr, ExprTrait}, // Expr: SQL expressions in update_many; ExprTrait: gives .add(1)
};
use secrecy::ExposeSecret;
use uuid::Uuid;

use crate::{
    auth::{
        dto::{LoginRequest, RegisterRequest},
        normalize_email, token,
    },
    entities::{companies, memberships, sessions, users},
    errors::AppError,
};

/// How long a session stays valid after login (one working day).
pub const SESSION_DURATION_HOURS: i64 = 12;

/// A session with no request for this long is rejected (STA-4).
pub const IDLE_TIMEOUT_MINUTES: i64 = 30;

/// `last_seen_at` is only rewritten when older than this, so a page that
/// fires ten API calls costs one DB write, not ten.
pub const LAST_SEEN_REFRESH_MINUTES: i64 = 1;

/// Consecutive wrong passwords before the account is locked (cahier des charges, US-02).
pub const MAX_FAILED_LOGINS: i32 = 5;

/// How long a locked account stays locked.
pub const LOCKOUT_MINUTES: i64 = 15;

/// What a successful login gives back to the handler.
pub struct NewSession {
    pub token: String,
    pub expires_at: DateTimeWithTimeZone,
}

/// The company the caller is currently working in, with their role in it.
pub struct ActiveCompany {
    pub id: Uuid,
    pub role: String,
}

/// The authenticated caller, given to every protected handler.
pub struct AuthUser {
    pub user_id: Uuid,
    pub session_id: Uuid,
    pub company: Option<ActiveCompany>,
}

impl AuthUser {
    /// Returns the caller's active company if it is the one requested.
    /// Fails with NotFound otherwise, so outsiders can't tell it exists.
    pub fn company(&self, id: Uuid) -> Result<&ActiveCompany, AppError> {
        match self.company.as_ref() {
            Some(c) if c.id == id => Ok(c),
            _ => Err(AppError::NotFound),
        }
    }

    pub fn owned_company(&self, id: Uuid) -> Result<&ActiveCompany, AppError> {
        let company = self.company(id)?;
        if company.role != "owner" {
            return Err(AppError::Forbidden("Only the owner can do this".into()));
        }

        Ok(company)
    }
}

/// Checks the credentials and opens a new session.
/// Unknown email and wrong password give the same error, in the same time,
/// so the response never reveals which accounts exist.
pub async fn login(db: &DatabaseConnection, input: LoginRequest) -> Result<NewSession, AppError> {
    // Longer than any password we accept at sign-up: it can't be right.
    // Refused BEFORE hashing, so a 2 MB "password" can't keep Argon2 busy.
    // The answer doesn't depend on the account, so being fast here reveals nothing.
    if input.password.expose_secret().chars().count() > MAX_PASSWORD_CHARS {
        tracing::warn!(target: "security", reason = "password_too_long", "login failed");
        return Err(AppError::InvalidCredentials);
    }

    let email = normalize_email(&input.email);
    let user = users::Entity::find().filter(users::Column::Email.eq(email)).one(db).await?;

    // ── Expensive part: runs for EVERY attempt (timing protection) ──
    let password_hash = match &user {
        Some(u) => u.password_hash.clone(),
        None => super::password::DUMMY_HASH.clone(),
    };

    let password = input.password;
    let verification = tokio::task::spawn_blocking(move || {
        super::password::verify_password(password.expose_secret(), &password_hash)
    })
    .await;

    let password_ok = match verification {
        Ok(Ok(ok)) => ok,
        Ok(Err(err)) => return Err(AppError::Internal(format!("corrupt password hash: {err}"))),
        Err(err) => return Err(AppError::Internal(format!("password check task failed: {err}"))),
    };

    // ── Decisions: only now that the slow hash has run ──
    // Every refusal before the password is confirmed returns the SAME error,
    // so an attacker can't tell "unknown", "locked" and "wrong password" apart.
    let now = Utc::now();

    // 1. Unknown email
    let user = match user {
        Some(u) => u,
        None => {
            // No user id to log, and NOT the email (see the module doc)
            tracing::warn!(target: "security", reason = "unknown_email", "login failed");
            return Err(AppError::InvalidCredentials);
        }
    };

    // 2. Locked: refused even with the right password, and NOT counted
    //    (counting would let an attacker extend the lock forever).
    let locked = user.locked_until.is_some_and(|until| until.with_timezone(&Utc) > now);
    if locked {
        tracing::warn!(target: "security", user_id = %user.id, reason = "locked", "login failed");
        return Err(AppError::InvalidCredentials);
    }

    // 3. Wrong password: count it (locks at MAX_FAILED_LOGINS)
    if !password_ok {
        tracing::warn!(
            target: "security",
            user_id = %user.id,
            reason = "wrong_password",
            "login failed"
        );
        record_failed_login(db, user.id).await?;
        return Err(AppError::InvalidCredentials);
    }

    // Past this point the password is right, so specific messages are fine.
    if user.disabled_at.is_some() {
        tracing::warn!(target: "security", user_id = %user.id, reason = "disabled", "login failed");
        return Err(AppError::Forbidden("This account is disabled".into()));
    }

    // Every company the user still belongs to, with the company row next to it.
    // find_also_related = LEFT JOIN companies → Vec<(membership, Option<company>)>
    let memberships_with_company = memberships::Entity::find()
        .find_also_related(companies::Entity)
        .filter(memberships::Column::UserId.eq(user.id))
        .filter(memberships::Column::DeactivatedAt.is_null())
        .all(db)
        .await?;

    // Keep only companies that are neither suspended (US-09) nor closed.
    let usable_company_ids: Vec<Uuid> = memberships_with_company
        .iter()
        .filter_map(|(membership, company)| match company {
            Some(c) if c.suspended_at.is_none() && c.closed_at.is_none() => {
                Some(membership.company_id)
            }
            _ => None,
        })
        .collect();

    // Belongs to companies, but none of them is usable → can't log in.
    // (No membership at all, e.g. the super-admin, is still allowed.)
    if !memberships_with_company.is_empty() && usable_company_ids.is_empty() {
        tracing::warn!(
            target: "security",
            user_id = %user.id,
            reason = "company_unavailable",
            "login failed"
        );
        return Err(AppError::Forbidden("Your company's access is suspended or closed".into()));
    }

    // Exactly one usable company → open the session inside it straight away.
    let active_company_id: Option<Uuid> = match usable_company_ids.as_slice() {
        [only] => Some(*only),
        _ => None,
    };

    let txn = db.begin().await?;

    let session = create_session(&txn, user.id, active_company_id).await?;

    let user_id = user.id; // `user` is moved into the ActiveModel just below
    let mut user: users::ActiveModel = user.into();
    user.last_login_at = Set(Some(now.into()));
    user.failed_login_count = Set(0); // success resets the counter ("consecutive")
    user.locked_until = Set(None); // success also lifts an expired lock
    user.updated_at = Set(now.into());
    user.update(&txn).await?;

    txn.commit().await?;

    // Logged AFTER the commit: if the commit failed, there was no login.
    tracing::info!(target: "security", user_id = %user_id, "login succeeded");

    Ok(session)
}

/// Counts one wrong password for this user, and locks the account when
/// the count reaches `MAX_FAILED_LOGINS`.
///
/// The +1 is done by Postgres (`SET n = n + 1`), not in Rust: two parallel
/// wrong attempts can't both read 4 and both write 5.
async fn record_failed_login(db: &DatabaseConnection, user_id: Uuid) -> Result<(), AppError> {
    let now = Utc::now();

    // UPDATE users SET failed_login_count = failed_login_count + 1
    // WHERE id = $1 RETURNING *   -> gives us the count AFTER the update
    let updated = users::Entity::update_many()
        .col_expr(
            users::Column::FailedLoginCount,
            Expr::col(users::Column::FailedLoginCount).add(1),
        )
        .col_expr(users::Column::UpdatedAt, Expr::value(now))
        .filter(users::Column::Id.eq(user_id))
        .exec_with_returning(db)
        .await?;

    let Some(user) = updated.into_iter().next() else {
        return Ok(()); // user deleted in the meantime: nothing to lock
    };

    if user.failed_login_count >= MAX_FAILED_LOGINS {
        // Lock AND reset the count: when the lock expires the user gets
        // fresh tries, and an expired lock never needs cleaning up.
        users::Entity::update_many()
            .col_expr(
                users::Column::LockedUntil,
                Expr::value(now + Duration::minutes(LOCKOUT_MINUTES)),
            )
            .col_expr(users::Column::FailedLoginCount, Expr::value(0))
            .col_expr(users::Column::UpdatedAt, Expr::value(now))
            .filter(users::Column::Id.eq(user_id))
            .exec(db)
            .await?;

        tracing::warn!(
            target: "security",
            user_id = %user_id,
            lock_minutes = LOCKOUT_MINUTES,
            "account locked after too many failed logins"
        );
    }

    Ok(())
}

/// Minimum password length, in characters (NIST SP 800-63B: at least 8).
pub const MIN_PASSWORD_CHARS: usize = 10;

/// Maximum password length, in characters. OWASP: allow at least 64, so
/// passphrases and password managers fit, but set a ceiling so no one
/// can make the server hash megabytes. 128 is far above any real password.
pub const MAX_PASSWORD_CHARS: usize = 128;

/// Registers a new company with its owner, and logs the owner in (US-01).
/// All or nothing: if any insert fails, nothing is kept.
///
/// Fails with Validation (bad email, short password, invalid VAT number)
/// or Conflict (email or VAT number already in use).
pub async fn register(
    db: &DatabaseConnection,
    input: RegisterRequest,
) -> Result<NewSession, AppError> {
    // 1. Validate BEFORE any DB work (cheap checks first)
    let email = normalize_email(&input.email);
    // Minimal sanity check only: the real proof an address works is
    // email verification (users.email_verified_at), not a regex.
    if !email.contains('@') || email.len() > 254 {
        return Err(AppError::validation("Invalid email address").on("email"));
    }

    // chars().count(), not len(): len() counts BYTES, so "ééééé" would be 10
    let password_chars = input.password.expose_secret().chars().count();
    if !(MIN_PASSWORD_CHARS..=MAX_PASSWORD_CHARS).contains(&password_chars) {
        return Err(AppError::validation(format!(
            "The password must be between {MIN_PASSWORD_CHARS} and {MAX_PASSWORD_CHARS} characters"
        ))
        .on("password"));
    }

    // 2. Hash OUTSIDE the transaction: Argon2 is slow on purpose (~100ms),
    //    and we don't want a DB transaction (and its locks) held open meanwhile.
    //    spawn_blocking: CPU-heavy work must not block the async runtime.
    let password = input.password; // moves only this field out of `input`
    let password_hash = tokio::task::spawn_blocking(move || {
        super::password::hash_password(password.expose_secret())
    })
    .await
    .map_err(|err| AppError::Internal(format!("password hash task failed: {err}")))? // task panicked
    .map_err(|err| AppError::Internal(format!("password hashing failed: {err}")))?; // argon2 error

    // 3. All inserts in ONE transaction. Any `?` below returns early:
    //    `txn` is then dropped without commit -> automatic rollback.
    let txn = db.begin().await?;

    // Company first: memberships.company_id references it.
    // Validates + normalizes the VAT number, Conflict if already used.
    let company = crate::platform::companies::service::create(&txn, input.company).await?;

    // User second: memberships.user_id references it.
    let user = users::ActiveModel {
        id: Set(Uuid::now_v7()),
        email: Set(email),
        password_hash: Set(password_hash),
        first_name: Set(input.first_name.trim().to_owned()),
        last_name: Set(input.last_name.trim().to_owned()),
        // everything else: DB defaults (not verified, not locked, never logged in...)
        disabled_at: NotSet,
        email_verified_at: NotSet,
        must_change_password: NotSet,
        password_changed_at: NotSet,
        failed_login_count: NotSet,
        locked_until: NotSet,
        last_login_at: NotSet,
        created_at: NotSet,
        updated_at: NotSet,
    }
    .insert(&txn)
    .await
    .map_err(email_conflict)?;

    // Then the link between them: this user OWNS this company.
    memberships::ActiveModel {
        user_id: Set(user.id),
        company_id: Set(company.id),
        role: Set("owner".into()),
        deactivated_at: NotSet,
        added_by: Set(None), // nobody added the owner: they registered themselves
        created_at: NotSet,
    }
    .insert(&txn)
    .await?;

    // Log the owner in straight away, already inside their new company.
    let session = create_session(&txn, user.id, Some(company.id)).await?;

    txn.commit().await?;

    tracing::info!(
        target: "security",
        user_id = %user.id,
        company_id = %company.id,
        "account registered"
    );

    Ok(session)
}

/// Turns a duplicate email into a Conflict error (UNIQUE on users.email).
/// The DB constraint is the real guard: a SELECT-then-INSERT check would
/// let two simultaneous sign-ups with the same email both pass.
fn email_conflict(err: DbErr) -> AppError {
    match err.sql_err() {
        Some(SqlErr::UniqueConstraintViolation(_)) => {
            AppError::conflict("This email address is already in use").on("email")
        }
        _ => AppError::from(err),
    }
}

/// Opens a new session for this user: generates a random token, stores
/// only its SHA-256 hash, and returns the raw token for the cookie.
///
/// Shared by `login` and `register`. Generic over `ConnectionTrait` so the
/// caller decides whether it runs inside a transaction.
pub async fn create_session<C: ConnectionTrait>(
    db: &C,
    user_id: Uuid,
    active_company_id: Option<Uuid>,
) -> Result<NewSession, AppError> {
    let raw_token = token::generate_token()
        .map_err(|err| AppError::Internal(format!("token generation failed: {err}")))?;
    let token_hash = token::hash_token(&raw_token); // only the hash is stored

    let expires_at: DateTimeWithTimeZone =
        (Utc::now() + Duration::hours(SESSION_DURATION_HOURS)).into();

    let session = sessions::ActiveModel {
        id: Set(Uuid::now_v7()),
        token_hash: Set(token_hash.to_vec()),
        user_id: Set(user_id),
        active_company_id: Set(active_company_id),
        created_at: NotSet, // DB default now()
        expires_at: Set(expires_at),
        last_seen_at: NotSet, // DB default now()
    };
    session.insert(db).await?;

    Ok(NewSession { token: raw_token, expires_at })
}

/// Deletes the session matching this raw token. Does nothing if there is none.
pub async fn logout(db: &DatabaseConnection, token: &str) -> Result<(), AppError> {
    let token_hash = token::hash_token(token);

    // RETURNING: one query deletes the row AND tells us whose it was, for the log
    let deleted = sessions::Entity::delete_many()
        .filter(sessions::Column::TokenHash.eq(token_hash.to_vec()))
        .exec_with_returning(db)
        .await?;

    // Nothing deleted (already logged out, unknown token): nothing to log
    if let Some(session) = deleted.first() {
        tracing::info!(target: "security", user_id = %session.user_id, "logout");
    }

    Ok(())
}

/// Checks a raw session token and returns the authenticated caller.
/// Fails with Unauthorized if the session is missing, expired or invalidated.
pub async fn authenticate(db: &DatabaseConnection, token: &str) -> Result<AuthUser, AppError> {
    let token_hash = token::hash_token(token);
    let session = sessions::Entity::find()
        .filter(sessions::Column::TokenHash.eq(token_hash.to_vec()))
        .one(db)
        .await?
        .ok_or_else(|| {
            // debug, not warn: a browser still holding a cookie for a session
            // that was cleaned up does this all the time. It's noise, not an attack.
            tracing::debug!(target: "security", reason = "unknown_token", "session rejected");
            AppError::Unauthorized
        })?;

    let now = Utc::now();

    // Absolute limit: SESSION_DURATION_HOURS after login, whatever happens.
    if session.expires_at <= now {
        log_rejected_session(session.user_id, "expired");
        return Err(AppError::Unauthorized);
    }

    // Postgres gives DateTime<FixedOffset>; chrono only subtracts two
    // datetimes of the same type, hence .with_timezone(&Utc).
    let idle_for = now - session.last_seen_at.with_timezone(&Utc);

    // (a) CHECK: idle too long -> the session is dead, remove it.
    //     Must run BEFORE the refresh, or a dead session would be revived.
    if idle_for > Duration::minutes(IDLE_TIMEOUT_MINUTES) {
        sessions::Entity::delete_by_id(session.id).exec(db).await?;
        log_rejected_session(session.user_id, "idle_timeout");
        return Err(AppError::Unauthorized);
    }

    // (b) REFRESH: only when last_seen_at is stale, to avoid a write per request.
    if idle_for > Duration::minutes(LAST_SEEN_REFRESH_MINUTES) {
        sessions::Entity::update_many()
            .col_expr(sessions::Column::LastSeenAt, Expr::value(now))
            .filter(sessions::Column::Id.eq(session.id))
            .exec(db)
            .await?;
    }

    let user =
        users::Entity::find_by_id(session.user_id).one(db).await?.ok_or(AppError::Unauthorized)?;

    if user.disabled_at.is_some() {
        log_rejected_session(user.id, "disabled");
        return Err(AppError::Forbidden("This account is disabled".into()));
    }

    if user.password_changed_at > session.created_at {
        log_rejected_session(user.id, "password_changed");
        return Err(AppError::Unauthorized);
    }

    let company = match session.active_company_id {
        None => None,

        Some(company_id) => {
            let membership = memberships::Entity::find_by_id((user.id, company_id)).one(db).await?;
            let company = companies::Entity::find_by_id(company_id).one(db).await?;

            match (membership, company) {
                (Some(m), Some(c))
                    if m.deactivated_at.is_none()
                        && c.closed_at.is_none()
                        && c.suspended_at.is_none() =>
                {
                    Some(ActiveCompany { id: company_id, role: m.role })
                }
                _ => None,
            }
        }
    };
    Ok(AuthUser { user_id: user.id, session_id: session.id, company })
}

/// One log line per rejected session, always with the same shape, so
/// "session rejected" can be searched for in the logs with its reason.
fn log_rejected_session(user_id: Uuid, reason: &'static str) {
    tracing::info!(target: "security", user_id = %user_id, reason, "session rejected");
}
