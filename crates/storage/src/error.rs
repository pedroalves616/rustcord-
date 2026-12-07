use rustcord_permissions::Permissions;
use rustcord_protocol::ApiErrorBody;
use thiserror::Error;

/// Erros tipados da camada de persistência, autenticação e RBAC do Rustcord.
#[derive(Debug, Error)]
pub enum StorageError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("{0}")]
    Validation(String),

    #[error("username is already taken")]
    UsernameTaken,

    #[error("invalid username or password")]
    InvalidCredentials,

    #[error("unauthorized or expired session token")]
    Unauthorized,

    #[error("missing required permissions: {0:?}")]
    MissingPermissions(Permissions),

    #[error("resource not found: {0}")]
    NotFound(String),

    #[error("internal storage error: {0}")]
    Internal(String),
}

impl StorageError {
    /// Código HTTP semântico sugerido para respostas REST.
    pub const fn status_code(&self) -> u16 {
        match self {
            Self::Validation(_) => 400,
            Self::InvalidCredentials | Self::Unauthorized => 401,
            Self::MissingPermissions(_) => 403,
            Self::NotFound(_) => 404,
            Self::UsernameTaken => 409,
            Self::Database(_) | Self::Internal(_) => 500,
        }
    }

    /// Código de erro estilo Discord API JSON.
    pub const fn api_code(&self) -> u32 {
        match self {
            Self::NotFound(_) => 10_000,
            Self::Unauthorized => 40_001,
            Self::InvalidCredentials => 40_002,
            Self::Database(_) => 50_000,
            Self::Internal(_) => 50_001,
            Self::MissingPermissions(_) => 50_013,
            Self::Validation(_) => 50_035,
            Self::UsernameTaken => 50_036,
        }
    }

    /// Converte em `ApiErrorBody` pronto para serialização JSON.
    pub fn to_api_error(&self) -> ApiErrorBody {
        ApiErrorBody {
            code: self.api_code(),
            message: self.to_string(),
        }
    }
}
