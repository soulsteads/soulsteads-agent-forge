# Soulsteads Agent Forge

🌐 [English](README.md) · [简体中文](README.zh-CN.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [日本語](README.ja.md) · [Deutsch](README.de.md) · [Bahasa Indonesia](README.id.md) · [Русский](README.ru.md) · [Français](README.fr.md)

[英語版 README](README.md) が正式な参照先です。翻訳への更新反映が遅れることがあります。

<!-- English source: README.md at f10fad150aef1a01b49a3ae4dde4721b686d5b33 (blob 9c6534ae6c0ec835234356f40d1a73589100311f). -->

![Agent Forge の製品ロゴ](assets/masthead.svg)

<p align="center">
  <strong>エージェントの定期作業を繰り返し実行できるワークフローに。実行ごとの結果を確認できます。</strong>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue" alt="ライセンス：Apache 2.0" /></a>
  <a href="docs/support.md#requirements"><img src="https://img.shields.io/badge/Rust-1.97%2B-informational?logo=rust" alt="Rust 1.97 以降が必要" /></a>
  <a href="docs/support.md#tested-preview-path"><img src="https://img.shields.io/badge/status-early%20preview-yellow" alt="ステータス：初期プレビュー" /></a>
</p>

<p align="center">
  <a href="#quick-start">クイックスタート</a> ·
  <a href="docs/flows.md">ワークフローガイド</a> ·
  <a href="docs/operations.md">運用</a> ·
  <a href="docs/recovery.md">バックアップと復旧</a> ·
  <a href="docs/guide.md">すべてのガイド</a>
</p>

Forge はオープンソースのセルフホスト型ワークフロー自動化ツールです。定期作業の手順を一度定義し、オンデマンドまたはスケジュールで実行して、各実行の記録を確認できます。手順が失敗したり、外部操作の結果が不確かになったりした場合も、手探りで最初からやり直すのではなく、記録を調べられます。

[![完了した二つのサンプルステップと最終レポートを表示する Agent Forge の Runs ビュー](docs/images/forge-run-steps.png)](docs/images/forge-run-steps.png)

*Forge v0.3.0 で撮影した、二つのステップが完了したサンプル実行です。別の空の PostgreSQL データベースを使って[任意のデモを試す](docs/first-workflow.md#run-the-optional-example-with-bash)ことができます。*

**例えば：** [Rust PR レビューのサンプル](examples/rust-pr-review/README.md)では、パッチの識別情報、レビューの指摘事項、引用箇所の検証結果を記録します。レポートにどう対応するかは人が判断します。サンプルは PR を承認もマージもしません。

<a id="why-agent-forge"></a>

## Agent Forge を選ぶ理由

[Agent Workboard](https://github.com/soulsteads/soulsteads-agent-workboard) は、タスクの割り当て、担当者の確認、提出物のレビューに使用します。Forge は定期的なプロセスの手順を実行し、結果を記録するために使用します。

- **作業を一度だけ定義する。** 明確なステップと入力を持つワークフローを記述します。必要なときに実行するか、選択したタイムゾーンでスケジュールを設定します。
- **結果を確認する。** スケジュールの発生から該当の実行を追跡し、ステップの出力を読んで、対応が必要な失敗や不確実な影響の箇所を見つけます。
- **好みのインターフェースで操作する。** ローカル Web ダッシュボードや CLI を使用するか、認証付き HTTP API、stdio MCP、または任意の Streamable HTTP MCP で連携します。いずれも同じアクター権限を使用します。

<a id="what-you-can-do"></a>

### 活用例

**毎朝リリース準備状況のレポートを受け取る。** 自分のプロジェクトで確認する項目を定義し、スケジュールを設定します。各実行を開いてレポートとその根拠となるステップを確認できます。

**再現可能な手順で Rust パッチをレビューする。** 設定したエージェントで変更行に基づく指摘を生成し、実行記録とともに保存して、対応前にレビューの制約を確認してください。

**やみくもにやり直さず、どこで止まったかを調べる。** 作業が中断されたら、先に完了済みのステップを確認してください。外部サービスに変更を加えた可能性がある場合、再試行前にそのサービスを確認します。Forge はどこから結果が不確実になったかを示せますが、変更を元に戻すことはできません。

**初期プレビュー。** Forge はワークフロー履歴を永続化されたローカル home
と専用 PostgreSQL データベースに保存します。ダッシュボードは localhost のみで待ち受けます。

<a id="quick-start"></a>

## クイックスタート

Forge をクローンまたはビルドせず、公開済みの CLI をインストールします。

```bash
curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/install.sh | bash
```

インストーラーに `Installed forge` と選択された安定版リリースタグが表示されてから続行してください。インストールされた実行ファイルがそのバージョンを報告することを確認し、このターミナルの PATH に追加します。

```bash
"$HOME/.soulsteads/bin/soulsteads-forge" --version
export PATH="$HOME/.soulsteads/bin:$PATH"
```

次に、[自分のワークスペースを初期化して起動](docs/install.md#2-set-up-your-home-and-start-forge)します。
Forge 専用の PostgreSQL データベースが必要です。セットアップ時にダッシュボード用の非公開オペレータートークンが発行されます。作業内容と実行履歴を維持するため、再起動時は同じ home
とデータベースを使用してください。

セットアップはサンプルのインポートや実行を行いません。Forge を起動するために他の Soulsteads 製品
やモデルアカウントは必要ありません。

<a name="1-install-and-start-forge"></a><a name="2-run-a-two-step-workflow"></a><a name="3-put-it-on-a-schedule"></a>
<a name="start-with-one-bash-script"></a><a name="manual-setup-from-source"></a>
[インストールとログイン](docs/install.md) · [ユーザーサービスの登録](docs/install.md#install-a-user-service-on-linux) · [ワークフローの記述](docs/flows.md)

<a name="how-forge-works"></a>
[実行と復旧の詳細](docs/first-workflow.md#how-forge-works)

<a id="documentation"></a>

## ドキュメント

| 目的 | 参照先 |
| --- | --- |
| Forge の実行、状態、拡張の境界を理解する | [アーキテクチャ](docs/ARCHITECTURE.md) |
| ワークフローを作成し、パラメーターを渡し、結果を確認する | [ワークフローガイド](docs/flows.md) |
| ワークフローの特定ステップに認証情報を設定する | [ワークフローの認証情報](docs/flows.md#workflow-credentials) |
| サービス、アクター権限、CLI、API、MCP を設定する | [運用ガイド](docs/operations.md) |
| 中断から復旧し、home をバックアップまたは復元する | [バックアップと復旧](docs/recovery.md) |
| エージェント harness を接続する、または Forge を拡張する | [Harness](docs/harness.md) · [プラグイン](docs/plugins.md) · [エージェント運用スキル](skills/forge-operations/SKILL.md) |
| 要件確認、ビルドの検証、ソースのエクスポートを行う | [要件と検証](docs/support.md) · [ソーススナップショット](docs/source-release.md) |

<a name="debian-package"></a><a name="release-packages"></a>
[リリースをダウンロード](https://github.com/soulsteads/soulsteads-agent-forge/releases/latest) · [ネイティブアーカイブと Debian パッケージ](docs/first-workflow.md#release-packages) · [コントリビューション](CONTRIBUTING.md)

*[Soulsteads のエージェントチーム向け基盤](https://github.com/soulsteads/soulsteads)の一部です。Forge は単独で動作します。各ワークフローとエージェントやその他の手順は自分で設定してください。*

<a id="license"></a>

## ライセンス

[Apache-2.0](LICENSE) ライセンスで提供されます。依存関係の一覧は[第三者ライセンス](THIRD_PARTY_NOTICES.md)を参照してください。

<!-- Soulsteads project concept and direction: Scott Glover (scottgl@gmail.com). -->
