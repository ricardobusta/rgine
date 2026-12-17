//! Authenticated media envelopes for self-contained web packages.
use anyhow::{Context, Result, anyhow, ensure};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

const FORMAT: &str = "aes-256-gcm-v1";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    key: String,
    /// Ciphertext address to authenticated plaintext address.
    plaintext: BTreeMap<String, String>,
}

pub struct Media {
    key: LessSafeKey,
    manifest: Manifest,
    sealed: BTreeMap<String, String>,
}

fn cipher(key: &[u8]) -> Result<LessSafeKey> {
    UnboundKey::new(&AES_256_GCM, key)
        .map(LessSafeKey::new)
        .map_err(|_| anyhow!("invalid package media key"))
}

fn parse_digest(hex: &str) -> Result<blake3::Hash> {
    let parsed = blake3::Hash::from_hex(hex).context("invalid package digest")?;
    ensure!(
        parsed.to_hex().as_str() == hex,
        "expected canonical package digest"
    );
    Ok(parsed)
}

impl Media {
    pub fn new() -> Result<Self> {
        let mut key = [0u8; 32];
        SystemRandom::new()
            .fill(&mut key)
            .map_err(|_| anyhow!("generate package media key"))?;
        Ok(Self {
            key: cipher(&key)?,
            manifest: Manifest {
                format: FORMAT.into(),
                key: blake3::Hash::from_bytes(key).to_hex().to_string(),
                plaintext: BTreeMap::new(),
            },
            sealed: BTreeMap::new(),
        })
    }

    pub fn stage(&mut self, root: &Path, bytes: &[u8], hash: &str) -> Result<(String, usize)> {
        if let Some(address) = self.sealed.get(hash) {
            return Ok((address.clone(), 0));
        }
        // The key is fresh for this export. A counter gives every unique payload
        // under that key a distinct nonce while deduplicating identical media.
        let counter = u64::try_from(self.sealed.len())?;
        let mut nonce = [0u8; NONCE_LEN];
        nonce[4..].copy_from_slice(&counter.to_be_bytes());
        let mut payload = Vec::with_capacity(NONCE_LEN + bytes.len() + AES_256_GCM.tag_len());
        payload.extend_from_slice(&nonce);
        payload.extend_from_slice(bytes);
        let tag = self
            .key
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(hash.as_bytes()),
                &mut payload[NONCE_LEN..],
            )
            .map_err(|_| anyhow!("seal package media"))?;
        payload.extend_from_slice(tag.as_ref());
        let address = blake3::hash(&payload).to_hex().to_string();
        fs::write(root.join(&address), &payload)?;
        self.manifest.plaintext.insert(address.clone(), hash.into());
        self.sealed.insert(hash.into(), address.clone());
        Ok((address, payload.len()))
    }

    pub fn metadata(&self) -> Value {
        json!(self.manifest)
    }

    pub fn len(&self) -> usize {
        self.sealed.len()
    }
}

#[derive(Deserialize)]
struct Index {
    revision: String,
    files: BTreeMap<String, String>,
    #[serde(default, rename = "spriteTextures")]
    sprite_textures: BTreeMap<String, String>,
    #[serde(rename = "mediaEncryption")]
    media: Option<Manifest>,
}

pub fn verify(root: &Path) -> Result<Value> {
    ensure!(root.is_dir(), "expected an exported web directory");
    let manifest = root.join("project.json");
    ensure!(
        manifest.symlink_metadata()?.is_file(),
        "expected a regular project.json"
    );
    let index: Index = serde_json::from_slice(&fs::read(manifest)?)?;
    ensure!(
        index.files.contains_key("game.toml"),
        "missing packaged game.toml"
    );
    let cipher = index
        .media
        .as_ref()
        .map(|media| {
            ensure!(
                media.format == FORMAT,
                "unsupported package media encryption"
            );
            cipher(parse_digest(&media.key)?.as_bytes())
        })
        .transpose()?;
    let mut checked = BTreeSet::new();
    let mut encrypted = 0;
    for (name, hash) in index.files.iter().chain(&index.sprite_textures) {
        if !checked.insert(hash) {
            continue;
        }
        (|| -> Result<()> {
            let digest = parse_digest(hash)?;
            let path = root.join(hash);
            ensure!(
                path.symlink_metadata()?.is_file(),
                "expected a regular package blob"
            );
            let mut bytes = fs::read(path)?;
            ensure!(
                blake3::hash(&bytes) == digest,
                "package content digest mismatch"
            );
            if let Some(plain) = index
                .media
                .as_ref()
                .and_then(|media| media.plaintext.get(hash))
            {
                let digest = parse_digest(plain)?;
                ensure!(
                    bytes.len() >= NONCE_LEN + AES_256_GCM.tag_len(),
                    "truncated encrypted media"
                );
                let (nonce, body) = bytes.split_at_mut(NONCE_LEN);
                let nonce = Nonce::try_assume_unique_for_key(nonce)
                    .map_err(|_| anyhow!("invalid media nonce"))?;
                let decoded = cipher
                    .as_ref()
                    .unwrap()
                    .open_in_place(nonce, Aad::from(plain.as_bytes()), body)
                    .map_err(|_| anyhow!("package media authentication failed"))?;
                ensure!(
                    blake3::hash(decoded) == digest,
                    "package plaintext digest mismatch"
                );
                encrypted += 1;
            }
            Ok(())
        })()
        .with_context(|| format!("verify package content {name}"))?;
    }
    if let Some(media) = index.media {
        ensure!(
            encrypted == media.plaintext.len(),
            "unreferenced encrypted media entry"
        );
    }
    Ok(json!({"revision":index.revision,"verifiedBlobs":checked.len(),"encryptedBlobs":encrypted}))
}
