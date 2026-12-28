# Soulsteads Agent Forge

🌐 [English](README.md) · [简体中文](README.zh-CN.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [日本語](README.ja.md) · [Deutsch](README.de.md) · [Bahasa Indonesia](README.id.md) · [Русский](README.ru.md) · [Français](README.fr.md)

El [README en inglés](README.md) es la referencia oficial; esta traducción puede tardar en incorporar actualizaciones.

<!-- English source: README.md at f10fad150aef1a01b49a3ae4dde4721b686d5b33 (blob 9c6534ae6c0ec835234356f40d1a73589100311f). -->

![Marca de Agent Forge](assets/masthead.svg)

<p align="center">
  <strong>Convierte el trabajo recurrente de los agentes en flujos de trabajo repetibles. Consulta los resultados de cada ejecución.</strong>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue" alt="Licencia: Apache 2.0" /></a>
  <a href="docs/support.md#requirements"><img src="https://img.shields.io/badge/Rust-1.97%2B-informational?logo=rust" alt="Requiere Rust 1.97 o posterior" /></a>
  <a href="docs/support.md#tested-preview-path"><img src="https://img.shields.io/badge/status-early%20preview-yellow" alt="Estado: versión preliminar temprana" /></a>
</p>

<p align="center">
  <a href="#quick-start">Inicio rápido</a> ·
  <a href="docs/flows.md">Guía de flujos de trabajo</a> ·
  <a href="docs/operations.md">Operaciones</a> ·
  <a href="docs/recovery.md">Copias de seguridad y recuperación</a> ·
  <a href="docs/guide.md">Todas las guías</a>
</p>

Forge es una herramienta de código abierto de automatización de flujos de trabajo que alojas tú mismo. Define una sola vez los pasos de una tarea recurrente, ejecútala a demanda o según un horario y examina el registro de cada ejecución. Si un paso falla o el resultado de una acción externa es incierto, tendrás un registro que investigar en vez de empezar de nuevo a ciegas.

[![Vista Runs de Agent Forge con dos pasos de ejemplo completados y su informe final](docs/images/forge-run-steps.png)](docs/images/forge-run-steps.png)

*Ejecución de ejemplo de dos pasos completada, capturada en Forge v0.3.0. [Prueba esta demostración opcional](docs/first-workflow.md#run-the-optional-example-with-bash) con una base de datos PostgreSQL independiente y vacía.*

**Por ejemplo:** El [ejemplo de revisión de PR de Rust](examples/rust-pr-review/README.md) registra la identidad del parche, los hallazgos de revisión y las comprobaciones de sus citas. Una persona decide qué hacer con el informe: el ejemplo no aprueba ni fusiona el PR.

<a id="why-agent-forge"></a>

## ¿Por qué Agent Forge?

Usa [Agent Workboard](https://github.com/soulsteads/soulsteads-agent-workboard) para asignar tareas, ver quién es responsable y revisar entregas. Usa Forge para ejecutar los pasos de un proceso recurrente y registrar el resultado.

- **Define el trabajo una sola vez.** Escribe un flujo con pasos y entradas explícitos. Ejecútalo a demanda o según un horario en la zona horaria elegida.
- **Examina el resultado.** Sigue una activación programada hasta su ejecución, lee las salidas de cada paso y localiza los fallos o efectos inciertos que requieren atención.
- **Opera desde la interfaz que prefieras.** Usa el panel web local o la CLI, o integra mediante la API HTTP autenticada, MCP por stdio o el opcional Streamable HTTP MCP. Todos utilizan los mismos permisos del actor.

<a id="what-you-can-do"></a>

### Qué puedes hacer

**Recibe un informe de preparación para el lanzamiento cada mañana.** Define qué comprobar en tu proyecto, configura un horario y abre cada ejecución para consultar el informe y los pasos correspondientes.

**Revisa un parche de Rust mediante un proceso repetible.** Usa el agente configurado para generar hallazgos vinculados a líneas modificadas, consérvalos con la ejecución y examina las limitaciones de la revisión antes de actuar.

**Descubre qué se detuvo en vez de empezar de nuevo a ciegas.** Si se interrumpe un trabajo, examina primero los pasos completados. Si pudo modificar un servicio externo, compruébalo antes de reintentar. Forge puede mostrar dónde el resultado se volvió incierto; no puede deshacer el cambio.

**Versión preliminar temprana.** Forge conserva el historial de flujos en un home local persistente
y una base de datos PostgreSQL dedicada. El panel escucha únicamente en localhost.

<a id="quick-start"></a>

## Inicio rápido

Instala la CLI publicada sin clonar ni compilar Forge:

```bash
curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/install.sh | bash
```

Continúa solo cuando el instalador muestre `Installed forge` y la etiqueta de la versión estable seleccionada. Verifica que el ejecutable indique esa versión y añádelo al PATH de esta terminal:

```bash
"$HOME/.soulsteads/bin/soulsteads-forge" --version
export PATH="$HOME/.soulsteads/bin:$PATH"
```

Después, [inicializa y arranca tu propio espacio de trabajo](docs/install.md#2-set-up-your-home-and-start-forge).
Necesitarás una base de datos PostgreSQL dedicada a Forge. La configuración te proporciona un token privado de operador para el panel. Reinicia con el mismo home
y base de datos para conservar tu trabajo y el historial de ejecución.

La configuración no importa ni ejecuta un ejemplo, y no se requiere otro producto Soulsteads
ni una cuenta de modelo para iniciar Forge.

<a name="1-install-and-start-forge"></a><a name="2-run-a-two-step-workflow"></a><a name="3-put-it-on-a-schedule"></a>
<a name="start-with-one-bash-script"></a><a name="manual-setup-from-source"></a>
[Instalar e iniciar sesión](docs/install.md) · [Registrar un servicio de usuario](docs/install.md#install-a-user-service-on-linux) · [Escribir un flujo de trabajo](docs/flows.md)

<a name="how-forge-works"></a>
[Detalles de ejecución y recuperación](docs/first-workflow.md#how-forge-works)

<a id="documentation"></a>

## Documentación

| Quiero… | Empieza aquí |
| --- | --- |
| Comprender la ejecución, el estado y los límites de extensión de Forge | [Arquitectura](docs/ARCHITECTURE.md) |
| Crear flujos de trabajo, pasar parámetros o examinar resultados | [Guía de flujos de trabajo](docs/flows.md) |
| Configurar una credencial para un paso específico | [Credenciales de flujos de trabajo](docs/flows.md#workflow-credentials) |
| Configurar el servicio, permisos del actor, CLI, API o MCP | [Guía de operaciones](docs/operations.md) |
| Recuperarme de una interrupción, hacer una copia de seguridad de un home o restaurarlo | [Copias de seguridad y recuperación](docs/recovery.md) |
| Conectar un harness de agente o ampliar Forge | [Harnesses](docs/harness.md) · [Plugins](docs/plugins.md) · [Habilidad operativa del agente](skills/forge-operations/SKILL.md) |
| Comprobar requisitos, validar una compilación o exportar el código fuente | [Requisitos y verificación](docs/support.md) · [Instantáneas del código fuente](docs/source-release.md) |

<a name="debian-package"></a><a name="release-packages"></a>
[Descargar una versión](https://github.com/soulsteads/soulsteads-agent-forge/releases/latest) · [Archivos nativos y paquetes Debian](docs/first-workflow.md#release-packages) · [Contribuir](CONTRIBUTING.md)

*Parte de la [infraestructura de Soulsteads para equipos de agentes](https://github.com/soulsteads/soulsteads). Forge funciona de manera independiente; configura tú mismo cada flujo de trabajo y su agente u otros pasos.*

<a id="license"></a>

## Licencia

Bajo licencia [Apache-2.0](LICENSE). Consulta las [licencias de terceros](THIRD_PARTY_NOTICES.md) para el inventario de dependencias.

<!-- Soulsteads project concept and direction: Scott Glover (scottgl@gmail.com). -->
