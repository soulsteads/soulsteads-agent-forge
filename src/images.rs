//! Local, plugin-scoped screenshots. Only immutable references enter the journal.
use crate::{
    client::ApiClient,
    core::{Invalid, hash},
    safety,
};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, Limits};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::OpenOptions,
    io::{Cursor, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

#[derive(clap::Subcommand)]
pub enum Images {
    /// Stage a local PNG or JPEG for a plugin ID and print its JSON reference.
    /// Staging does not install, enable or authorize a plugin.
    Import { plugin: String, file: PathBuf },
    /// List image references present in the inspected run's parameters and output.
    List { run: String },
    /// Verify and copy one referenced PNG into a new local file.
    Export {
        run: String,
        sha256: String,
        file: PathBuf,
        /// Select the plugin namespace when multiple references share a digest.
        #[arg(long)]
        plugin: Option<String>,
    },
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Reference {
    forge_image: u8,
    plugin: String,
    sha256: String,
    width: u32,
    height: u32,
    bytes: usize,
    media_type: String,
}

fn slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn store(home: &Path, plugin: &str, bytes: &[u8]) -> Result<Reference> {
    ensure!(
        slug(plugin) && bytes.len() <= safety::MAX_PRIVATE_BYTES as usize,
        "invalid image input"
    );
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    ensure!(
        matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)),
        "PNG or JPEG required"
    );
    let (width, height) = reader.into_dimensions()?;
    ensure!(
        width <= 8192 && height <= 8192 && u64::from(width) * u64::from(height) <= 12_000_000,
        "image dimensions exceed limit"
    );
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(96 * 1024 * 1024);
    decoder.limits(limits);
    let decoded = decoder.decode()?.into_rgba8();
    ensure!(
        decoded.dimensions() == (width, height),
        "image dimensions changed"
    );
    // Discard source metadata (including EXIF) and retain one still frame.
    let mut out = Cursor::new(Vec::new());
    decoded.write_to(&mut out, ImageFormat::Png)?;
    let png = out.into_inner();
    ensure!(
        png.len() <= safety::MAX_PRIVATE_BYTES as usize,
        "normalized PNG exceeds limit"
    );
    let sha256 = hash(&png);
    let dir = home.join("images").join(plugin);
    safety::private_mkdir(&dir)?;
    let path = dir.join(&sha256);
    let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
    tmp.write_all(&png)?;
    tmp.as_file().sync_all()?;
    if let Err(err) = tmp.persist_noclobber(&path) {
        ensure!(
            err.error.kind() == std::io::ErrorKind::AlreadyExists
                && safety::read_private(&path)? == png,
            "image collision or changed object"
        );
    }
    safety::directory(&dir)?.sync_all()?;
    Ok(Reference {
        forge_image: 1,
        plugin: plugin.to_owned(),
        sha256,
        width,
        height,
        bytes: png.len(),
        media_type: "image/png".into(),
    })
}

fn load(home: &Path, plugin: &str, image: &Reference) -> Result<Vec<u8>> {
    ensure!(
        slug(plugin)
            && image.plugin == plugin
            && image.forge_image == 1
            && image.media_type == "image/png"
            && image.sha256.len() == 64
            && image.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid image reference"
    );
    let bytes = safety::read_private(&home.join("images").join(plugin).join(&image.sha256))?;
    ensure!(
        hash(&bytes) == image.sha256
            && image.bytes == bytes.len()
            && ImageReader::with_format(Cursor::new(&bytes), ImageFormat::Png).into_dimensions()?
                == (image.width, image.height),
        "image mismatch"
    );
    Ok(bytes)
}

fn inputs(home: &Path, plugin: &str, request: &mut Value) -> Result<()> {
    let Some(images) = request.pointer("/input/forge_images") else {
        return Ok(());
    };
    let entries = images
        .as_object()
        .ok_or(Invalid("expected named image references"))?;
    ensure!((1..=4).contains(&entries.len()), "expected 1 to 4 images");
    let mut data = BTreeMap::new();
    for (name, value) in entries {
        ensure!(slug(name), "invalid image label");
        let image = serde_json::from_value(value.clone())?;
        data.insert(name, STANDARD.encode(load(home, plugin, &image)?));
    }
    request["context"]["image_data"] = json!(data);
    Ok(())
}

fn evidence(home: &Path, plugin: &str, response: &mut Value) -> Result<()> {
    let Some(artifacts) = response.get("image_artifacts") else {
        return Ok(());
    };
    let entries = artifacts
        .as_object()
        .ok_or(Invalid("expected named image evidence"))?;
    ensure!(
        (1..=4).contains(&entries.len())
            && response["output"].is_object()
            && response["output"].get("evidence_images").is_none(),
        "invalid image output"
    );
    let mut refs = BTreeMap::new();
    for (name, value) in entries {
        ensure!(slug(name), "invalid image label");
        let bytes = STANDARD.decode(value.as_str().ok_or(Invalid("expected base64 image"))?)?;
        refs.insert(name, store(home, plugin, &bytes)?);
    }
    response["output"]["evidence_images"] = json!(refs);
    Ok(())
}

pub(crate) async fn execute(
    home: &Path,
    kind: &str,
    plugin: &crate::plugin::Plugin,
    input: &Value,
    run_id: &str,
    key: &str,
) -> Result<Value> {
    let mut request = plugin.execute_request(input, run_id, key);
    let id = kind
        .strip_prefix("plugin.")
        .ok_or(Invalid("invalid plugin type"))?;
    if plugin.api_version == 2 {
        inputs(home, id, &mut request)?;
    }
    let mut response = crate::plugin::invoke(&plugin.config, request).await?;
    if plugin.api_version == 2 && response.get("image_artifacts").is_some() {
        let home = home.to_owned();
        let id = id.to_owned();
        response = tokio::task::spawn_blocking(move || -> Result<Value> {
            evidence(&home, &id, &mut response)?;
            Ok(response)
        })
        .await??;
    }
    response
        .get_mut("output")
        .map(Value::take)
        .ok_or_else(|| Invalid("plugin output missing").into())
}

fn collect(value: &Value, refs: &mut BTreeMap<String, Reference>) {
    match value {
        Value::Object(map) => {
            if map.contains_key("forge_image")
                && let Ok(image) = serde_json::from_value::<Reference>(value.clone())
            {
                refs.insert(format!("{}:{}", image.plugin, image.sha256), image);
            }
            for item in map.values() {
                collect(item, refs);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect(item, refs);
            }
        }
        _ => {}
    }
}

fn select_image<'a>(
    refs: &'a BTreeMap<String, Reference>,
    sha256: &str,
    plugin: Option<&str>,
) -> Result<&'a Reference> {
    let mut matches = refs
        .values()
        .filter(|r| r.sha256 == sha256 && plugin.is_none_or(|id| id == r.plugin));
    let image = matches
        .next()
        .ok_or(Invalid("no matching image on this run"))?;
    if matches.next().is_some() {
        return Err(Invalid("image digest matches multiple plugins; specify --plugin").into());
    }
    Ok(image)
}

impl Images {
    pub async fn execute(
        self,
        home: &Path,
        url: impl FnOnce() -> Result<String>,
        token_env: &str,
    ) -> Result<()> {
        if let Images::Import { plugin, file } = self {
            crate::core::load_policy(home)?;
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(file)
                .map_err(|_| Invalid("cannot open image input"))?;
            if !file.metadata()?.is_file() {
                return Err(Invalid("image must be a regular file").into());
            }
            let mut bytes = Vec::new();
            file.take(safety::MAX_PRIVATE_BYTES + 1)
                .read_to_end(&mut bytes)?;
            let reference = store(home, &plugin, &bytes).map_err(|_| {
                Invalid(
                    "check plugin ID, private home and PNG/JPEG limits (4 MiB and 12 megapixels)",
                )
            })?;
            println!("{}", json!(reference));
            return Ok(());
        }
        let run = match &self {
            Self::List { run } | Self::Export { run, .. } => run,
            _ => unreachable!(),
        };
        let inspected = ApiClient::from_env(&url()?, token_env)?
            .invoke("inspect", json!({"run_id":run}))
            .await?;
        let mut refs = BTreeMap::new();
        for name in ["params", "output"] {
            collect(&inspected[name], &mut refs);
        }
        if let Self::Export {
            sha256,
            file,
            plugin,
            ..
        } = self
        {
            let image = select_image(&refs, &sha256, plugin.as_deref())?;
            let bytes = load(home, &image.plugin, image)
                .map_err(|_| Invalid("local image missing or changed"))?;
            let path = std::path::absolute(file)?;
            safety::write_new(&path, &bytes)
                .map_err(|_| Invalid("choose a new writable output file"))?;
            println!("{}", json!(image));
        } else {
            println!("{}", json!(refs.values().collect::<Vec<_>>()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn png() -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image::RgbaImage::new(5, 4)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }
    #[test]
    fn inputs_are_scoped_and_evidence_is_content_addressed() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let one = store(home, "qa-visual", &png()).unwrap();
        let mut req = json!({"input":{"forge_images":{"expected":one}},"context":{}});
        let mut response = json!({"output":{"status":"observed"},"image_artifacts":{"capture":STANDARD.encode(png())}});
        assert!(inputs(home, "other", &mut req).is_err());
        inputs(home, "qa-visual", &mut req).unwrap();
        assert_eq!(
            req["context"]["image_data"]["expected"],
            STANDARD.encode(load(home, "qa-visual", &one).unwrap())
        );
        evidence(home, "qa-visual", &mut response).unwrap();
        assert_eq!(response["output"]["evidence_images"]["capture"], json!(one));
        let mut refs = BTreeMap::new();
        collect(&response["output"], &mut refs);
        assert_eq!(refs.len(), 1);
        assert!(!response["output"].to_string().contains("iVBOR"));
        std::fs::write(home.join("images/qa-visual").join(&one.sha256), b"damaged").unwrap();
        assert!(inputs(home, "qa-visual", &mut req).is_err());
    }
    #[test]
    fn large_input_and_bounded_reply_keep_only_references_in_output() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        // Incompressible synthetic pixels exercise both sides of the wire.
        let mut state = 17_u32;
        let mut make = |side| {
            let pixels = image::RgbaImage::from_fn(side, side, |_, _| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                image::Rgba(state.to_le_bytes())
            });
            let mut png = Cursor::new(Vec::new());
            pixels.write_to(&mut png, ImageFormat::Png).unwrap();
            png.into_inner()
        };
        let staged = store(home, "preview", &make(960)).unwrap();
        assert!(staged.bytes > 3 * 1024 * 1024);
        let mut req = json!({"input":{"forge_images":{"a":staged,"b":staged,"c":staged,"d":staged}},"context":{}});
        assert!(inputs(home, "different", &mut req).is_err());
        inputs(home, "preview", &mut req).unwrap();
        assert_eq!(req["context"]["image_data"].as_object().unwrap().len(), 4);
        assert!(req["input"].to_string().len() < 2048);

        let artifact = STANDARD.encode(make(430));
        let mut reply = json!({"api_version":2,"output":{},"image_artifacts":{"shot":artifact}});
        assert!((950_000..=1_048_576).contains(&reply.to_string().len()));
        evidence(home, "preview", &mut reply).unwrap();
        let output = &reply["output"];
        assert!(output.to_string().len() < 512);
        let mut refs = BTreeMap::new();
        collect(output, &mut refs);
        assert_eq!(refs.len(), 1);
        assert!(
            !load(home, "preview", refs.values().next().unwrap())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn rejects_bad_payloads_labels_and_limits() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        assert!(store(home, "../x", &png()).is_err());
        assert!(store(home, "x", b"not an image").is_err());
        assert!(store(home, "x", &vec![0; safety::MAX_PRIVATE_BYTES as usize + 1]).is_err());
        let mut response = json!({"output":{},"image_artifacts":{"bad":"!!"}});
        assert!(evidence(home, "x", &mut response).is_err());
        let item = store(home, "x", &png()).unwrap();
        let mut input =
            json!({"input":{"forge_images":{"a":item,"b":item,"c":item,"d":item,"e":item}}});
        assert!(inputs(home, "x", &mut input).is_err());
        input["input"]["forge_images"] = json!({"a":item});
        input["input"]["forge_images"]["a"]["width"] = json!(1);
        assert!(inputs(home, "x", &mut input).is_err());
    }

    #[test]
    fn export_requires_a_namespace_for_a_shared_digest() {
        let temp = tempfile::tempdir().unwrap();
        let first = store(temp.path(), "first", &png()).unwrap();
        let second = store(temp.path(), "second", &png()).unwrap();
        assert_eq!(first.sha256, second.sha256);
        let mut refs = BTreeMap::new();
        collect(&json!([first]), &mut refs);
        assert_eq!(select_image(&refs, &first.sha256, None).unwrap(), &first);
        collect(&json!([second]), &mut refs);
        assert!(select_image(&refs, &first.sha256, None).is_err());
        assert_eq!(
            select_image(&refs, &first.sha256, Some("second")).unwrap(),
            &second
        );
        assert!(select_image(&refs, &first.sha256, Some("other")).is_err());
    }
}
