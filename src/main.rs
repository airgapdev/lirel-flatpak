use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const UPSTREAM_REPO: &str = "vekhyat/lirel";
const MANIFEST_PATH: &str = "io.github.vekhyat.lirel.yml";
const METAINFO_PATH: &str = "io.github.vekhyat.lirel.metainfo.xml";
const CARGO_SOURCES_PATH: &str = "cargo-sources.json";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    published_at: String,
}

#[derive(Deserialize)]
struct CommitInfo {
    sha: String,
}

#[derive(Deserialize)]
struct CargoLock {
    package: Vec<LockPackage>,
}

#[derive(Deserialize)]
struct LockPackage {
    name: String,
    version: String,
    source: Option<String>,
    checksum: Option<String>,
}

fn http_get(url: &str) -> ureq::Request {
    let mut req = ureq::get(url).set("User-Agent", "lirel-flatpak-sync/0.1");
    if let Ok(token) = env::var("GITHUB_TOKEN") {
        if !token.is_empty() {
            req = req.set("Authorization", &format!("Bearer {token}"));
        }
    }
    req
}

fn fetch_latest_release() -> Result<(String, String, String), Box<dyn Error>> {
    let rel: Release = http_get(&format!(
        "https://api.github.com/repos/{UPSTREAM_REPO}/releases/latest"
    ))
    .call()?
    .into_json()?;
    let commit: CommitInfo = http_get(&format!(
        "https://api.github.com/repos/{UPSTREAM_REPO}/commits/{}",
        rel.tag_name
    ))
    .call()?
    .into_json()?;
    let date = rel.published_at.chars().take(10).collect();
    Ok((rel.tag_name, commit.sha, date))
}

fn update_manifest(tag: &str, commit: &str) -> Result<bool, Box<dyn Error>> {
    let content = fs::read_to_string(MANIFEST_PATH)?;
    if content.contains(&format!("tag: {tag}")) && content.contains(&format!("commit: {commit}")) {
        return Ok(false);
    }

    let mut out = Vec::new();
    let mut in_lirel_source = false;
    for line in content.lines() {
        if line.contains("url: https://github.com/vekhyat/lirel.git") {
            in_lirel_source = true;
            out.push(line.to_string());
            continue;
        }
        if in_lirel_source {
            let trimmed = line.trim_start();
            if trimmed.starts_with("tag:") {
                let indent = &line[..line.len() - trimmed.len()];
                out.push(format!("{indent}tag: {tag}"));
                continue;
            }
            if trimmed.starts_with("commit:") {
                let indent = &line[..line.len() - trimmed.len()];
                out.push(format!("{indent}commit: {commit}"));
                continue;
            }
            if trimmed.starts_with('-') {
                in_lirel_source = false;
            }
        }
        out.push(line.to_string());
    }

    fs::write(MANIFEST_PATH, format!("{}\n", out.join("\n")))?;
    Ok(true)
}

fn update_metainfo(tag: &str, date: &str) -> Result<(), Box<dyn Error>> {
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let content = fs::read_to_string(METAINFO_PATH)?;
    if content.contains(&format!("version=\"{version}\"")) {
        return Ok(());
    }
    let entry = format!("  <releases>\n    <release version=\"{version}\" date=\"{date}\" />");
    let updated = content.replacen("  <releases>", &entry, 1);
    fs::write(METAINFO_PATH, updated)?;
    Ok(())
}

fn parse_git_source(src: &str) -> Option<(String, String)> {
    let rest = src.strip_prefix("git+")?;
    let (before_hash, rev) = rest.split_once('#')?;
    let url = before_hash.split('?').next()?.to_string();
    Some((url, rev.to_string()))
}

fn find_cargo_tomls(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if name == ".git" || name == "target" {
            continue;
        }
        if path.is_dir() {
            find_cargo_tomls(&path, out);
        } else if name == "Cargo.toml" {
            out.push(path);
        }
    }
}

fn generate_cargo_sources(commit: &str) -> Result<(), Box<dyn Error>> {
    let lock_url = format!("https://raw.githubusercontent.com/{UPSTREAM_REPO}/{commit}/Cargo.lock");
    let lock_text = http_get(&lock_url).call()?.into_string()?;
    let lock: CargoLock = toml::from_str(&lock_text)?;

    let mut sources: Vec<Value> = Vec::new();
    let mut git_repos: BTreeMap<(String, String), BTreeSet<(String, String)>> = BTreeMap::new();
    let mut git_source_keys: BTreeSet<String> = BTreeSet::new();

    for pkg in &lock.package {
        let Some(src) = &pkg.source else { continue };
        if src == "registry+https://github.com/rust-lang/crates.io-index" {
            let Some(sha256) = &pkg.checksum else {
                continue;
            };
            let dest = format!("cargo/vendor/{}-{}", pkg.name, pkg.version);
            sources.push(json!({
                "type": "archive",
                "archive-type": "tar-gzip",
                "url": format!("https://static.crates.io/crates/{}/{}-{}.crate", pkg.name, pkg.name, pkg.version),
                "sha256": sha256,
                "dest": dest
            }));
            sources.push(json!({
                "type": "inline",
                "contents": format!("{{\"files\":{{}},\"package\":\"{sha256}\"}}"),
                "dest": dest,
                "dest-filename": ".cargo-checksum.json"
            }));
        } else if let Some((url, rev)) = parse_git_source(src) {
            git_source_keys.insert(src.clone());
            git_repos
                .entry((url, rev))
                .or_default()
                .insert((pkg.name.clone(), pkg.version.clone()));
        }
    }

    let tmp_root = env::temp_dir().join(format!("lirel-sync-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_root);

    let mut cargo_config = String::from(
        "[source.vendored-sources]\ndirectory = \"cargo/vendor\"\n\n[source.crates-io]\nreplace-with = \"vendored-sources\"\n",
    );

    for ((url, rev), wanted) in &git_repos {
        let repo_name = url
            .trim_end_matches(".git")
            .rsplit('/')
            .next()
            .unwrap_or("gitdep");
        let short_rev: String = rev.chars().take(12).collect();
        let clone_dir = tmp_root.join(format!("{repo_name}-{short_rev}"));
        fs::create_dir_all(&clone_dir)?;

        let status = Command::new("git")
            .args(["clone", "--filter=blob:none", "--no-checkout", url])
            .arg(&clone_dir)
            .status()?;
        if !status.success() {
            return Err(format!("git clone failed for {url}").into());
        }
        let status = Command::new("git")
            .current_dir(&clone_dir)
            .args(["checkout", "--quiet", rev])
            .status()?;
        if !status.success() {
            return Err(format!("git checkout {rev} failed for {url}").into());
        }

        let dest_base = format!("cargo/git/{repo_name}-{short_rev}");
        sources.push(json!({
            "type": "git",
            "url": url,
            "commit": rev,
            "dest": dest_base
        }));

        let mut manifests = Vec::new();
        find_cargo_tomls(&clone_dir, &mut manifests);
        let mut copy_cmds = Vec::new();

        for mf in manifests {
            let Ok(text) = fs::read_to_string(&mf) else {
                continue;
            };
            let Ok(val) = toml::from_str::<toml::Value>(&text) else {
                continue;
            };
            let Some(pkg) = val.get("package") else {
                continue;
            };
            let Some(name) = pkg.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            let version = pkg
                .get("version")
                .and_then(|v| v.as_str())
                .unwrap_or("");

            let matched = wanted
                .iter()
                .find(|(w_name, w_ver)| w_name == name && (version.is_empty() || w_ver == version));
            if let Some((_, lock_ver)) = matched {
                let rel = mf
                    .parent()
                    .unwrap()
                    .strip_prefix(&clone_dir)
                    .unwrap()
                    .to_string_lossy();
                let src_path = if rel.is_empty() {
                    dest_base.clone()
                } else {
                    format!("{dest_base}/{rel}")
                };
                let vendor_dir = format!("cargo/vendor/{name}-{lock_ver}");
                copy_cmds.push(format!("cp -r {src_path} {vendor_dir}"));
                sources.push(json!({
                    "type": "inline",
                    "contents": "{\"files\":{},\"package\":null}",
                    "dest": vendor_dir,
                    "dest-filename": ".cargo-checksum.json"
                }));
            }
        }

        if !copy_cmds.is_empty() {
            copy_cmds.push(format!("rm -rf {dest_base}"));
            sources.push(json!({
                "type": "shell",
                "commands": copy_cmds
            }));
        }
    }

    let _ = fs::remove_dir_all(&tmp_root);

    for full_src in &git_source_keys {
        if let Some((url, rev)) = parse_git_source(full_src) {
            let key = full_src.split('#').next().unwrap_or(full_src);
            let spec = key.strip_prefix("git+").unwrap_or(key);
            cargo_config.push_str(&format!("\n[source.\"{key}\"]\ngit = \"{url}\"\n"));
            if spec.contains("rev=") {
                cargo_config.push_str(&format!("rev = \"{rev}\"\n"));
            }
            cargo_config.push_str("replace-with = \"vendored-sources\"\n");
        }
    }

    sources.push(json!({
        "type": "inline",
        "contents": cargo_config,
        "dest": "cargo",
        "dest-filename": "config.toml"
    }));

    fs::write(CARGO_SOURCES_PATH, serde_json::to_string_pretty(&sources)?)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let force = env::args().any(|a| a == "--force");
    let (tag, commit, date) = fetch_latest_release()?;
    let changed = update_manifest(&tag, &commit)?;

    if !changed && !force {
        println!("Already up to date at {tag} ({commit})");
        return Ok(());
    }

    update_metainfo(&tag, &date)?;
    generate_cargo_sources(&commit)?;
    println!("Updated manifest, metainfo, and cargo-sources.json to {tag} ({commit})");
    Ok(())
}
