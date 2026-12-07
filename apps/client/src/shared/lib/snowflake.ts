import type { Snowflake } from '../types';

/** Época customizada do Rustcord: 2025-01-01T00:00:00Z em ms (`crates/snowflake/src/lib.rs`). */
export const RUSTCORD_EPOCH_MS = 1_735_689_600_000n;

const DIGITS_ONLY_RE = /^\d+$/;

/**
 * Converte um Snowflake em `bigint` com segurança sem jamais usar `Number(id)`.
 * Mensagens otimistas temporárias (`temp-...`) retornam `null`.
 */
export function toSnowflakeBigInt(id?: Snowflake | null): bigint | null {
  if (!id || !DIGITS_ONLY_RE.test(id)) {
    return null;
  }
  try {
    return BigInt(id);
  } catch {
    return null;
  }
}

/**
 * Compara dois Snowflakes cronologicamente usando aritmética exata de 64 bits (`BigInt`).
 * IDs temporários (`temp-...`) ficam sempre ao final da lista.
 */
export function compareSnowflakes(a: Snowflake, b: Snowflake): number {
  if (a === b) return 0;
  const bigA = toSnowflakeBigInt(a);
  const bigB = toSnowflakeBigInt(b);
  if (bigA !== null && bigB !== null) {
    return bigA < bigB ? -1 : 1;
  }
  if (bigA !== null && bigB === null) return -1;
  if (bigA === null && bigB !== null) return 1;
  return a.localeCompare(b);
}

/**
 * Verifica se o canal possui mensagens não lidas comparando:
 * `BigInt(lastMsgId) > BigInt(readState.last_message_id)`
 */
export function isChannelUnread(
  lastMsgId?: Snowflake | null,
  lastReadId?: Snowflake | null
): boolean {
  const latest = toSnowflakeBigInt(lastMsgId);
  if (latest === null || latest <= 0n) {
    return false;
  }
  const read = toSnowflakeBigInt(lastReadId) ?? 0n;
  return BigInt(latest) > BigInt(read);
}

/**
 * Extrai o timestamp Unix (ms) embutido nos 42 bits superiores de um Snowflake real.
 */
export function snowflakeToTimestampMs(id: Snowflake): number {
  const raw = toSnowflakeBigInt(id);
  if (raw === null) return Date.now();
  return Number((raw >> 22n) + RUSTCORD_EPOCH_MS);
}

/**
 * Formata horário estilo Discord ("Hoje às 14:32", "Ontem às 22:10", "04/12/2026 09:15").
 */
export function formatDiscordTimestamp(timestampMs: number): string {
  const date = new Date(timestampMs);
  const now = new Date();

  const timeStr = date.toLocaleTimeString('pt-BR', {
    hour: '2-digit',
    minute: '2-digit',
  });

  const isToday =
    date.getDate() === now.getDate() &&
    date.getMonth() === now.getMonth() &&
    date.getFullYear() === now.getFullYear();

  if (isToday) {
    return `Hoje às ${timeStr}`;
  }

  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  const isYesterday =
    date.getDate() === yesterday.getDate() &&
    date.getMonth() === yesterday.getMonth() &&
    date.getFullYear() === yesterday.getFullYear();

  if (isYesterday) {
    return `Ontem às ${timeStr}`;
  }

  const dateStr = date.toLocaleDateString('pt-BR', {
    day: '2-digit',
    month: '2-digit',
    year: 'numeric',
  });
  return `${dateStr} ${timeStr}`;
}

export function formatShortTime(timestampMs: number): string {
  return new Date(timestampMs).toLocaleTimeString('pt-BR', {
    hour: '2-digit',
    minute: '2-digit',
  });
}
