# Soulsteads Agent Forge

🌐 [English](README.md) · [简体中文](README.zh-CN.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [日本語](README.ja.md) · [Deutsch](README.de.md) · [Bahasa Indonesia](README.id.md) · [Русский](README.ru.md) · [Français](README.fr.md)

Die [englische README](README.md) ist maßgeblich; diese Übersetzung kann bei Aktualisierungen hinterherhinken.

<!-- English source: README.md at f10fad150aef1a01b49a3ae4dde4721b686d5b33 (blob 9c6534ae6c0ec835234356f40d1a73589100311f). -->

![Produktlogo von Agent Forge](assets/masthead.svg)

<p align="center">
  <strong>Mach wiederkehrende Agentenarbeit zu wiederholbaren Workflows. Sieh die Ergebnisse jedes Laufs.</strong>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue" alt="Lizenz: Apache 2.0" /></a>
  <a href="docs/support.md#requirements"><img src="https://img.shields.io/badge/Rust-1.97%2B-informational?logo=rust" alt="Benötigt Rust 1.97 oder neuer" /></a>
  <a href="docs/support.md#tested-preview-path"><img src="https://img.shields.io/badge/status-early%20preview-yellow" alt="Status: frühe Vorschau" /></a>
</p>

<p align="center">
  <a href="#quick-start">Schnellstart</a> ·
  <a href="docs/flows.md">Workflow-Anleitung</a> ·
  <a href="docs/operations.md">Betrieb</a> ·
  <a href="docs/recovery.md">Sicherung und Wiederherstellung</a> ·
  <a href="docs/guide.md">Alle Anleitungen</a>
</p>

Forge ist eine quelloffene, selbst gehostete Workflow-Automatisierung. Definiere die Schritte einer wiederkehrenden Aufgabe einmal, führe sie auf Abruf oder nach einem Zeitplan aus und prüfe die Aufzeichnung jedes Laufs. Wenn ein Schritt fehlschlägt oder eine externe Aktion ein ungewisses Ergebnis hat, kannst du die Aufzeichnung untersuchen, statt blind von vorn zu beginnen.

[![Agent Forge zeigt in der Ansicht Runs zwei abgeschlossene Beispielschritte und ihren Abschlussbericht](docs/images/forge-run-steps.png)](docs/images/forge-run-steps.png)

*Abgeschlossener Beispiellauf mit zwei Schritten, aufgenommen in Forge v0.3.0. [Probiere diese optionale Demo aus](docs/first-workflow.md#run-the-optional-example-with-bash), mit einer separaten, leeren PostgreSQL-Datenbank.*

**Zum Beispiel:** Das [Beispiel zur Rust-PR-Prüfung](examples/rust-pr-review/README.md) protokolliert die Patch-Identität, die Prüfbefunde und die Überprüfung ihrer Quellenangaben. Ein Mensch entscheidet, was mit dem Bericht geschieht: Das Beispiel genehmigt oder mergt den PR nicht.

<a id="why-agent-forge"></a>

## Warum Agent Forge?

Verwende [Agent Workboard](https://github.com/soulsteads/soulsteads-agent-workboard), um Aufgaben zuzuweisen, Zuständigkeiten zu sehen und Einreichungen zu prüfen. Verwende Forge, um die Schritte eines wiederkehrenden Prozesses auszuführen und das Ergebnis zu protokollieren.

- **Definiere die Arbeit einmal.** Schreibe einen Workflow mit eindeutigen Schritten und Eingaben. Führe ihn bei Bedarf oder nach Zeitplan in der gewählten Zeitzone aus.
- **Prüfe das Ergebnis.** Verfolge einen geplanten Auslösungstermin bis zum Lauf, lies die Schrittausgaben und erkenne Fehler oder ungewisse Auswirkungen, die Aufmerksamkeit erfordern.
- **Bediene Forge über deine bevorzugte Oberfläche.** Nutze das lokale Web-Dashboard oder die CLI, oder integriere über die authentifizierte HTTP-API, stdio MCP oder das optionale Streamable HTTP MCP. Alle verwenden dieselben Akteur-Berechtigungen.

<a id="what-you-can-do"></a>

### Einsatzmöglichkeiten

**Erhalte jeden Morgen einen Bericht zur Release-Bereitschaft.** Lege fest, was in deinem Projekt geprüft werden soll, richte einen Zeitplan ein und öffne jeden Lauf, um den Bericht und seine zugrunde liegenden Schritte zu sehen.

**Prüfe einen Rust-Patch mit einem wiederholbaren Prozess.** Lass den konfigurierten Agenten Befunde zu geänderten Zeilen erstellen, behalte sie beim Lauf und prüfe die Grenzen der Prüfung, bevor du handelst.

**Finde heraus, was gestoppt wurde, statt blind von vorn anzufangen.** Wenn eine Aufgabe unterbrochen wird, prüfe zuerst die abgeschlossenen Schritte. Könnte sie einen externen Dienst verändert haben, überprüfe diesen Dienst vor einem erneuten Versuch. Forge kann zeigen, ab wann das Ergebnis ungewiss war; die Änderung rückgängig machen kann es nicht.

**Frühe Vorschau.** Forge speichert den Workflow-Verlauf in einem dauerhaften lokalen Home
und einer dedizierten PostgreSQL-Datenbank. Das Dashboard lauscht ausschließlich auf localhost.

<a id="quick-start"></a>

## Schnellstart

Installiere die veröffentlichte CLI, ohne Forge zu klonen oder zu kompilieren:

```bash
curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/install.sh | bash
```

Fahre erst fort, wenn das Installationsskript `Installed forge` und das ausgewählte stabile Release-Tag meldet. Prüfe die Version der installierten Binärdatei und füge sie in diesem Terminal zum PATH hinzu:

```bash
"$HOME/.soulsteads/bin/soulsteads-forge" --version
export PATH="$HOME/.soulsteads/bin:$PATH"
```

Anschließend [initialisiere und starte deinen eigenen Arbeitsbereich](docs/install.md#2-set-up-your-home-and-start-forge).
Du benötigst eine eigene PostgreSQL-Datenbank für Forge. Bei der Einrichtung erhältst du ein privates Betreiber-Token für das Dashboard. Verwende beim Neustart dasselbe Home
und dieselbe Datenbank, um Arbeit und Ausführungsverlauf zu behalten.

Die Einrichtung importiert oder startet kein Beispiel. Zum Start von Forge ist kein weiteres Soulsteads-Produkt
und kein Modellkonto erforderlich.

<a name="1-install-and-start-forge"></a><a name="2-run-a-two-step-workflow"></a><a name="3-put-it-on-a-schedule"></a>
<a name="start-with-one-bash-script"></a><a name="manual-setup-from-source"></a>
[Installieren und anmelden](docs/install.md) · [Benutzerdienst registrieren](docs/install.md#install-a-user-service-on-linux) · [Workflow schreiben](docs/flows.md)

<a name="how-forge-works"></a>
[Details zu Ausführung und Wiederherstellung](docs/first-workflow.md#how-forge-works)

<a id="documentation"></a>

## Dokumentation

| Ich möchte … | Hier beginnen |
| --- | --- |
| Ausführung, Zustand und Erweiterungsgrenzen von Forge verstehen | [Architektur](docs/ARCHITECTURE.md) |
| Workflows schreiben, Parameter übergeben oder Ergebnisse prüfen | [Workflow-Anleitung](docs/flows.md) |
| Zugangsdaten für einen bestimmten Workflow-Schritt konfigurieren | [Workflow-Zugangsdaten](docs/flows.md#workflow-credentials) |
| Dienst, Akteur-Berechtigungen, CLI, API oder MCP konfigurieren | [Betriebsanleitung](docs/operations.md) |
| Nach einer Unterbrechung wiederherstellen, ein Home sichern oder zurückspielen | [Sicherung und Wiederherstellung](docs/recovery.md) |
| Einen Agenten-Harness verbinden oder Forge erweitern | [Harnesses](docs/harness.md) · [Plugins](docs/plugins.md) · [Agenten-Betriebsskill](skills/forge-operations/SKILL.md) |
| Voraussetzungen prüfen, einen Build validieren oder Quellcode exportieren | [Voraussetzungen und Verifikation](docs/support.md) · [Quellcode-Snapshots](docs/source-release.md) |

<a name="debian-package"></a><a name="release-packages"></a>
[Release herunterladen](https://github.com/soulsteads/soulsteads-agent-forge/releases/latest) · [Native Archive und Debian-Pakete](docs/first-workflow.md#release-packages) · [Mitwirken](CONTRIBUTING.md)

*Teil der [Soulsteads-Infrastruktur für Agententeams](https://github.com/soulsteads/soulsteads). Forge funktioniert unabhängig; konfiguriere jeden Workflow und seinen Agenten oder seine anderen Schritte selbst.*

<a id="license"></a>

## Lizenz

Lizenziert unter [Apache-2.0](LICENSE). Das Verzeichnis der Abhängigkeiten findest du in den [Drittanbieter-Lizenzen](THIRD_PARTY_NOTICES.md).

<!-- Soulsteads project concept and direction: Scott Glover (scottgl@gmail.com). -->
