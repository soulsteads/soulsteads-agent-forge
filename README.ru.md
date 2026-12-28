# Soulsteads Agent Forge

🌐 [English](README.md) · [简体中文](README.zh-CN.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [日本語](README.ja.md) · [Deutsch](README.de.md) · [Bahasa Indonesia](README.id.md) · [Русский](README.ru.md) · [Français](README.fr.md)

[README на английском языке](README.md) является официальным источником; перевод может отставать от обновлений.

<!-- English source: README.md at f10fad150aef1a01b49a3ae4dde4721b686d5b33 (blob 9c6534ae6c0ec835234356f40d1a73589100311f). -->

![Логотип Agent Forge](assets/masthead.svg)

<p align="center">
  <strong>Превратите повторяющуюся работу агентов в воспроизводимые процессы. Просматривайте результат каждого запуска.</strong>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue" alt="Лицензия: Apache 2.0" /></a>
  <a href="docs/support.md#requirements"><img src="https://img.shields.io/badge/Rust-1.97%2B-informational?logo=rust" alt="Требуется Rust 1.97 или новее" /></a>
  <a href="docs/support.md#tested-preview-path"><img src="https://img.shields.io/badge/status-early%20preview-yellow" alt="Статус: ранняя предварительная версия" /></a>
</p>

<p align="center">
  <a href="#quick-start">Быстрый старт</a> ·
  <a href="docs/flows.md">Руководство по рабочим процессам</a> ·
  <a href="docs/operations.md">Эксплуатация</a> ·
  <a href="docs/recovery.md">Резервное копирование и восстановление</a> ·
  <a href="docs/guide.md">Все руководства</a>
</p>

Forge — это система автоматизации рабочих процессов с открытым исходным кодом, которую вы размещаете самостоятельно. Один раз задайте шаги повторяющейся задачи, запускайте её по запросу или по расписанию и изучайте запись каждого запуска. Если шаг завершается с ошибкой или результат внешнего действия неясен, можно изучить запись, а не начинать вслепую заново.

[![Представление Runs в Agent Forge с двумя завершёнными шагами примера и итоговым отчётом](docs/images/forge-run-steps.png)](docs/images/forge-run-steps.png)

*Завершённый пример из двух шагов, снимок сделан в Forge v0.3.0. [Попробуйте эту необязательную демонстрацию](docs/first-workflow.md#run-the-optional-example-with-bash) с отдельной пустой базой данных PostgreSQL.*

**Например:** [Пример ревью PR на Rust](examples/rust-pr-review/README.md) записывает идентификатор патча, замечания ревью и результаты проверки их ссылок. Человек решает, что делать с отчётом: пример не одобряет и не сливает PR.

<a id="why-agent-forge"></a>

## Зачем Agent Forge?

Используйте [Agent Workboard](https://github.com/soulsteads/soulsteads-agent-workboard), чтобы назначать задачи, видеть ответственных и проверять представленные результаты. Используйте Forge для выполнения шагов повторяющегося процесса и записи результата.

- **Определите работу один раз.** Опишите рабочий процесс с явными шагами и входными данными. Запускайте его по требованию или по расписанию в выбранном часовом поясе.
- **Изучайте результат.** Проследите от срабатывания расписания до запуска, прочитайте вывод шагов и найдите ошибки или неопределённые последствия, требующие внимания.
- **Работайте через удобный интерфейс.** Используйте локальную веб-панель или CLI либо интеграцию через HTTP API с аутентификацией, stdio MCP или необязательный Streamable HTTP MCP. Все используют одинаковые разрешения субъекта.

<a id="what-you-can-do"></a>

### Что можно делать

**Получайте каждое утро отчёт о готовности к релизу.** Определите, что проверять в своём проекте, задайте расписание и открывайте каждый запуск, чтобы просмотреть отчёт и лежащие в его основе шаги.

**Проверяйте патч Rust по воспроизводимому процессу.** Используйте настроенного агента для формирования замечаний, привязанных к изменённым строкам, сохраняйте их вместе с запуском и изучайте ограничения ревью перед принятием решений.

**Выясните, что остановилось, вместо того чтобы начинать вслепую.** При прерывании работы сначала проверьте завершённые шаги. Если работа могла что-либо изменить во внешнем сервисе, проверьте этот сервис перед повторной попыткой. Forge может показать, с какого места результат стал неопределённым; отменить изменение он не может.

**Ранняя предварительная версия.** Forge хранит историю рабочих процессов в постоянном локальном home
и отдельной базе данных PostgreSQL. Веб-панель принимает подключения только на localhost.

<a id="quick-start"></a>

## Быстрый старт

Установите опубликованную CLI без клонирования и сборки Forge:

```bash
curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/install.sh | bash
```

Продолжайте только после сообщения установщика `Installed forge` и тега выбранного стабильного релиза. Убедитесь, что установленный исполняемый файл сообщает эту версию, и добавьте его в PATH этого терминала:

```bash
"$HOME/.soulsteads/bin/soulsteads-forge" --version
export PATH="$HOME/.soulsteads/bin:$PATH"
```

Затем [инициализируйте и запустите собственную рабочую область](docs/install.md#2-set-up-your-home-and-start-forge).
Понадобится выделенная для Forge база данных PostgreSQL. При настройке выдаётся закрытый токен оператора для веб-панели. При перезапуске используйте тот же home
и ту же базу для сохранения работы и истории запусков.

Настройка не импортирует и не запускает примеры. Для запуска Forge не нужен другой продукт Soulsteads
или учётная запись модели.

<a name="1-install-and-start-forge"></a><a name="2-run-a-two-step-workflow"></a><a name="3-put-it-on-a-schedule"></a>
<a name="start-with-one-bash-script"></a><a name="manual-setup-from-source"></a>
[Установка и вход](docs/install.md) · [Регистрация пользовательской службы](docs/install.md#install-a-user-service-on-linux) · [Создание рабочего процесса](docs/flows.md)

<a name="how-forge-works"></a>
[Подробности выполнения и восстановления](docs/first-workflow.md#how-forge-works)

<a id="documentation"></a>

## Документация

| Я хочу… | Начать здесь |
| --- | --- |
| Понять выполнение, состояние и границы расширения Forge | [Архитектура](docs/ARCHITECTURE.md) |
| Создавать рабочие процессы, передавать параметры или изучать результаты | [Руководство по рабочим процессам](docs/flows.md) |
| Настроить учётные данные для конкретного шага | [Учётные данные рабочих процессов](docs/flows.md#workflow-credentials) |
| Настроить службу, разрешения субъекта, CLI, API или MCP | [Руководство по эксплуатации](docs/operations.md) |
| Восстановиться после прерывания, создать резервную копию home или восстановить его | [Резервное копирование и восстановление](docs/recovery.md) |
| Подключить harness агента или расширить Forge | [Harness](docs/harness.md) · [Плагины](docs/plugins.md) · [Навык эксплуатации для агента](skills/forge-operations/SKILL.md) |
| Проверить требования, сборку или экспортировать исходный код | [Требования и проверка](docs/support.md) · [Снимки исходного кода](docs/source-release.md) |

<a name="debian-package"></a><a name="release-packages"></a>
[Скачать релиз](https://github.com/soulsteads/soulsteads-agent-forge/releases/latest) · [Нативные архивы и пакеты Debian](docs/first-workflow.md#release-packages) · [Участие в проекте](CONTRIBUTING.md)

*Часть [инфраструктуры Soulsteads для команд агентов](https://github.com/soulsteads/soulsteads). Forge работает самостоятельно; настройте каждый рабочий процесс и его агент или другие шаги сами.*

<a id="license"></a>

## Лицензия

Распространяется по лицензии [Apache-2.0](LICENSE). Перечень зависимостей см. в [сторонних лицензиях](THIRD_PARTY_NOTICES.md).

<!-- Soulsteads project concept and direction: Scott Glover (scottgl@gmail.com). -->
