// The CLI dispatch future includes the native server and scheduler futures.
#![recursion_limit = "256"]

use agent_forge::operations::{
    Approvals, Backups, Definitions, Operation, Plugins, Providers, Queues, Runners, Runs,
    Schedules, Service, Settings, Skills, Subagents, Work,
};
use clap::{Parser, Subcommand};
use std::{net::IpAddr, path::PathBuf};
#[derive(Parser)]
#[command(
    name = "soulsteads-forge",
    version,
    about = "Run and inspect repeatable agent workflows on your own machine.",
    after_help = "Guides: https://github.com/soulsteads/soulsteads-agent-forge/blob/main/docs/guide.md"
)]
struct Cli {
    /// Forge home. Default: FORGE_HOME, then ~/.soulsteads/forge.
    #[arg(long, global = true)]
    home: Option<PathBuf>,
    /// Service URL. Default: FORGE_URL, then the home's config.json `server` section.
    #[arg(long, global = true)]
    url: Option<String>,
    /// PostgreSQL URL for serve, backup and restore. Prefer FORGE_DATABASE_URL or
    /// config.json `database.url_env`: command-line values are visible to other users.
    #[arg(long, global = true)]
    database_url: Option<String>,
    #[arg(long, global = true, default_value = "FORGE_TOKEN")]
    token_env: String,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    Init,
    /// Import local plugin images and retrieve run evidence.
    Images {
        #[command(subcommand)]
        command: agent_forge::images::Images,
    },
    /// Open the independently installed Forge desktop app.
    App {
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
        port: Option<u16>,
        /// Open a fresh installation's private enrollment launcher.
        #[arg(long)]
        open_setup: Option<PathBuf>,
    },
    /// Start a new local Forge home and register the first browser owner.
    Setup {
        /// Local dashboard port.
        #[arg(long)]
        port: Option<u16>,
        /// Enter a one-time code from a private terminal instead of opening the launcher.
        #[arg(long)]
        require_setup_code: bool,
    },
    Skill,
    /// Read-only diagnosis of config, database, runners, plugins, definitions, lost runs and
    /// authority gaps. Uses the running service; with it stopped runs the offline subset.
    Doctor {
        #[arg(long)]
        json: bool,
        /// Skip the service and run only the checks that need the home and the database.
        #[arg(long)]
        offline: bool,
    },
    /// Export and import work and schedule definitions as JSON.
    Definitions {
        #[command(subcommand)]
        command: Definitions,
    },
    /// Preview or install a Linux systemd user or system service.
    Service {
        #[command(subcommand)]
        command: Service,
    },
    /// Health, upcoming work and recent failures.
    Overview,
    /// Active and recent agent (harness/ACP) runs by runner.
    Agents {
        #[arg(long)]
        limit: Option<i64>,
    },
    /// Durable approval requests: list, approve, reject.
    Approvals {
        #[command(subcommand)]
        command: Approvals,
    },
    /// Subagents: spawn, poll, list and cancel harness runs on operator-approved runner profiles.
    Subagents {
        #[command(subcommand)]
        command: Subagents,
    },
    /// Read-only catalog of skills compiled into this build.
    Skills {
        #[command(subcommand)]
        command: Skills,
    },
    /// Effective settings with sources; save config.json-backed values.
    Settings {
        #[command(subcommand)]
        command: Settings,
    },
    /// Review and manage optional portable settings storage for this Forge home.
    Storage(agent_forge::settings_storage::StorageArgs),
    /// Review a saved DBOS queue capacity change with the Forge home stopped and drained.
    QueuePolicy(agent_forge::dbos::queue_policy::Args),
    /// Model aliases and runner profiles: saved versus running; validated edits.
    Providers {
        #[command(subcommand)]
        command: Providers,
    },
    /// Online backups through the service (restore stays the offline `restore` command).
    Backups {
        #[command(subcommand)]
        command: Backups,
    },
    Serve {
        /// Disable dashboard pages and assets while retaining the HTTP and MCP APIs.
        #[arg(long, conflicts_with = "enroll_browser_owner")]
        no_web_ui: bool,
        /// Issue a one-time browser owner enrollment code for this configured actor.
        /// Requires an interactive foreground terminal; cannot replace an existing account.
        #[arg(long)]
        enroll_browser_owner: Option<String>,
        /// Loopback address. Default: FORGE_HOST, then config.json `server.host`.
        #[arg(long)]
        host: Option<IpAddr>,
        /// Port. Default: FORGE_PORT, then config.json `server.port`.
        #[arg(long)]
        port: Option<u16>,
    },
    Mcp,
    Snapshot,
    Work {
        #[command(subcommand)]
        command: Work,
    },
    /// Author, inspect and run multi-step workflows (human-readable; --json for stable results).
    Workflows {
        #[command(subcommand)]
        command: agent_forge::Workflows,
    },
    Runs {
        #[command(subcommand)]
        command: Runs,
    },
    Schedules {
        #[command(subcommand)]
        command: Schedules,
    },
    /// Native DBOS queue capacity, waiting and running work, and why work waits.
    Queues {
        #[command(subcommand)]
        command: Queues,
    },
    Plugins {
        #[command(subcommand)]
        command: Plugins,
    },
    Runners {
        #[command(subcommand)]
        command: Runners,
    },
    Backup {
        destination: PathBuf,
    },
    Restore {
        source: PathBuf,
    },
}
#[tokio::main(worker_threads = 2)]
async fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    let result = run(cli).await;
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            if let Some(status) = error.downcast_ref::<agent_forge::client::ExitStatus>() {
                return std::process::ExitCode::from(status.0);
            }
            if let Some(refusal) = error.downcast_ref::<agent_forge::backup::RestoreRefusal>() {
                eprintln!("{refusal}");
                return std::process::ExitCode::FAILURE;
            }
            if let Some(storage) = error.downcast_ref::<agent_forge::settings_storage::Error>() {
                eprintln!("{storage}");
                return std::process::ExitCode::FAILURE;
            }
            let denied = error
                .downcast_ref::<agent_forge::core::Denied>()
                .map(|_| error.to_string());
            let message = if let Some(text) = &denied {
                text.as_str()
            } else if let Some(e) = error.downcast_ref::<agent_forge::client::ClientError>() {
                &e.0
            } else if let Some(e) = error.downcast_ref::<agent_forge::core::Invalid>() {
                e.0
            } else if let Some(e) = error.downcast_ref::<agent_forge::settings::ConfigError>() {
                &e.0
            } else if let Some(
                agent_forge::dbos::Error::Config(e) | agent_forge::dbos::Error::Home(e),
            ) = error.downcast_ref::<agent_forge::dbos::Error>()
            {
                e
            } else if matches!(
                error.downcast_ref::<agent_forge::dbos::Error>(),
                Some(agent_forge::dbos::Error::BootstrapTimeout)
            ) {
                "Forge timed out preparing PostgreSQL. Check the database with doctor --offline and review database.connect_timeout_seconds."
            } else {
                "Operation failed: check explicit configuration, active home ownership, database connectivity and recovery markers"
            };
            eprintln!("{message}");
            std::process::ExitCode::FAILURE
        }
    }
}
async fn run(cli: Cli) -> anyhow::Result<()> {
    use agent_forge::settings::{self, Overrides, Settings};
    let overrides = Overrides {
        database_url: cli.database_url.clone(),
        host: None,
        port: None,
        url: cli.url.clone(),
    };
    let env = &settings::process_env;
    // Client commands only need the service URL.
    let client_url = || -> anyhow::Result<String> {
        let home = settings::resolve_home(cli.home.clone(), env)?;
        settings::client_url(&home, &overrides, env)
    };
    let command = match cli.command {
        Command::Images { command } => {
            let home = settings::resolve_home(cli.home.clone(), env)?;
            return command.execute(&home, client_url, &cli.token_env).await;
        }
        Command::App { port, open_setup } => {
            let home = settings::resolve_home(cli.home.clone(), env).ok();
            let pending = if let Some(path) = open_setup.as_deref() {
                path.parent()
                    .and_then(agent_forge::server::pending_setup_app)
                    .filter(|(_, candidate)| candidate == path)
            } else {
                home.as_deref()
                    .and_then(agent_forge::server::pending_setup_app)
            };
            let port = product_app::preferred_port("forge", port)
                .map_err(|error| settings::ConfigError(error.to_string()))?
                .or_else(|| pending.as_ref().map(|(port, _)| *port))
                .or_else(|| {
                    let endpoint = settings::client_url(home.as_deref()?, &overrides, env).ok()?;
                    let uri: axum::http::Uri = endpoint.parse().ok()?;
                    if uri.scheme_str() == Some("http") && uri.host() == Some("127.0.0.1") {
                        uri.port_u16()
                            .filter(|port| *port != settings::DEFAULT_PORT)
                    } else {
                        None
                    }
                });
            let open_setup = open_setup.or_else(|| {
                pending
                    .filter(|(setup_port, _)| Some(*setup_port) == port)
                    .map(|(_, path)| path)
            });
            return product_app::launch("forge", port, open_setup.as_deref())
                .map_err(|error| settings::ConfigError(error.to_string()).into());
        }
        Command::Mcp => {
            let url = client_url()?;
            return agent_forge::mcp::serve(url, cli.token_env).await;
        }
        Command::Snapshot => {
            return Operation::Snapshot
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Overview => {
            return Operation::Overview
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Agents { limit } => {
            return Operation::Agents { limit }
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Approvals { command } => {
            return Operation::Approvals(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Subagents { command } => {
            return Operation::Subagents(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Skills { command } => {
            return Operation::Skills(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Settings { command } => {
            return Operation::Settings(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Storage(args) => {
            let home = settings::resolve_home(cli.home, env)?;
            return agent_forge::settings_storage::cli(&home, args).await;
        }
        Command::Providers { command } => {
            return Operation::Providers(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Backups { command } => {
            return Operation::Backups(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Work { command } => {
            return Operation::Work(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Workflows { command } => {
            return Operation::Workflows(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Runs { command } => {
            return Operation::Runs(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Schedules { command } => {
            return Operation::Schedules(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Queues { command } => {
            return Operation::Queues(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Definitions { command } => {
            return Operation::Definitions(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Runners { command } => {
            return Operation::Runners(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        Command::Plugins {
            command:
                Plugins::Check {
                    source,
                    offline: true,
                    ..
                },
        } => {
            let result = agent_forge::plugin_registry::check_package(&source).map_err(|e| {
                agent_forge::client::ClientError(format!(
                    "Package check failed: {}",
                    e.to_string().escape_default()
                ))
            })?;
            println!("{}", serde_json::to_string_pretty(&result)?);
            return Ok(());
        }
        Command::Plugins { command } => {
            return Operation::Plugins(command)
                .execute(&client_url()?, &cli.token_env)
                .await;
        }
        other => other,
    };
    let home = settings::resolve_home(cli.home.clone(), env)?;
    match command {
        Command::Doctor { json, offline } => {
            let url = client_url()?;
            agent_forge::doctor::cli(home, overrides, url, &cli.token_env, json, offline).await
        }
        Command::Service { command } => {
            let control = |action, options: agent_forge::operations::ServiceControl| {
                agent_forge::service_unit::control_user(
                    action,
                    options.name.as_deref(),
                    &home,
                    options.json,
                )
                .map(|output| println!("{}", output.trim_end()))
            };
            let (action, name, env_file, start, scope) = match command {
                Service::Preview {
                    scope,
                    name,
                    env_file,
                } => ("preview", name, env_file, false, scope),
                Service::Install {
                    scope,
                    name,
                    env_file,
                    start,
                } => ("install", name, env_file, start, scope),
                Service::Uninstall { yes, name, json } => {
                    if !yes {
                        return Err(settings::ConfigError(
                            "Pass --yes to uninstall the Forge user service.".into(),
                        )
                        .into());
                    }
                    return control(
                        "uninstall",
                        agent_forge::operations::ServiceControl { name, json },
                    );
                }
                Service::Status { name, json } if json || cfg!(target_os = "macos") => {
                    return control(
                        "status",
                        agent_forge::operations::ServiceControl { name, json },
                    );
                }
                Service::Status { name, .. } => ("status", name, None, false, Default::default()),
                Service::Start(options) => return control("start", options),
                Service::Stop(options) => return control("stop", options),
                Service::Restart(options) => return control("restart", options),
                Service::Enable(options) => return control("enable", options),
                Service::Disable(options) => return control("disable", options),
            };
            if !scope.system && scope.run_as.is_some() {
                return Err(agent_forge::settings::ConfigError(
                    "--run-as requires --system".into(),
                )
                .into());
            }
            let result = if scope.system {
                let system_home = cli
                    .home
                    .as_deref()
                    .filter(|path| path.is_absolute())
                    .ok_or_else(|| {
                        settings::ConfigError(
                            "--system requires an explicit absolute --home path".into(),
                        )
                    })?;
                if cli.database_url.is_some() || cli.url.is_some() {
                    return Err(settings::ConfigError(
                        "system service settings come from the home and optional --env-file, not --url or --database-url".into(),
                    ).into());
                }
                let run_as = scope.run_as.as_deref().ok_or_else(|| {
                    settings::ConfigError("--system requires --run-as USER".into())
                })?;
                let exe = std::env::current_exe()?;
                agent_forge::service_unit::run_system(
                    action,
                    system_home,
                    &exe,
                    agent_forge::service_unit::SystemRequest {
                        name: name.as_deref(),
                        env_file: env_file.as_deref(),
                        run_as,
                        start,
                    },
                )?
            } else {
                let policy = agent_forge::core::load_policy(&home)?;
                let resolved = Settings::resolve(home, &policy, &overrides, env)?;
                if cfg!(target_os = "macos") {
                    agent_forge::service_unit::install_launch_agent(
                        action,
                        &resolved,
                        &policy,
                        name.as_deref(),
                        env_file.as_deref(),
                        start,
                    )?
                } else {
                    agent_forge::service_unit::run(
                        action,
                        &resolved,
                        &policy,
                        agent_forge::service_unit::Request {
                            name: name.as_deref(),
                            env_file: env_file.as_deref(),
                            start,
                        },
                        agent_forge::settings::systemd_user_dir(env)?,
                    )
                    .await?
                }
            };
            if action == "preview" {
                print!("{}", result["text"].as_str().unwrap_or(""));
            } else {
                println!("{}", serde_json::to_string_pretty(&result)?);
            }
            Ok(())
        }
        Command::Skill => {
            print!("{}", agent_forge::skills::operating_skill());
            Ok(())
        }
        Command::Init => {
            agent_forge::core::init(&home)?;
            println!("Forge home initialized; keep config.json private");
            Ok(())
        }
        Command::Setup {
            port,
            require_setup_code,
        } => {
            let local_only = ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
                .iter()
                .all(|key| std::env::var_os(key).is_none());
            let require_setup_code = require_setup_code || !local_only;
            if require_setup_code {
                use std::io::IsTerminal;
                anyhow::ensure!(
                    std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
                    "Manual owner setup requires a private interactive terminal."
                );
            }
            anyhow::ensure!(
                port.is_none_or(|port| port == 0 || port >= 1024),
                "Choose a port of at least 1024."
            );
            let config = overrides
                .database_url
                .as_deref()
                .map(str::to_owned)
                .or_else(|| std::env::var("FORGE_DATABASE_URL").ok())
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "Set FORGE_DATABASE_URL to an empty dedicated local PostgreSQL database."
                    )
                })?;
            agent_forge::server::prepare_fresh_home(&home, &config, port).await?;
            let policy = agent_forge::core::load_policy(&home)?;
            let overrides = Overrides {
                host: Some(std::net::Ipv4Addr::LOCALHOST.into()),
                port,
                ..overrides
            };
            let settings = Settings::resolve(home, &policy, &overrides, env)?;
            if require_setup_code {
                agent_forge::server::serve_with_browser_owner(
                    settings,
                    policy,
                    Some("operator".into()),
                )
                .await
            } else {
                agent_forge::server::serve_fresh_local(settings, policy).await
            }
        }
        Command::Serve {
            host,
            port,
            enroll_browser_owner,
            no_web_ui,
        } => {
            let web_ui = if no_web_ui {
                false
            } else {
                match std::env::var("SOULSTEADS_WEB_UI").as_deref() {
                    Ok("true" | "1") | Err(std::env::VarError::NotPresent) => true,
                    Ok("false" | "0") => false,
                    _ => {
                        return Err(agent_forge::settings::ConfigError(
                            "SOULSTEADS_WEB_UI must be true, false, 1, or 0".into(),
                        )
                        .into());
                    }
                }
            };
            let policy = agent_forge::core::load_policy(&home)?;
            let overrides = Overrides {
                host,
                port,
                ..overrides
            };
            let settings = Settings::resolve(home, &policy, &overrides, env)?;
            agent_forge::server::serve_with_browser_owner_ui(
                settings,
                policy,
                enroll_browser_owner,
                web_ui,
            )
            .await
        }
        Command::QueuePolicy(args) => {
            agent_forge::dbos::queue_policy::run(&home, &overrides, env, args).await
        }
        Command::Backup { destination } => {
            let policy = agent_forge::core::load_policy(&home)?;
            let settings = Settings::resolve(home, &policy, &overrides, env)?;
            agent_forge::backup::backup(settings, std::path::absolute(destination)?).await
        }
        Command::Restore { source } => {
            agent_forge::backup::restore(home, std::path::absolute(source)?, &overrides, env).await
        }
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn operational_arguments_require_intent_and_preserve_mcp() {
        for args in [
            vec!["soulsteads-forge", "work", "run", "w"],
            vec![
                "soulsteads-forge",
                "schedules",
                "create",
                "s",
                "--work-id",
                "w",
                "--cron",
                "* * * * *",
            ],
            vec![
                "soulsteads-forge",
                "runs",
                "reconcile",
                "r",
                "--decision",
                "not-applied",
                "--note",
                "evidence",
            ],
            vec!["soulsteads-forge", "--token", "secret", "snapshot"],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
        let parsed = Cli::try_parse_from([
            "soulsteads-forge",
            "mcp",
            "--url",
            "http://127.0.0.1:8110",
            "--token-env",
            "CUSTOM_TOKEN",
        ])
        .unwrap();
        assert_eq!(parsed.token_env, "CUSTOM_TOKEN");
        assert!(matches!(parsed.command, Command::Mcp));
        let parsed = Cli::try_parse_from([
            "soulsteads-forge",
            "runs",
            "reconcile",
            "r",
            "--decision",
            "not-applied",
            "--note",
            "provider proof",
            "--settled",
        ])
        .unwrap();
        assert!(matches!(
            parsed.command,
            Command::Runs {
                command: Runs::Reconcile { settled: true, .. }
            }
        ));
        let parsed = Cli::try_parse_from([
            "soulsteads-forge",
            "work",
            "register",
            "w",
            "--definition",
            "-",
            "--url",
            "http://127.0.0.1:19100",
        ])
        .unwrap();
        assert_eq!(parsed.url.as_deref(), Some("http://127.0.0.1:19100"));
    }

    #[test]
    fn plugins_run_passes_everything_after_the_command_through() {
        let parsed = Cli::try_parse_from([
            "soulsteads-forge",
            "plugins",
            "run",
            "demo",
            "hello",
            "--flag",
            "-x",
            "value",
        ])
        .unwrap();
        let Command::Plugins {
            command: Plugins::Run { id, command },
        } = parsed.command
        else {
            panic!("expected plugins run");
        };
        assert_eq!(id, "demo");
        assert_eq!(command, ["hello", "--flag", "-x", "value"]);
        assert!(Cli::try_parse_from(["soulsteads-forge", "plugins", "run", "demo"]).is_err());
        assert!(Cli::try_parse_from(["soulsteads-forge", "plugins", "install"]).is_err());
        assert!(Cli::try_parse_from(["soulsteads-forge", "plugins", "enable", "demo"]).is_ok());
    }

    #[test]
    fn parity_commands_parse_and_conflicting_flags_are_refused() {
        let ok = |args: &[&str]| {
            let mut v = vec!["soulsteads-forge"];
            v.extend_from_slice(args);
            Cli::try_parse_from(v)
        };
        assert!(matches!(
            ok(&["doctor", "--json", "--offline"]).unwrap().command,
            Command::Doctor {
                json: true,
                offline: true
            }
        ));
        assert!(matches!(
            ok(&["runners", "test", "codex"]).unwrap().command,
            Command::Runners {
                command: Runners::Test { .. }
            }
        ));
        assert!(matches!(
            ok(&["definitions", "import", "f.json", "--replace", "--dry-run"])
                .unwrap()
                .command,
            Command::Definitions {
                command: Definitions::Import {
                    replace: true,
                    dry_run: true,
                    ..
                }
            }
        ));
        let edit = ok(&[
            "schedules",
            "edit",
            "s",
            "--cron",
            "0 9 * * *",
            "--tz",
            "America/Chicago",
            "--tag",
            "a",
            "--tag",
            "b",
            "--disable",
        ])
        .unwrap();
        let Command::Schedules {
            command:
                Schedules::Edit {
                    tags,
                    disable,
                    enable,
                    ..
                },
        } = edit.command
        else {
            panic!("expected schedules edit");
        };
        assert_eq!(
            (tags, disable, enable),
            (vec!["a".into(), "b".into()], true, false)
        );
        assert!(ok(&["schedules", "edit", "s", "--enable", "--disable"]).is_err());
        assert!(ok(&["schedules", "edit", "s", "--tag", "a", "--clear-tags"]).is_err());
        assert!(
            ok(&[
                "schedules",
                "edit",
                "s",
                "--params",
                "p.json",
                "--clear-params"
            ])
            .is_err()
        );
        assert!(ok(&["schedules", "status", "--tag", "nightly"]).is_ok());
        assert!(
            ok(&[
                "service",
                "install",
                "--name",
                "forge-x",
                "--env-file",
                "e",
                "--start"
            ])
            .is_ok()
        );
        assert!(ok(&["service", "uninstall"]).is_ok());
        let system = Cli::try_parse_from([
            "soulsteads-forge",
            "service",
            "preview",
            "--system",
            "--run-as",
            "forge-service",
        ]);
        if let Err(error) = system {
            panic!("system preview arguments should parse: {error}");
        }
        assert!(
            Cli::try_parse_from([
                "soulsteads-forge",
                "service",
                "preview",
                "--user",
                "--system",
            ])
            .is_err()
        );
    }
}
#[rustfmt::skip]
#[path = "../vendor/soulsteads-platform/product_app.rs"]
mod product_app;
