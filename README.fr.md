# Soulsteads Agent Forge

🌐 [English](README.md) · [简体中文](README.zh-CN.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [日本語](README.ja.md) · [Deutsch](README.de.md) · [Bahasa Indonesia](README.id.md) · [Русский](README.ru.md) · [Français](README.fr.md)

Le [README en anglais](README.md) fait foi ; cette traduction peut ne pas intégrer les dernières mises à jour.

<!-- English source: README.md at f10fad150aef1a01b49a3ae4dde4721b686d5b33 (blob 9c6534ae6c0ec835234356f40d1a73589100311f). -->

![Logo d’Agent Forge](assets/masthead.svg)

<p align="center">
  <strong>Transformez le travail récurrent des agents en workflows reproductibles. Consultez les résultats de chaque exécution.</strong>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue" alt="Licence : Apache 2.0" /></a>
  <a href="docs/support.md#requirements"><img src="https://img.shields.io/badge/Rust-1.97%2B-informational?logo=rust" alt="Rust 1.97 ou version ultérieure requis" /></a>
  <a href="docs/support.md#tested-preview-path"><img src="https://img.shields.io/badge/status-early%20preview-yellow" alt="Statut : préversion initiale" /></a>
</p>

<p align="center">
  <a href="#quick-start">Démarrage rapide</a> ·
  <a href="docs/flows.md">Guide des workflows</a> ·
  <a href="docs/operations.md">Exploitation</a> ·
  <a href="docs/recovery.md">Sauvegarde et restauration</a> ·
  <a href="docs/guide.md">Tous les guides</a>
</p>

Forge est une solution open source et auto-hébergée d’automatisation des workflows. Définissez une fois les étapes d’une tâche récurrente, exécutez-la à la demande ou selon un calendrier et consultez l’historique de chaque exécution. Si une étape échoue ou si une action externe produit un résultat incertain, vous disposez d’un historique à examiner plutôt que de repartir de zéro à l’aveugle.

[![Vue Runs d’Agent Forge montrant deux étapes d’exemple terminées et leur rapport final](docs/images/forge-run-steps.png)](docs/images/forge-run-steps.png)

*Exécution d’exemple en deux étapes terminée, capturée dans Forge v0.3.0. [Essayez cette démonstration facultative](docs/first-workflow.md#run-the-optional-example-with-bash) avec une base PostgreSQL distincte et vide.*

**Par exemple :** L’[exemple de revue de PR Rust](examples/rust-pr-review/README.md) enregistre l’identité du patch, les constatations de la revue et la vérification de leurs citations. Une personne décide de la suite à donner au rapport : l’exemple n’approuve ni ne fusionne la PR.

<a id="why-agent-forge"></a>

## Pourquoi Agent Forge ?

Utilisez [Agent Workboard](https://github.com/soulsteads/soulsteads-agent-workboard) pour attribuer les tâches, connaître leurs responsables et examiner les soumissions. Utilisez Forge pour exécuter les étapes d’un processus récurrent et enregistrer le résultat.

- **Définissez le travail une seule fois.** Écrivez un workflow avec des étapes et des entrées explicites. Exécutez-le à la demande ou selon un planning dans le fuseau horaire choisi.
- **Examinez le résultat.** Suivez le déclenchement planifié jusqu’à l’exécution, lisez les sorties des étapes et identifiez les échecs ou effets incertains qui nécessitent une intervention.
- **Utilisez l’interface de votre choix.** Employez le tableau de bord web local ou la CLI, ou intégrez Forge via l’API HTTP authentifiée, MCP sur stdio ou Streamable HTTP MCP facultatif. Tous utilisent les mêmes autorisations de l’acteur.

<a id="what-you-can-do"></a>

### Cas d’usage

**Recevez chaque matin un rapport de préparation à la publication.** Définissez les vérifications pour votre projet, établissez un planning et ouvrez chaque exécution pour consulter le rapport et les étapes correspondantes.

**Examinez un patch Rust avec un processus reproductible.** Utilisez l’agent configuré pour produire des constatations liées aux lignes modifiées, conservez-les avec l’exécution et examinez les limites de la revue avant d’agir.

**Identifiez ce qui s’est arrêté au lieu de recommencer à l’aveugle.** Si une tâche est interrompue, vérifiez d’abord les étapes terminées. Si elle a pu modifier un service externe, vérifiez ce service avant de réessayer. Forge peut indiquer où le résultat est devenu incertain ; il ne peut pas annuler la modification.

**Préversion initiale.** Forge conserve l’historique des workflows dans un home local persistant
et une base PostgreSQL dédiée. Son tableau de bord écoute uniquement sur localhost.

<a id="quick-start"></a>

## Démarrage rapide

Installez la CLI publiée sans cloner ni compiler Forge :

```bash
curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/install.sh | bash
```

Attendez que le programme d’installation affiche `Installed forge` et le tag de la version stable sélectionnée. Vérifiez que le binaire installé indique cette version et ajoutez-le au PATH de ce terminal :

```bash
"$HOME/.soulsteads/bin/soulsteads-forge" --version
export PATH="$HOME/.soulsteads/bin:$PATH"
```

Puis [initialisez et démarrez votre propre espace de travail](docs/install.md#2-set-up-your-home-and-start-forge).
Vous aurez besoin d’une base PostgreSQL dédiée à Forge. La configuration vous fournit un jeton privé d’opérateur pour le tableau de bord. Redémarrez avec le même home
et la même base de données pour conserver votre travail et l’historique des exécutions.

La configuration n’importe ni n’exécute d’exemple, et aucun autre produit Soulsteads
ni compte de modèle n’est nécessaire pour démarrer Forge.

<a name="1-install-and-start-forge"></a><a name="2-run-a-two-step-workflow"></a><a name="3-put-it-on-a-schedule"></a>
<a name="start-with-one-bash-script"></a><a name="manual-setup-from-source"></a>
[Installer et se connecter](docs/install.md) · [Enregistrer un service utilisateur](docs/install.md#install-a-user-service-on-linux) · [Écrire un workflow](docs/flows.md)

<a name="how-forge-works"></a>
[Détails de l’exécution et de la restauration](docs/first-workflow.md#how-forge-works)

## Documentation

| Je souhaite… | Commencer ici |
| --- | --- |
| Comprendre l’exécution, l’état et les limites d’extension de Forge | [Architecture](docs/ARCHITECTURE.md) |
| Créer des workflows, transmettre des paramètres ou examiner les résultats | [Guide des workflows](docs/flows.md) |
| Configurer un identifiant pour une étape précise d’un workflow | [Identifiants des workflows](docs/flows.md#workflow-credentials) |
| Configurer le service, les autorisations de l’acteur, la CLI, l’API ou MCP | [Guide d’exploitation](docs/operations.md) |
| Reprendre après une interruption, sauvegarder un home ou le restaurer | [Sauvegarde et restauration](docs/recovery.md) |
| Connecter un harness d’agent ou étendre Forge | [Harness](docs/harness.md) · [Plugins](docs/plugins.md) · [Compétence d’exploitation de l’agent](skills/forge-operations/SKILL.md) |
| Vérifier les prérequis, valider une compilation ou exporter les sources | [Prérequis et vérification](docs/support.md) · [Instantanés du code source](docs/source-release.md) |

<a name="debian-package"></a><a name="release-packages"></a>
[Télécharger une version](https://github.com/soulsteads/soulsteads-agent-forge/releases/latest) · [Archives natives et paquets Debian](docs/first-workflow.md#release-packages) · [Contribuer](CONTRIBUTING.md)

*Fait partie de [l’infrastructure Soulsteads pour les équipes d’agents](https://github.com/soulsteads/soulsteads). Forge fonctionne indépendamment ; configurez vous-même chaque workflow et son agent ou ses autres étapes.*

<a id="license"></a>

## Licence

Sous licence [Apache-2.0](LICENSE). Consultez les [licences tierces](THIRD_PARTY_NOTICES.md) pour l’inventaire des dépendances.

<!-- Soulsteads project concept and direction: Scott Glover (scottgl@gmail.com). -->
