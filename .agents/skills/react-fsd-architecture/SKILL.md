---
name: react-fsd-architecture
description: >-
  Structures and maintains the React 18, TypeScript, Tailwind CSS, Zustand, and
  Tauri v2 frontend using Feature-Sliced Design (FSD) with strict unidirectional
  layer imports and public barrel APIs. Use whenever adding, refactoring, or
  reviewing frontend UI, state slices, or Tauri desktop features.
---

# Frontend Feature-Sliced Design (`react-fsd-architecture`)

Padrão arquitetural de mercado adotado em `apps/client/src/` para manter escalabilidade, isolamento de responsabilidades e zero acoplamento espaguete em aplicações ricas estilo Discord.

## 1. Camadas Padronizadas e Regra Estrita de Importação

As 6 camadas do **Feature-Sliced Design (FSD)** seguem ordem hierárquica estrita (uma camada **só pode importar de camadas abaixo dela**):

```text
apps/client/src/
├── app/         (Nível 6 — Topo)   Bootstrap global, estilos, sincronização nativa Tauri
├── pages/       (Nível 5)          Telas completas (auth, workspace)
├── widgets/     (Nível 4)          Blocos visuais autônomos (server-rail, channel-sidebar, chat-stage, member-list)
├── features/    (Nível 3)          Ações/interações focadas do usuário (desktop-controls, composer, modais)
├── entities/    (Nível 2)          Domínio de negócio normalizado (gateway store, cliente WS, motor WebRTC)
└── shared/      (Nível 1 — Base)   Utilitários puros e clientes de infra (api, desktop IPC, snowflake, permissions, types, ui)
```

### Exemplos da Regra de Ouro:
- **Permitido**: `widgets/chat-stage` importar `features/desktop-controls`, `entities/gateway` e `shared/lib/snowflake`.
- **PROIBIDO**: `shared/*` importar `entities/*` ou `widgets/*`.
- **PROIBIDO**: `entities/*` importar `features/*`, `widgets/*` ou `pages/*`.

## 2. Public API Barrels (`index.ts`)

Cada fatia expõe apenas sua superfície pública através de `index.ts`:
- Consumidores externos importam do barrel da fatia (ex: `import { ServerRail } from '../../widgets/server-rail'`), nunca de detalhes internos privados.

## 3. Estado Normalizado & Precisão de 64 Bits

1. **Entidades Desacopladas (`entities/gateway`)**: Mantenha mapas planos indexados por `Snowflake` (`guilds`, `channels`, `messagesByChannel`, `readStates`, `voiceStatesByChannel`) com seletores Zustand atômicos.
2. **Aritmética Snowflake**: Use sempre `shared/lib/snowflake` (`BigInt`) — jamais converta IDs de 64 bits com `Number(id)`.
3. **Validação Obrigatória**: Toda alteração em `apps/client/src/` deve passar em `npm run build` (`tsc --noEmit && vite build`) sem erros nem imports órfãos.
