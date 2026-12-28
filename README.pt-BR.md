# Soulsteads Agent Forge

🌐 [English](README.md) · [简体中文](README.zh-CN.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [日本語](README.ja.md) · [Deutsch](README.de.md) · [Bahasa Indonesia](README.id.md) · [Русский](README.ru.md) · [Français](README.fr.md)

O [README em inglês](README.md) é a referência oficial; esta tradução pode não acompanhar todas as atualizações.

<!-- English source: README.md at f10fad150aef1a01b49a3ae4dde4721b686d5b33 (blob 9c6534ae6c0ec835234356f40d1a73589100311f). -->

![Marca do Agent Forge](assets/masthead.svg)

<p align="center">
  <strong>Transforme o trabalho recorrente dos agentes em fluxos reproduzíveis. Veja o resultado de cada execução.</strong>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue" alt="Licença: Apache 2.0" /></a>
  <a href="docs/support.md#requirements"><img src="https://img.shields.io/badge/Rust-1.97%2B-informational?logo=rust" alt="Requer Rust 1.97 ou posterior" /></a>
  <a href="docs/support.md#tested-preview-path"><img src="https://img.shields.io/badge/status-early%20preview-yellow" alt="Status: versão preliminar inicial" /></a>
</p>

<p align="center">
  <a href="#quick-start">Início rápido</a> ·
  <a href="docs/flows.md">Guia de fluxos de trabalho</a> ·
  <a href="docs/operations.md">Operações</a> ·
  <a href="docs/recovery.md">Backup e recuperação</a> ·
  <a href="docs/guide.md">Todos os guias</a>
</p>

Forge é uma ferramenta de código aberto e auto-hospedada para automação de fluxos de trabalho. Defina uma vez as etapas de uma tarefa recorrente, execute-a sob demanda ou conforme um horário e examine o registro de cada execução. Quando uma etapa falha ou uma ação externa tem resultado incerto, você tem um registro para investigar em vez de recomeçar às cegas.

[![Tela Runs do Agent Forge mostrando duas etapas de exemplo concluídas e seu relatório final](docs/images/forge-run-steps.png)](docs/images/forge-run-steps.png)

*Execução de exemplo de duas etapas concluída, capturada no Forge v0.3.0. [Experimente esta demonstração opcional](docs/first-workflow.md#run-the-optional-example-with-bash) com um banco de dados PostgreSQL separado e vazio.*

**Por exemplo:** O [exemplo de revisão de PR em Rust](examples/rust-pr-review/README.md) registra a identidade do patch, as constatações da revisão e a verificação das citações. Uma pessoa decide o que fazer com o relatório: o exemplo não aprova nem faz merge do PR.

<a id="why-agent-forge"></a>

## Por que Agent Forge?

Use o [Agent Workboard](https://github.com/soulsteads/soulsteads-agent-workboard) para atribuir tarefas, ver quem é responsável e revisar as entregas. Use o Forge para executar as etapas de um processo recorrente e registrar o resultado.

- **Defina o trabalho uma vez.** Escreva um fluxo com etapas e entradas explícitas. Execute sob demanda ou segundo um agendamento no fuso horário escolhido.
- **Inspecione o resultado.** Acompanhe um disparo do agendamento até sua execução, leia a saída das etapas e identifique falhas ou efeitos incertos que precisam de atenção.
- **Opere pela interface que preferir.** Use o painel web local ou a CLI, ou integre pela API HTTP autenticada, MCP por stdio ou Streamable HTTP MCP opcional. Todos usam as mesmas permissões do ator.

<a id="what-you-can-do"></a>

### O que você pode fazer

**Receba um relatório de preparação para lançamento todas as manhãs.** Defina o que verificar no seu projeto, programe um horário e abra cada execução para ver o relatório e as etapas correspondentes.

**Revise um patch Rust por um processo reproduzível.** Use o agente configurado para gerar constatações vinculadas a linhas alteradas, mantenha-as junto da execução e examine as limitações da revisão antes de agir.

**Descubra o que parou em vez de recomeçar às cegas.** Se uma tarefa for interrompida, examine primeiro as etapas concluídas. Caso possa ter alterado um serviço externo, verifique esse serviço antes de tentar novamente. Forge pode mostrar onde o resultado se tornou incerto; não pode desfazer a alteração.

**Versão preliminar inicial.** Forge mantém o histórico dos fluxos em um home local persistente
e em um banco PostgreSQL dedicado. Seu painel escuta somente em localhost.

<a id="quick-start"></a>

## Início rápido

Instale a CLI publicada sem clonar ou compilar Forge:

```bash
curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/install.sh | bash
```

Continue somente quando o instalador mostrar `Installed forge` e a tag da versão estável selecionada. Verifique se o executável instalado informa essa versão e adicione-o ao PATH deste terminal:

```bash
"$HOME/.soulsteads/bin/soulsteads-forge" --version
export PATH="$HOME/.soulsteads/bin:$PATH"
```

Em seguida, [inicialize e inicie seu próprio espaço de trabalho](docs/install.md#2-set-up-your-home-and-start-forge).
Você precisará de um banco PostgreSQL dedicado ao Forge. A configuração fornece um token de operador privado para o painel. Reinicie com o mesmo home
e banco de dados para manter seu trabalho e histórico de execução.

A configuração não importa nem executa exemplos, e nenhum outro produto Soulsteads
ou conta de modelo é necessário para iniciar Forge.

<a name="1-install-and-start-forge"></a><a name="2-run-a-two-step-workflow"></a><a name="3-put-it-on-a-schedule"></a>
<a name="start-with-one-bash-script"></a><a name="manual-setup-from-source"></a>
[Instale e faça login](docs/install.md) · [Registre um serviço de usuário](docs/install.md#install-a-user-service-on-linux) · [Escreva um fluxo de trabalho](docs/flows.md)

<a name="how-forge-works"></a>
[Detalhes de execução e recuperação](docs/first-workflow.md#how-forge-works)

<a id="documentation"></a>

## Documentação

| Quero… | Comece aqui |
| --- | --- |
| Entender execução, estado e limites de extensão do Forge | [Arquitetura](docs/ARCHITECTURE.md) |
| Escrever fluxos de trabalho, passar parâmetros ou examinar resultados | [Guia de fluxos de trabalho](docs/flows.md) |
| Configurar uma credencial para uma etapa específica do fluxo | [Credenciais de fluxos de trabalho](docs/flows.md#workflow-credentials) |
| Configurar o serviço, permissões do ator, CLI, API ou MCP | [Guia de operações](docs/operations.md) |
| Recuperar uma interrupção, fazer backup de um home ou restaurá-lo | [Backup e recuperação](docs/recovery.md) |
| Conectar um harness de agente ou estender Forge | [Harnesses](docs/harness.md) · [Plugins](docs/plugins.md) · [Habilidade operacional do agente](skills/forge-operations/SKILL.md) |
| Verificar requisitos, validar uma compilação ou exportar código-fonte | [Requisitos e verificação](docs/support.md) · [Snapshots do código-fonte](docs/source-release.md) |

<a name="debian-package"></a><a name="release-packages"></a>
[Baixe uma versão](https://github.com/soulsteads/soulsteads-agent-forge/releases/latest) · [Arquivos nativos e pacotes Debian](docs/first-workflow.md#release-packages) · [Contribuindo](CONTRIBUTING.md)

*Parte da [infraestrutura Soulsteads para equipes de agentes](https://github.com/soulsteads/soulsteads). Forge funciona de forma independente; configure você mesmo cada fluxo e seu agente ou outras etapas.*

<a id="license"></a>

## Licença

Licenciado sob [Apache-2.0](LICENSE). Consulte [licenças de terceiros](THIRD_PARTY_NOTICES.md) para o inventário das dependências.

<!-- Soulsteads project concept and direction: Scott Glover (scottgl@gmail.com). -->
