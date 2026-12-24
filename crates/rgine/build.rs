use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn git(root: &Path, args: &[&str]) -> Option<Output> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    output.status.success().then_some(output)
}

fn git_text(root: &Path, args: &[&str]) -> Option<String> {
    Some(
        String::from_utf8(git(root, args)?.stdout)
            .ok()?
            .trim()
            .to_owned(),
    )
}

fn safe_repository(repository: &str) -> Option<String> {
    if let Some((scheme, remainder)) = repository.split_once("://") {
        if !matches!(scheme, "https" | "http" | "ssh")
            || remainder.contains('@')
            || remainder.contains(['?', '#'])
        {
            return None;
        }
        let (authority, path) = remainder.split_once('/')?;
        if authority.is_empty() || path.is_empty() {
            return None;
        }
        return Some(repository.trim_end_matches('/').to_owned());
    }

    let remote = repository
        .split_once('@')
        .map_or(repository, |(_, remote)| remote);
    let (host, path) = remote.split_once(':')?;
    if host.is_empty() || path.is_empty() || path.contains(['?', '#']) {
        return None;
    }
    Some(format!("ssh://{host}/{path}"))
}

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest directory"));
    let root = manifest.ancestors().nth(2).unwrap_or(&manifest);
    // Invalidate binaries built before Git initialization or the first commit.
    if root.join(".git").exists() {
        track_git_metadata(root);
    } else {
        println!("cargo:rerun-if-changed={}", root.join(".git").display());
    }
    let identity = git_text(root, &["rev-parse", "--show-toplevel"]).and_then(|root_text| {
        let root = PathBuf::from(root_text);
        let repository = safe_repository(&git_text(&root, &["remote", "get-url", "origin"])?)?;
        let commit = git_text(&root, &["rev-parse", "--verify", "HEAD^{commit}"])?;
        if !(matches!(commit.len(), 40 | 64) && commit.bytes().all(|byte| byte.is_ascii_hexdigit()))
        {
            return None;
        }

        let dirty_hash = dirty_hash(&root);
        Some((repository, commit, dirty_hash))
    });

    let (repository, commit, dirty_hash) = identity.unwrap_or_default();
    // SemVer build metadata maps a version to its source without affecting precedence.
    let mut version = env::var("CARGO_PKG_VERSION").expect("package version");
    if let Some(short) = commit.get(..7) {
        version.push_str(&format!("+{short}"));
        if !dirty_hash.is_empty() {
            version.push_str(".dirty");
        }
    }
    println!("cargo:rustc-env=RGINE_VERSION={version}");
    println!("cargo:rustc-env=RGINE_BUILD_REPOSITORY={repository}");
    println!("cargo:rustc-env=RGINE_BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=RGINE_BUILD_DIRTY_HASH={dirty_hash}");
}

fn track_git_metadata(root: &Path) {
    if let Some(files) = git(root, &["ls-files", "-z"]) {
        for relative in files
            .stdout
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
        {
            if let Ok(relative) = std::str::from_utf8(relative) {
                println!("cargo:rerun-if-changed={}", root.join(relative).display());
            }
        }
    }
    if let Some(files) = git(root, &["ls-files", "--others", "--exclude-standard", "-z"]) {
        for relative in files
            .stdout
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
        {
            if let Ok(relative) = std::str::from_utf8(relative) {
                println!("cargo:rerun-if-changed={}", root.join(relative).display());
            }
        }
    }
    for key in ["HEAD", "index", "config", "packed-refs"] {
        if let Some(path) = git_text(
            root,
            &["rev-parse", "--path-format=absolute", "--git-path", key],
        ) && (key != "packed-refs" || Path::new(&path).exists())
        {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    if let Some(reference) = git_text(root, &["symbolic-ref", "-q", "HEAD"])
        && let Some(path) = git_text(
            root,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                &reference,
            ],
        )
    {
        println!("cargo:rerun-if-changed={path}");
    }
}

fn dirty_hash(root: &Path) -> String {
    let Some(status) = git(root, &["status", "--porcelain=v1", "--untracked-files=all"]) else {
        return String::new();
    };
    if status.stdout.is_empty() {
        return String::new();
    }

    let diff = git(root, &["diff", "--binary", "--submodule=diff", "HEAD"])
        .map_or_else(Vec::new, |output| output.stdout);
    let untracked = git(root, &["ls-files", "--others", "--exclude-standard", "-z"])
        .map_or_else(Vec::new, |output| output.stdout);
    let mut paths = untracked
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(<[u8]>::to_vec)
        .collect::<Vec<_>>();
    paths.sort();

    let mut hash = blake3::Hasher::new();
    hash.update(&status.stdout);
    hash.update(&diff);
    for path in paths {
        let Ok(path_text) = std::str::from_utf8(&path) else {
            hash.update(&path);
            continue;
        };
        let full_path = root.join(path_text);
        hash.update(&path);
        hash.update(&[0]);
        if let Ok(metadata) = fs::symlink_metadata(&full_path) {
            if metadata.file_type().is_symlink() {
                if let Ok(target) = fs::read_link(&full_path) {
                    hash.update(target.to_string_lossy().as_bytes());
                }
            } else if metadata.is_file()
                && let Ok(content) = fs::read(&full_path)
            {
                hash.update(&content);
            }
        }
    }
    hash.finalize().to_hex().to_string()
}
