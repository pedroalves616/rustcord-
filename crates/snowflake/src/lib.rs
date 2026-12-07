use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Época customizada do Rustcord: 2025-01-01T00:00:00Z em milissegundos.
pub const RUSTCORD_EPOCH_MS: u64 = 1_735_689_600_000;

/// Snowflake ID de 64 bits ordenável por tempo (estilo Discord).
///
/// Sempre serializado como `String` em JSON para preservar precisão total
/// em clientes JavaScript/TypeScript (`Number.MAX_SAFE_INTEGER` = 2^53 - 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Snowflake(pub u64);

impl Snowflake {
    #[inline]
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    #[inline]
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    #[inline]
    pub const fn as_i64(self) -> i64 {
        self.0 as i64
    }

    /// Extrai o timestamp Unix (ms) embutido nos 42 bits superiores.
    #[inline]
    pub const fn timestamp_ms(self) -> u64 {
        (self.0 >> 22) + RUSTCORD_EPOCH_MS
    }
}

impl fmt::Display for Snowflake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for Snowflake {
    type Err = std::num::ParseIntError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.parse::<u64>().map(Snowflake)
    }
}

impl Serialize for Snowflake {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.to_string())
    }
}

impl<'de> Deserialize<'de> for Snowflake {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SnowflakeVisitor;

        impl<'de> Visitor<'de> for SnowflakeVisitor {
            type Value = Snowflake;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a 64-bit Snowflake string or unsigned integer")
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                Ok(Snowflake(value))
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                value.parse::<u64>().map(Snowflake).map_err(de::Error::custom)
            }
        }

        deserializer.deserialize_any(SnowflakeVisitor)
    }
}

/// Gerador lock-free de Snowflakes seguro para múltiplas threads do Tokio.
/// Empacota `(last_ms << 12) | sequence` em um único `AtomicU64` com CAS loop.
pub struct SnowflakeGenerator {
    node_bits: u64,
    state: AtomicU64,
}

impl SnowflakeGenerator {
    pub fn new(worker_id: u8, process_id: u8) -> Self {
        let w = ((worker_id & 0x1F) as u64) << 17;
        let p = ((process_id & 0x1F) as u64) << 12;
        Self {
            node_bits: w | p,
            state: AtomicU64::new(0),
        }
    }

    pub fn next_id(&self) -> Snowflake {
        loop {
            let now_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock before UNIX_EPOCH")
                .as_millis() as u64;
            let elapsed_ms = now_ms.saturating_sub(RUSTCORD_EPOCH_MS);

            let current = self.state.load(Ordering::Relaxed);
            let last_ms = current >> 12;
            let seq = current & 0xFFF;

            let (next_ms, next_seq) = if elapsed_ms > last_ms {
                (elapsed_ms, 0)
            } else if seq < 0xFFF {
                (last_ms, seq + 1)
            } else {
                // Esgotou 4096 IDs no mesmo milissegundo: avança 1ms lógico sem bloquear o runtime.
                (last_ms + 1, 0)
            };

            let next_state = (next_ms << 12) | next_seq;
            if self
                .state
                .compare_exchange_weak(current, next_state, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            {
                let raw = (next_ms << 22) | self.node_bits | next_seq;
                return Snowflake(raw);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_monotonic_unique_ids() {
        let gen = SnowflakeGenerator::new(1, 1);
        let a = gen.next_id();
        let b = gen.next_id();
        assert!(b > a);
    }

    #[test]
    fn serializes_as_string_for_js_safety() {
        let id = Snowflake(9_007_199_254_740_999); // > Number.MAX_SAFE_INTEGER
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"9007199254740999\"");
        let parsed: Snowflake = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, id);
    }
}
