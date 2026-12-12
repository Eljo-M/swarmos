// SPDX-License-Identifier: MIT
mod pcp;
#[cfg(test)]
mod tests;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
use zeroize::{Zeroize, Zeroizing};

pub type Result<T> = std::result::Result<T, String>;
pub fn hash(data: impl AsRef<[u8]>) -> String {
    hex::encode(Sha256::digest(data))
}
pub fn bytes(v: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|e| e.to_string())
}
pub fn create(path: &Path, data: &[u8]) -> Result<()> {
    let mut f = fs::File::create_new(path).map_err(|e| e.to_string())?;
    f.write_all(data)
        .and_then(|_| f.sync_all())
        .map_err(|e| e.to_string())
}
pub(crate) fn dpapi(data: &[u8], seal: bool) -> Result<Zeroizing<Vec<u8>>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into().map_err(|_| "Invalid key size")?,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // DPAPI owns the allocated output until LocalFree. Never allow an interactive prompt.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err("Windows could not unlock the local signing identity.".into());
        }
        let slice = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let out = Zeroizing::new(slice.to_vec());
        slice.zeroize();
        LocalFree(output.pbData.cast());
        Ok(out)
    }
}
fn software(dir: &Path) -> Result<SigningKey> {
    let path = dir.join("device.dpapi");
    if !path.exists() {
        let k = SigningKey::generate(&mut OsRng);
        let raw = Zeroizing::new(k.to_bytes());
        create(&path, &dpapi(&raw[..], true)?)?;
    }
    let sealed = crate::dispatch::read_output(&path, 16384)
        .map_err(|_| "Could not read the protected receipt key.")?;
    let plain = dpapi(&sealed, false)?;
    Ok(SigningKey::from_bytes(
        plain
            .as_slice()
            .try_into()
            .map_err(|_| "Invalid device key")?,
    ))
}
const DOMAIN: &[u8] = b"SwarmOS/receipt/v1\0";
const ED: &str = "Ed25519-SW";
const PCP: &str = "ES256-TPM-PCP";

#[derive(Clone)]
enum Private {
    Platform(pcp::Key),
    Software(SigningKey),
}
#[derive(Clone)]
pub struct Identity(Private);
impl From<SigningKey> for Identity {
    fn from(key: SigningKey) -> Self {
        Self(Private::Software(key))
    }
}
impl Identity {
    pub(crate) fn public_key(&self) -> String {
        match &self.0 {
            Private::Platform(key) => hex::encode(key.public()),
            Private::Software(key) => hex::encode(key.verifying_key().to_bytes()),
        }
    }
    fn sign(&self, body: &[u8]) -> Result<(&'static str, [u8; 64])> {
        let input = [DOMAIN, body].concat();
        match &self.0 {
            Private::Platform(key) => Ok((PCP, key.sign(&input)?)),
            Private::Software(key) => Ok((ED, key.sign(&input).to_bytes())),
        }
    }
}

fn platform_session() -> Result<pcp::Key> {
    // Resolve the provider and self-test before the first observation. The
    // self-test is not a receipt and cannot validate in the receipt domain.
    let key = pcp::Key::ephemeral()?;
    let mut sample = b"SwarmOS/session-key-check/v1\0".to_vec();
    sample.extend_from_slice(&rand::random::<[u8; 32]>());
    let sig = key.sign(&sample)?;
    pcp::verify(&key.public(), &sample, &sig)?;
    Ok(key)
}

/// A session has exactly one backend. A signing failure after initialization
/// propagates to the operation. It must never trigger a mid-chain downgrade.
/// The ephemeral platform key rotates on process exit. Existing receipt files
/// can always be verified with their independently retained public anchors.
pub fn identity(dir: &Path) -> Result<Identity> {
    crate::audit::directory(dir)?;
    #[cfg(not(test))]
    {
        static SESSION: std::sync::OnceLock<Option<pcp::Key>> = std::sync::OnceLock::new();
        if let Some(key) = SESSION.get_or_init(|| platform_session().ok()) {
            return Ok(Identity(Private::Platform(key.clone())));
        }
    }
    software(dir).map(Identity::from)
}

// The independent anchor pins both the exact public key and its algorithm.
// Decode according to the v1 key encodings, never an algorithm chosen by a
// single untrusted envelope. No TPM is required to verify another PC's logs.
enum Trust {
    Platform([u8; 65]),
    Software(VerifyingKey),
}
impl Trust {
    fn parse(s: &str) -> Result<Self> {
        let bad = "Invalid receipt key.";
        if s.len() == 64 {
            let key = VerifyingKey::from_bytes(&raw(s)?).map_err(|_| bad)?;
            if key.is_weak() {
                return Err(bad.into());
            }
            return Ok(Self::Software(key));
        }
        if s.len() != 130 || !s.starts_with("04") || s.bytes().any(|b| b.is_ascii_uppercase()) {
            return Err(bad.into());
        }
        let mut public = [0u8; 65];
        hex::decode_to_slice(s, &mut public).map_err(|_| bad)?;
        Ok(Self::Platform(public))
    }
    fn algorithm(&self) -> &'static str {
        match self {
            Self::Software(_) => ED,
            Self::Platform(_) => PCP,
        }
    }
    fn verify(&self, body: &[u8], signature: &[u8; 64]) -> Result<()> {
        let input = [DOMAIN, body].concat();
        match self {
            Self::Platform(public) => pcp::verify(public, &input, signature),
            Self::Software(key) => key
                .verify_strict(&input, &Signature::from_bytes(signature))
                .map_err(|_| "Receipt signature rejected.".into()),
        }
    }
}
fn raw(d: &str) -> Result<[u8; 32]> {
    if d.len() != 64
        || d.bytes()
            .any(|x| !x.is_ascii_hexdigit() || x.is_ascii_uppercase())
    {
        return Err("Invalid digest".into());
    }
    let mut buf = [0; 32];
    hex::decode_to_slice(d, &mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}
fn root(leaves: &[[u8; 32]]) -> String {
    let mut level = leaves.to_vec();
    while level.len() > 1 {
        level = level
            .chunks(2)
            .map(|p| {
                if p.len() == 1 {
                    p[0]
                } else {
                    Sha256::new()
                        .chain_update([1])
                        .chain_update(p[0])
                        .chain_update(p[1])
                        .finalize()
                        .into()
                }
            })
            .collect();
    }
    hex::encode(level[0])
}
fn leaf(d: &str) -> Result<[u8; 32]> {
    Ok(Sha256::new()
        .chain_update([0])
        .chain_update(raw(d)?)
        .finalize()
        .into())
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub v: u8,
    pub run: String,
    pub nonce: String,
    pub public_key: String,
    pub final_hash: String,
    pub count: usize,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    alg: String,
    public_key: String,
    body: String,
    signature: String,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Body {
    pub v: u8,
    pub run: String,
    pub seq: usize,
    pub nonce: String,
    pub plan_hash: String,
    pub pre_state_hash: String,
    pub post_state_hash: String,
    pub tool_invocations: Vec<String>,
    pub policy_proof: String,
    pub rollback_pointer: String,
    pub previous: String,
    pub merkle_root: String,
    pub status: String,
}
pub struct Chain {
    key: Identity,
    leaves: Vec<[u8; 32]>,
    pub anchor: Anchor,
    file: fs::File,
    failed: bool,
}
impl Chain {
    pub fn new(path: &Path, run: &str, nonce: &str, key: impl Into<Identity>) -> Result<Self> {
        raw(nonce)?;
        let key = key.into();
        let anchor = Anchor {
            v: 1,
            run: run.to_string(),
            nonce: nonce.to_string(),
            public_key: key.public_key(),
            final_hash: "0".repeat(64),
            count: 0,
        };
        Ok(Self {
            file: fs::File::create_new(path).map_err(|e| e.to_string())?,
            key,
            anchor,
            leaves: vec![],
            failed: false,
        })
    }
    pub fn record(
        &mut self,
        plan: &str,
        policy: &str,
        before: &str,
        after: &str,
        tool: &str,
        status: &str,
        rollback: &str,
    ) -> Result<()> {
        if self.failed {
            return Err("Receipt log interrupted. Start a new run.".into());
        }
        let a = &mut self.anchor;
        let next = leaf(after)?;
        self.leaves.push(next);
        let merkle_root = root(&self.leaves);
        self.leaves.pop();
        let b = Body {
            v: 1,
            run: a.run.clone(),
            seq: a.count,
            nonce: a.nonce.clone(),
            plan_hash: plan.into(),
            pre_state_hash: before.into(),
            post_state_hash: after.into(),
            tool_invocations: vec![tool.into()],
            policy_proof: policy.into(),
            rollback_pointer: rollback.into(),
            previous: a.final_hash.clone(),
            merkle_root,
            status: status.into(),
        };
        let body = bytes(&b)?;
        self.failed = true;
        let (alg, sig) = self.key.sign(&body)?;
        let mut line = bytes(&Envelope {
            alg: alg.into(),
            public_key: a.public_key.clone(),
            body: hex::encode(&body),
            signature: hex::encode(sig),
        })?;
        line.push(10);
        self.file
            .write_all(&line)
            .and_then(|_| self.file.sync_data())
            .map_err(|e| e.to_string())?;
        self.leaves.push(next);
        self.failed = false;
        a.final_hash = hash(body);
        a.count += 1;
        Ok(())
    }
}
pub fn verify(input: &[u8], a: &Anchor) -> Result<Vec<Body>> {
    let fail = || "Receipt chain rejected".to_string();
    if a.v != 1
        || a.count == 0
        || a.count > 4096
        || input.len() > 32 * 1024 * 1024
        || !input.ends_with(b"\n")
        || a.run.is_empty()
        || a.run.len() > 96
        || !a
            .run
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || v == b'-' || v == b'_')
    {
        return Err(fail());
    }
    raw(&a.nonce)?;
    raw(&a.final_hash)?;
    let key = Trust::parse(&a.public_key).map_err(|_| fail())?;
    let mut last = "0".repeat(64);
    let mut leaves = vec![];
    let mut records = vec![];
    for line in input[..input.len() - 1].split(|b| *b == 10) {
        if records.len() >= a.count || line.len() > 35000 {
            return Err(fail());
        }
        let e: Envelope = serde_json::from_slice(line).map_err(|_| fail())?;
        if e.alg != key.algorithm()
            || e.public_key != a.public_key
            || e.body.len() > 32768
            || e.signature.len() != 128
            || e.body
                .bytes()
                .chain(e.signature.bytes())
                .any(|b| b.is_ascii_uppercase())
        {
            return Err(fail());
        }
        let body = hex::decode(e.body).map_err(|_| fail())?;
        let mut sig = [0u8; 64];
        hex::decode_to_slice(e.signature, &mut sig).map_err(|_| fail())?;
        key.verify(&body, &sig).map_err(|_| fail())?;
        let b: Body = serde_json::from_slice(&body).map_err(|_| fail())?;
        let printable =
            |s: &str| !s.is_empty() && s.len() <= 256 && s.bytes().all(|c| (32..=126).contains(&c));
        raw(&b.plan_hash)?;
        raw(&b.policy_proof)?;
        raw(&b.pre_state_hash)?;
        leaves.push(leaf(&b.post_state_hash)?);
        if b.v != 1
            || b.previous != last
            || b.run != a.run
            || b.nonce != a.nonce
            || b.seq != records.len()
            || root(&leaves) != b.merkle_root
            || !matches!(
                b.status.as_str(),
                "observed"
                    | "prepared"
                    | "applied"
                    | "verified"
                    | "restored"
                    | "blocked"
                    | "failed"
            )
            || !printable(&b.rollback_pointer)
            || !(1..=8).contains(&b.tool_invocations.len())
            || !b.tool_invocations.iter().all(|x| printable(x))
        {
            return Err(fail());
        }
        last = hash(&body);
        records.push(b)
    }
    if last != a.final_hash || records.len() != a.count {
        return Err(fail());
    }
    Ok(records)
}
