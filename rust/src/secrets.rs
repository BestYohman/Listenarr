//! The few secrets that the C# version keeps encrypted, in the format of ASP.NET Core Data Protection.
//!
//! The keys are the files in `config/dataprotection-keys`. A secret starts with the number of its key. AES-256-CBC
//! hides it and HMAC-SHA256 guards it, both with keys that are made from the key of the file and the purpose.

use std::path::{Path, PathBuf};

use aes::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
use anyhow::{Context, bail, ensure};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use hmac::{Hmac, Mac};
use sha2::{Sha256, Sha512};
use subtle::ConstantTimeEq;

const MAGIC: [u8; 4] = [0x09, 0xF0, 0xC9, 0xF0];
const APPLICATION: &str = "Listenarr";

pub struct Secrets {
    folder: PathBuf,
}

/// What a secret is for. One made for something else cannot be read.
#[derive(Clone, Copy)]
pub enum Purpose {
    /// The key of Prowlarr, and everything of abook.link and NZBKing.
    Kept,
}

impl Purpose {
    fn name(self) -> &'static str {
        match self {
            Self::Kept => "Listenarr.ConfigurationService.ProwlarrImport",
        }
    }
}

struct Key {
    id: [u8; 16],
    master: Vec<u8>,
}

/// Text between two tags. The files are written by .NET and always look the same.
fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let text = &text[text.find(start)? + start.len()..];
    Some(&text[..text.find(end)?])
}

/// .NET writes the first three parts of a GUID the other way around.
fn guid_bytes(text: &str) -> Option<[u8; 16]> {
    let digits: String = text.chars().filter(char::is_ascii_hexdigit).collect();
    if digits.len() != 32 {
        return None;
    }
    let mut bytes = [0; 16];
    for (place, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&digits[place * 2..place * 2 + 2], 16).ok()?;
    }
    bytes[..4].reverse();
    bytes[4..6].reverse();
    bytes[6..8].reverse();
    Some(bytes)
}

fn read_key(path: &Path) -> anyhow::Result<Key> {
    let text = std::fs::read_to_string(path)?;
    let id = between(&text, "<key id=\"", "\"")
        .and_then(guid_bytes)
        .context("The key has no number")?;
    ensure!(
        text.contains("algorithm=\"AES_256_CBC\"") && text.contains("algorithm=\"HMACSHA256\""),
        "The key is for another way of encrypting"
    );
    let master = between(&text, "<value>", "</value>")
        .context("The key is encrypted for another account")?;
    Ok(Key {
        id,
        master: STANDARD.decode(master.trim())?,
    })
}

/// Lengths are written with seven bits in each byte.
fn with_length(text: &str, into: &mut Vec<u8>) {
    let mut length = text.len();
    while length >= 0x80 {
        into.push(u8::try_from(length & 0x7F).unwrap_or(0) | 0x80);
        length >>= 7;
    }
    into.push(u8::try_from(length).unwrap_or(0));
    into.extend_from_slice(text.as_bytes());
}

/// Says what the secret is for and with which key, so that neither can be swapped.
fn about(key: &Key, purpose: Purpose) -> Vec<u8> {
    let purposes = [APPLICATION, purpose.name()];
    let mut about = MAGIC.to_vec();
    about.extend_from_slice(&key.id);
    about.extend_from_slice(&u32::try_from(purposes.len()).unwrap_or(0).to_be_bytes());
    for purpose in purposes {
        with_length(purpose, &mut about);
    }
    about
}

/// The header that .NET puts before the context: AES-CBC with a 32-byte key and a 16-byte block, and HMAC with a
/// 32-byte key and a 32-byte result, followed by what both make of nothing with keys made from nothing.
fn context_header() -> anyhow::Result<Vec<u8>> {
    let mut header = vec![0, 0];
    for size in [32u32, 16, 32, 32] {
        header.extend_from_slice(&size.to_be_bytes());
    }
    let keys = derive(&[], &[], &[], 64)?;
    let (encrypting, guarding) = keys.split_at(32);
    header.extend(encrypt(encrypting, &[0; 16], &[])?);
    header.extend(guard(guarding, &[&[]])?);
    Ok(header)
}

/// NIST SP800-108 in counter mode, with HMAC-SHA512.
fn derive(master: &[u8], label: &[u8], context: &[u8], length: usize) -> anyhow::Result<Vec<u8>> {
    let mut keys = Vec::with_capacity(length);
    let bits = u32::try_from(length * 8)?;
    for counter in 1u32.. {
        if keys.len() >= length {
            break;
        }
        let mut mac = <Hmac<Sha512> as Mac>::new_from_slice(master)?;
        for part in [
            &counter.to_be_bytes()[..],
            label,
            &[0],
            context,
            &bits.to_be_bytes(),
        ] {
            mac.update(part);
        }
        keys.extend_from_slice(&mac.finalize().into_bytes());
    }
    keys.truncate(length);
    Ok(keys)
}

fn encrypt(key: &[u8], start: &[u8], text: &[u8]) -> anyhow::Result<Vec<u8>> {
    let cipher =
        cbc::Encryptor::<aes::Aes256>::new_from_slices(key, start).context("Wrong length")?;
    Ok(cipher.encrypt_padded_vec_mut::<Pkcs7>(text))
}

fn guard(key: &[u8], parts: &[&[u8]]) -> anyhow::Result<Vec<u8>> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key)?;
    for part in parts {
        mac.update(part);
    }
    Ok(mac.finalize().into_bytes().to_vec())
}

fn keys_for(key: &Key, about: &[u8], modifier: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut context = context_header()?;
    context.extend_from_slice(modifier);
    derive(&key.master, about, &context, 64)
}

impl Secrets {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    fn keys(&self) -> Vec<(std::time::SystemTime, Key)> {
        let files = std::fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten();
        let mut keys: Vec<_> = files
            .filter(|file| {
                file.path()
                    .extension()
                    .is_some_and(|kind| kind.eq_ignore_ascii_case("xml"))
            })
            .filter_map(|file| {
                Some((
                    file.metadata().ok()?.modified().ok()?,
                    read_key(&file.path()).ok()?,
                ))
            })
            .collect();
        keys.sort_by_key(|(at, _)| *at);
        keys
    }

    /// The first key of a new installation, in a file that the C# version can read too.
    fn make_key(&self) -> anyhow::Result<Key> {
        let (id, master) = (
            crate::settings::new_id(),
            rand::random::<[[u8; 32]; 2]>().concat(),
        );
        let now = time::OffsetDateTime::now_utc();
        let date = |at: time::OffsetDateTime| {
            at.format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default()
        };
        let (from, to) = (date(now), date(now + time::Duration::days(90)));
        let text = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<key id="{id}" version="1">
  <creationDate>{from}</creationDate>
  <activationDate>{from}</activationDate>
  <expirationDate>{to}</expirationDate>
  <descriptor deserializerType="Microsoft.AspNetCore.DataProtection.AuthenticatedEncryption.ConfigurationModel.AuthenticatedEncryptorDescriptorDeserializer, Microsoft.AspNetCore.DataProtection, Version=10.0.0.0, Culture=neutral, PublicKeyToken=adb9793829ddae60">
    <descriptor>
      <encryption algorithm="AES_256_CBC" />
      <validation algorithm="HMACSHA256" />
      <masterKey p4:requiresEncryption="true" xmlns:p4="http://schemas.asp.net/2015/03/dataProtection">
        <!-- Warning: the key below is in an unencrypted form. -->
        <value>{}</value>
      </masterKey>
    </descriptor>
  </descriptor>
</key>"#,
            STANDARD.encode(master)
        );
        std::fs::create_dir_all(&self.folder)?;
        let path = self.folder.join(format!("key-{id}.xml"));
        crate::config::write_whole(&path, &text)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        read_key(&path)
    }

    pub fn show(&self, secret: &str, purpose: Purpose) -> anyhow::Result<String> {
        let bytes = URL_SAFE_NO_PAD.decode(secret.trim())?;
        ensure!(
            bytes.len() > 20 + 32 + 32 && bytes[..4] == MAGIC,
            "This is not an encrypted secret"
        );
        let (_, key) = self
            .keys()
            .into_iter()
            .find(|(_, key)| key.id == bytes[4..20])
            .context("The key of this secret is gone")?;
        let (modifier, rest) = bytes[20..].split_at(16);
        let (body, tag) = rest.split_at(rest.len() - 32);
        let keys = keys_for(&key, &about(&key, purpose), modifier)?;
        ensure!(
            bool::from(guard(&keys[32..], &[body])?.ct_eq(tag)),
            "The secret was changed"
        );
        let (start, hidden) = body.split_at(16);
        let cipher = cbc::Decryptor::<aes::Aes256>::new_from_slices(&keys[..32], start)
            .context("Wrong length")?;
        let Ok(text) = cipher.decrypt_padded_vec_mut::<Pkcs7>(hidden) else {
            bail!("The secret is broken");
        };
        Ok(String::from_utf8(text)?)
    }

    pub fn hide(&self, text: &str, purpose: Purpose) -> anyhow::Result<String> {
        let key = match self.keys().pop() {
            Some((_, key)) => key,
            None => self.make_key()?,
        };
        let about = about(&key, purpose);
        let modifier = rand::random::<[u8; 16]>();
        let start = rand::random::<[u8; 16]>();
        let keys = keys_for(&key, &about, &modifier)?;
        let mut body = start.to_vec();
        body.extend(encrypt(&keys[..32], &start, text.as_bytes())?);
        let tag = guard(&keys[32..], &[&body])?;
        let mut secret = MAGIC.to_vec();
        secret.extend_from_slice(&key.id);
        secret.extend_from_slice(&modifier);
        secret.extend(body);
        secret.extend(tag);
        Ok(URL_SAFE_NO_PAD.encode(secret))
    }
}
