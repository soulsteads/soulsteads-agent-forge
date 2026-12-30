//! Download only the selected plugin from one immutable GitHub tree. No checkout,
//! archive extraction, build commands, arbitrary origins or redirects.
use super::{MAX_DEPTH, MAX_FILE_BYTES, MAX_FILES, MAX_TREE_BYTES, PluginError, refuse};
use crate::plugin_manifest::{MANIFEST_FILE, MAX_MANIFEST_BYTES, safe_relative_path};
use anyhow::Result;
use serde::Deserialize;
use std::{os::unix::fs::PermissionsExt, time::Duration};

pub(super) struct Download {
    pub directory: tempfile::TempDir,
    pub commit: String,
    pub package: String,
}

struct Source {
    repo: String,
    reference: String,
    package: String,
}

fn component(value: &str) -> bool {
    !matches!(value, "" | "." | "..")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn parse(url: &str, path: Option<&str>) -> Result<Source> {
    let bad = || {
        PluginError("expected https://github.com/OWNER/REPO or a GitHub tree link without credentials, query or fragment".into())
    };
    let url = url.strip_prefix("https://github.com/").ok_or_else(bad)?;
    let parts: Vec<_> = url.strip_suffix('/').unwrap_or(url).split('/').collect();
    if url.len() > 4096 || parts.len() < 2 || !parts.iter().all(|p| component(p)) {
        return Err(bad().into());
    }
    let repo = parts[1].strip_suffix(".git").unwrap_or(parts[1]);
    if !component(repo)
        || !parts[0].eq_ignore_ascii_case("soulsteads")
        || !repo.eq_ignore_ascii_case("soulsteads-forge-plugins")
    {
        return refuse(
            "GitHub packages must come from the official Soulsteads Forge Plugins repository",
        );
    }
    let (reference, mut package) = match &parts[2..] {
        [] => ("HEAD", String::new()),
        ["tree", reference, dirs @ ..] => (*reference, dirs.join("/")),
        ["blob", reference, dirs @ .., "manifest.json"] => (*reference, dirs.join("/")),
        _ => return Err(bad().into()),
    };
    if let Some(path) = path {
        if !package.is_empty() || !safe_relative_path(path) || !path.split('/').all(component) {
            return refuse("use one relative plugin directory in the tree URL or --path");
        }
        package = path.to_owned();
    }
    if reference.len() != 40
        || !reference
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || package.is_empty()
    {
        return refuse("select a package directory at a reviewed immutable full commit");
    }
    Ok(Source {
        repo: "soulsteads/soulsteads-forge-plugins".into(),
        reference: reference.into(),
        package,
    })
}

fn object_id(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

#[derive(Deserialize)]
struct Tree {
    truncated: bool,
    tree: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    mode: String,
    sha: String,
    size: Option<u64>,
}

fn files(tree: Tree, package: &str) -> Result<Vec<Entry>> {
    if tree.truncated {
        return refuse("GitHub tree was truncated; install from a local directory");
    }
    let prefix = if package.is_empty() {
        String::new()
    } else {
        format!("{package}/")
    };
    if !tree
        .tree
        .iter()
        .any(|e| e.path == format!("{prefix}{MANIFEST_FILE}"))
    {
        let options = tree
            .tree
            .iter()
            .filter_map(|e| e.path.strip_suffix("/manifest.json"))
            .filter(|p| {
                p.starts_with(&prefix) && safe_relative_path(p) && p.split('/').all(component)
            })
            .take(8)
            .collect::<Vec<_>>();
        if options.is_empty() {
            return refuse("no manifest.json in the selected GitHub directory");
        }
        return refuse(format!(
            "select one plugin directory with --path or a tree URL: {}",
            options.join(", ")
        ));
    }
    let mut selected = Vec::new();
    let mut total = 0u64;
    for mut entry in tree.tree {
        let Some(name) = entry.path.strip_prefix(&prefix) else {
            continue;
        };
        if entry.mode == "040000" {
            continue;
        }
        let size = entry.size.unwrap_or(u64::MAX);
        total = total.saturating_add(size);
        if !matches!(entry.mode.as_str(), "100644" | "100755")
            || !object_id(&entry.sha)
            || !safe_relative_path(name)
            || name.chars().any(char::is_control)
            || name.matches('/').count() > MAX_DEPTH
        {
            return refuse("unsafe GitHub plugin path, link, submodule or file mode");
        }
        if selected.len() >= MAX_FILES
            || total > MAX_TREE_BYTES
            || size > MAX_FILE_BYTES
            || (name == MANIFEST_FILE && size > MAX_MANIFEST_BYTES as u64)
        {
            return refuse("GitHub plugin exceeds file count or size limit");
        }
        entry.path = name.to_owned();
        selected.push(entry);
    }
    Ok(selected)
}

async fn get(
    client: &reqwest::Client,
    endpoint: &str,
    accept: &str,
    limit: u64,
) -> Result<Vec<u8>> {
    let failed = |_| PluginError("GitHub download failed or timed out".into());
    let mut response = client
        .get(format!("https://api.github.com/repos/{endpoint}"))
        .header(reqwest::header::ACCEPT, accept)
        .send()
        .await
        .map_err(failed)?;
    if response.status() != reqwest::StatusCode::OK {
        return refuse(format!(
            "GitHub HTTP {}: check repository access, ref and API limits",
            response.status().as_u16()
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        if (bytes.len() + chunk.len()) as u64 > limit {
            return refuse("GitHub response exceeds size limit");
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub(super) async fn download(url: &str, path: Option<&str>) -> Result<Download> {
    let source = parse(url, path)?;
    let mut headers = reqwest::header::HeaderMap::new();
    if let Some(token) = crate::settings::process_env("FORGE_PLUGIN_GITHUB_TOKEN") {
        let mut auth = reqwest::header::HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|_| PluginError("invalid GitHub plugin token".into()))?;
        auth.set_sensitive(true);
        headers.insert(reqwest::header::AUTHORIZATION, auth);
    }
    let client = reqwest::Client::builder()
        .https_only(true)
        .default_headers(headers)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("soulsteads-forge")
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| PluginError("cannot initialize GitHub client".into()))?;
    tokio::time::timeout(
        Duration::from_secs(90),
        fetch(source, |endpoint, accept, limit| {
            let client = &client;
            async move { get(client, &endpoint, accept, limit).await }
        }),
    )
    .await
    .map_err(|_| PluginError("GitHub plugin download timed out".into()))?
}

async fn fetch<F, Fut>(source: Source, get: F) -> Result<Download>
where
    F: Fn(String, &'static str, u64) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>>>,
{
    let Source {
        repo,
        reference,
        package,
    } = source;
    let raw = get(
        format!("{repo}/commits/{reference}"),
        "application/vnd.github.sha",
        128,
    )
    .await?;
    let commit = std::str::from_utf8(&raw)
        .unwrap_or_default()
        .trim()
        .to_owned();
    if !object_id(&commit) || (object_id(&reference) && !reference.eq_ignore_ascii_case(&commit)) {
        return refuse("GitHub did not resolve the requested commit");
    }
    let tree = get(
        format!("{repo}/git/trees/{commit}?recursive=1"),
        "application/vnd.github+json",
        8 * 1024 * 1024,
    )
    .await?;
    let tree =
        serde_json::from_slice(&tree).map_err(|_| PluginError("invalid GitHub tree".into()))?;
    let directory = tempfile::tempdir()?;
    for file in files(tree, &package)? {
        let size = file.size.unwrap();
        let bytes = get(
            format!("{repo}/git/blobs/{}", file.sha),
            "application/vnd.github.raw+json",
            size,
        )
        .await?;
        if bytes.len() as u64 != size {
            return refuse("GitHub blob size mismatch");
        }
        let path = directory.path().join(file.path);
        tokio::fs::create_dir_all(path.parent().unwrap()).await?;
        let mut output = tokio::fs::File::create_new(&path).await?;
        tokio::io::AsyncWriteExt::write_all(&mut output, &bytes).await?;
        tokio::io::AsyncWriteExt::flush(&mut output).await?;
        if file.mode == "100755" {
            output
                .set_permissions(std::fs::Permissions::from_mode(0o700))
                .await?;
        }
    }
    Ok(Download {
        directory,
        commit,
        package,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn links_require_official_repository_immutable_revision_and_one_directory() {
        let repo = "https://github.com/soulsteads/soulsteads-forge-plugins";
        let sha = "e".repeat(40);
        let source = parse(&format!("{repo}/tree/{sha}/plugins/one"), None).unwrap();
        assert_eq!(source.repo, "soulsteads/soulsteads-forge-plugins");
        assert_eq!(source.reference, sha);
        assert_eq!(source.package, "plugins/one");
        assert!(parse(&format!("{repo}/blob/{sha}/one/manifest.json"), None).is_ok());
        for link in [
            repo.to_owned(),
            format!("{repo}/tree/main/one"),
            format!("{repo}/tree/{sha}"),
            format!("{repo}/tree/{sha}/../one"),
            format!("{repo}/tree/{sha}/one?token=x"),
            format!("https://github.com/other/project/tree/{sha}/one"),
            format!(
                "https://github.com@elsewhere/soulsteads/soulsteads-forge-plugins/tree/{sha}/one"
            ),
        ] {
            assert!(parse(&link, None).is_err(), "{link}");
        }
        assert!(parse(&format!("{repo}/tree/{sha}/one"), Some("two")).is_err());
    }

    fn entry(path: &str, mode: &str, ch: char) -> serde_json::Value {
        serde_json::json!({"path":path,"mode":mode,"size":3,"sha":ch.to_string().repeat(40)})
    }

    #[tokio::test]
    async fn multi_plugin_repository_downloads_only_the_selected_package() {
        let tree = serde_json::json!({"truncated":false,"tree":[
            entry("one/manifest.json","100644",'a'), entry("one/bin/main","100755",'b'),
            entry("one-extra/manifest.json","100644",'c'),entry("one-extra/unsafe","120000",'d')]});
        let error = files(serde_json::from_value(tree.clone()).unwrap(), "")
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("one, one-extra"));
        let pin = "e".repeat(40);
        let repo = "soulsteads/soulsteads-forge-plugins";
        let source = parse(&format!("https://github.com/{repo}/tree/{pin}/one"), None).unwrap();
        let result = fetch(source, |endpoint, _, _| {
            let answer = if endpoint == format!("{repo}/commits/{pin}") {
                "e".repeat(40).into_bytes()
            } else if endpoint == format!("{repo}/git/trees/{pin}?recursive=1") {
                serde_json::to_vec(&tree).unwrap()
            } else if endpoint == format!("{repo}/git/blobs/{}", "a".repeat(40)) {
                b"one".to_vec()
            } else if endpoint == format!("{repo}/git/blobs/{}", "b".repeat(40)) {
                b"run".to_vec()
            } else {
                panic!("unexpected fetch {endpoint}")
            };
            async move { Ok(answer) }
        })
        .await
        .unwrap();
        let root = result.directory.path();
        assert_eq!(fs::read(root.join("manifest.json")).unwrap(), b"one");
        assert_ne!(
            fs::metadata(root.join("bin/main"))
                .unwrap()
                .permissions()
                .mode()
                & 0o100,
            0
        );
        assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    }

    #[test]
    fn rejects_links_submodules_traversal_truncation_and_oversize_before_blob_reads() {
        for (path, mode) in [("x", "120000"), ("x", "160000"), ("../x", "100644")] {
            let tree = serde_json::json!({"truncated":false,"tree":[entry("manifest.json","100644",'a'),entry(path,mode,'b')]});
            assert!(files(serde_json::from_value(tree).unwrap(), "").is_err());
        }
        let mut tree =
            serde_json::json!({"truncated":true,"tree":[entry("manifest.json","100644",'a')]});
        assert!(files(serde_json::from_value(tree.clone()).unwrap(), "").is_err());
        tree["truncated"] = false.into();
        tree["tree"][0]["size"] = (MAX_MANIFEST_BYTES + 1).into();
        assert!(files(serde_json::from_value(tree).unwrap(), "").is_err());
    }
}
