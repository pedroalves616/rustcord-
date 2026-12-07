---
name: tiered-agent-orchestration
description: >-
  Orchestrates multi-tier model workflows where a high-reasoning Lead Planner
  (Model "pro") designs the architecture and Implementation Blueprint, and
  lightweight Executor agents (Model "flash" / "flash_lite") implement code and
  tests rapidly at low token cost. Use whenever planning or implementing
  non-trivial features across backend and frontend.
---

# Tiered Agent Orchestration (`pro` Planner -> `flash` Executors)

Procedimento oficial para combinar **qualidade arquitetural máxima** com **baixo consumo de cota/tokens** separando Raciocínio de Alto Nível (`pro`) de Codificação Mecânica (`flash` / `flash_lite`).

## 1. Matriz de Roteamento de Modelos (`Carbon / pro` -> `Argon / flash_lite`)

| Fase | Agente | Modelo UI / Swarm | `invoke_subagent` `Model` | Responsabilidade |
| :--- | :--- | :--- | :--- | :--- |
| **1. Planejamento & Contratos** | `rustcord-lead-planner` (ou Coordenador em Carbon/High) | **Carbon (High)** | `"pro"` | Lê o código atual, resolve invariantes difíceis e gera o **Implementation Blueprint** sem editar arquivos. |
| **2A. Execução Backend Rust** | `rustcord-backend-executor` | **Argon** | `"flash_lite"` (ou `"flash"` se muito extenso) | Codifica `crates/core` (Newtypes), `crates/*` e `apps/server/src/modules/*` seguindo 100% o Blueprint. |
| **2B. Execução Frontend FSD** | `rustcord-frontend-executor` | **Argon** | `"flash_lite"` (ou `"flash"` se muito extenso) | Codifica `apps/client/src/{shared,entities,features,widgets,pages,app}` seguindo 100% o Blueprint. |
| **3. Testes & Quality Gates** | `rustcord-qa-executor` | **Argon** | `"flash_lite"` | Escreve testes unitários puros / black-box e roda `cargo test --workspace` e `npm run build`. |
| **4. Especialistas de Domínio** | `discord-gateway-engineer`, `discord-voice-media`, `discord-storage-permissions` | **Argon** p/ execução; **Carbon** p/ revisão crítica | `"flash_lite"` / `"pro"` | Acionados quando a tarefa exige conhecimento profundo de Opcodes, WebRTC SFU ou RBAC bitwise. |

> **Nota Importante:** Se o agente principal (Coordenador) **já estiver rodando em um modelo High/Pro**, ele próprio pode atuar diretamente na Fase 1 escrevendo o Blueprint e despachando imediatamente os Executores em `Model: "flash"` em paralelo — economizando uma chamada inteira de subagente `pro`!

## 2. Template de Handoff (Implementation Blueprint)

Para que um agente em `Model: "flash"` implemente sem erros na primeira tentativa, o prompt enviado a ele **DEVE** conter:

1. **Escopo Isolado de Escrita**: Liste os caminhos exatos de diretórios/arquivos que aquele executor é dono (nunca dê o mesmo arquivo para 2 executores paralelos!).
2. **Assinaturas Exatas**: Copie literalmente as structs, enums, assinaturas de funções Rust ou interfaces TypeScript que cruzam fronteiras.
3. **Regras Arquiteturais**:
   - Backend: `rust-idiomatic-architecture` (*Functional Core / Imperative Shell* + *Parse, Don't Validate* + *Vertical Slices*).
   - Frontend: `react-fsd-architecture` (*Feature-Sliced Design*: `app -> pages -> widgets -> features -> entities -> shared`).
4. **Critério Claro de Conclusão**: Ex: *"Retorne um resumo dos arquivos criados/alterados após conferir todos os imports."*
