use serde::Serialize;

pub use rustcord_permissions::Permissions;
pub use rustcord_snowflake::Snowflake;

/// ID sentinela reservado para agrupar canais privados de Mensagens Diretas (DMs 1:1)
/// mantendo integridade referencial de chaves estrangeiras sem poluir guilds públicas.
pub const DM_SENTINEL_GUILD_ID: Snowflake = Snowflake::new(1);

/// Limite máximo por anexo (4 MB) e quantidade máxima de anexos por mensagem.
pub const MAX_ATTACHMENT_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_ATTACHMENTS_PER_MESSAGE: usize = 4;

/// Erros puros de validação de domínio (*Parse, Don't Validate*).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DomainValidationError {
    #[error("{0}")]
    InvalidUsername(String),

    #[error("{0}")]
    InvalidGuildName(String),

    #[error("{0}")]
    InvalidChannelName(String),

    #[error("{0}")]
    InvalidMessageContent(String),

    #[error("{0}")]
    InvalidReactionEmoji(String),

    #[error("{0}")]
    InvalidAttachment(String),
}

impl DomainValidationError {
    /// Código de erro estilo Discord API JSON para falhas de validação de domínio.
    pub const fn api_code(&self) -> u32 {
        50_035
    }
}

/// Nome de usuário validado (3..=32 chars após `.trim()`, sem whitespace interno).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Username(String);

impl Username {
    pub fn parse(raw: &str) -> Result<Self, DomainValidationError> {
        let trimmed = raw.trim();
        let len = trimmed.chars().count();
        if !(3..=32).contains(&len) {
            return Err(DomainValidationError::InvalidUsername(
                "username must be between 3 and 32 characters".to_string(),
            ));
        }
        if trimmed.chars().any(char::is_whitespace) {
            return Err(DomainValidationError::InvalidUsername(
                "username cannot contain whitespace".to_string(),
            ));
        }
        Ok(Self(trimmed.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_inner(self) -> String {
        self.0
    }
}

/// Nome de servidor/guild validado (2..=100 chars após `.trim()`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GuildName(String);

impl GuildName {
    pub fn parse(raw: &str) -> Result<Self, DomainValidationError> {
        let trimmed = raw.trim();
        let len = trimmed.chars().count();
        if !(2..=100).contains(&len) {
            return Err(DomainValidationError::InvalidGuildName(
                "guild name must be between 2 and 100 characters".to_string(),
            ));
        }
        Ok(Self(trimmed.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_inner(self) -> String {
        self.0
    }
}

/// Nome de canal validado (1..=100 chars; canais de texto removem `#` iniciais).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChannelName(String);

impl ChannelName {
    pub fn parse(raw: &str, is_text: bool) -> Result<Self, DomainValidationError> {
        let trimmed = raw.trim();
        let cleaned = if is_text {
            trimmed.trim_start_matches('#').trim()
        } else {
            trimmed
        };
        let len = cleaned.chars().count();
        if !(1..=100).contains(&len) {
            return Err(DomainValidationError::InvalidChannelName(
                "channel name must be between 1 and 100 characters".to_string(),
            ));
        }
        Ok(Self(cleaned.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_inner(self) -> String {
        self.0
    }
}

/// Conteúdo de mensagem validado (`1..=4000` chars sem anexos, ou `0..=4000` quando há anexos).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MessageContent(String);

impl MessageContent {
    pub fn parse(raw: &str) -> Result<Self, DomainValidationError> {
        Self::parse_with_attachments(raw, false)
    }

    pub fn parse_with_attachments(
        raw: &str,
        has_attachments: bool,
    ) -> Result<Self, DomainValidationError> {
        let trimmed = raw.trim();
        let len = trimmed.chars().count();
        if len > 4000 {
            return Err(DomainValidationError::InvalidMessageContent(
                "message content cannot exceed 4000 characters".to_string(),
            ));
        }
        if len == 0 && !has_attachments {
            return Err(DomainValidationError::InvalidMessageContent(
                "message content cannot be empty without attachments".to_string(),
            ));
        }
        Ok(Self(trimmed.to_owned()))
    }

    pub fn mentions_everyone(&self) -> bool {
        self.0.contains("@everyone")
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_inner(self) -> String {
        self.0
    }
}

/// Emoji de reação validado (`1..=16` chars Unicode sem espaços ou caracteres de controle).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReactionEmoji(String);

impl ReactionEmoji {
    pub fn parse(raw: &str) -> Result<Self, DomainValidationError> {
        let trimmed = raw.trim();
        let len = trimmed.chars().count();
        if !(1..=16).contains(&len) {
            return Err(DomainValidationError::InvalidReactionEmoji(
                "reaction emoji must be between 1 and 16 characters".to_string(),
            ));
        }
        if trimmed
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(DomainValidationError::InvalidReactionEmoji(
                "reaction emoji cannot contain whitespace or control characters".to_string(),
            ));
        }
        Ok(Self(trimmed.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_inner(self) -> String {
        self.0
    }
}

/// Metadados sanitizados de anexo validado no Functional Core (zero I/O).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ValidatedAttachmentMeta {
    pub safe_filename: String,
    pub content_type: String,
    pub size_bytes: usize,
    pub is_image: bool,
}

impl ValidatedAttachmentMeta {
    pub fn validate(
        raw_filename: &str,
        raw_content_type: &str,
        size_bytes: usize,
    ) -> Result<Self, DomainValidationError> {
        if size_bytes == 0 {
            return Err(DomainValidationError::InvalidAttachment(
                "attachment cannot be empty".to_string(),
            ));
        }
        if size_bytes > MAX_ATTACHMENT_BYTES {
            return Err(DomainValidationError::InvalidAttachment(format!(
                "attachment exceeds maximum size of {} MB",
                MAX_ATTACHMENT_BYTES / (1024 * 1024)
            )));
        }

        let safe_filename: String = raw_filename
            .trim()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .take(80)
            .collect();

        let safe_filename = safe_filename.trim_matches('.').to_string();
        let safe_filename = if safe_filename.is_empty() {
            "attachment.bin".to_string()
        } else {
            safe_filename
        };

        let ct = raw_content_type.trim().to_ascii_lowercase();
        let content_type = if ct.is_empty() || ct.contains(['\r', '\n', ';']) {
            "application/octet-stream".to_string()
        } else {
            ct
        };

        let is_image = matches!(
            content_type.as_str(),
            "image/png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp"
        );

        Ok(Self {
            safe_filename,
            content_type,
            size_bytes,
            is_image,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn username_valid_and_invalid() {
        let ok = Username::parse("  rustacean_01  ").expect("valid username");
        assert_eq!(ok.as_str(), "rustacean_01");
        assert!(Username::parse("ab").is_err());
        assert!(Username::parse("rust user").is_err());
    }

    #[test]
    fn guild_and_channel_names_valid_and_invalid() {
        assert_eq!(GuildName::parse(" Rustcord HQ ").unwrap().as_str(), "Rustcord HQ");
        assert!(GuildName::parse("A").is_err());
        assert_eq!(ChannelName::parse(" ##geral ", true).unwrap().as_str(), "geral");
        assert!(ChannelName::parse(" ### ", true).is_err());
    }

    #[test]
    fn message_content_allows_empty_only_with_attachments() {
        assert!(MessageContent::parse("   ").is_err());
        let empty_with_file =
            MessageContent::parse_with_attachments("   ", true).expect("allowed with attachment");
        assert_eq!(empty_with_file.as_str(), "");
        let msg = MessageContent::parse("Salve @everyone").unwrap();
        assert!(msg.mentions_everyone());
    }

    #[test]
    fn reaction_emoji_and_attachment_meta_validation() {
        let crab = ReactionEmoji::parse(" 🦀 ").expect("valid emoji");
        assert_eq!(crab.as_str(), "🦀");
        assert!(ReactionEmoji::parse("").is_err());
        assert!(ReactionEmoji::parse("bad emoji").is_err());

        let img = ValidatedAttachmentMeta::validate("../screen shot!.png", "IMAGE/PNG", 1024)
            .expect("valid image");
        assert_eq!(img.safe_filename, "_screen_shot_.png");
        assert!(img.is_image);
        assert!(ValidatedAttachmentMeta::validate("a.png", "image/png", 0).is_err());
        assert!(
            ValidatedAttachmentMeta::validate("a.png", "image/png", MAX_ATTACHMENT_BYTES + 1)
                .is_err()
        );
    }
}
