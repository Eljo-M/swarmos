// SPDX-License-Identifier: MIT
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
pub fn identity(dir: &Path) -> Result<SigningKey> {
    let path = dir.join("device.dpapi");
    if !path.exists() {
        let k = SigningKey::generate(&mut OsRng);
        let raw = Zeroizing::new(k.to_bytes());
        create(&path, &dpapi(&raw[..], true)?)?;
    }
    let sealed = fs::read(path).map_err(|e| e.to_string())?;
    let plain = dpapi(&sealed, false)?;
    Ok(SigningKey::from_bytes(
        plain
            .as_slice()
            .try_into()
            .map_err(|_| "Invalid device key")?,
    ))
}
const DOMAIN: &[u8] = b"SwarmOS/receipt/v1\0";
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
    key: SigningKey,
    leaves: Vec<[u8; 32]>,
    pub anchor: Anchor,
    file: fs::File,
}
impl Chain {
    pub fn new(path: &Path, run: &str, nonce: &str, key: SigningKey) -> Result<Self> {
        raw(nonce)?;
        let anchor = Anchor {
            v: 1,
            run: run.to_string(),
            nonce: nonce.to_string(),
            public_key: hex::encode(key.verifying_key().to_bytes()),
            final_hash: "0".repeat(64),
            count: 0,
        };
        Ok(Self {
            file: fs::File::create_new(path).map_err(|e| e.to_string())?,
            key,
            anchor,
            leaves: vec![],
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
        let a = &mut self.anchor;
        self.leaves.push(leaf(after)?);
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
            merkle_root: root(&self.leaves),
            status: status.into(),
        };
        let body = bytes(&b)?;
        let sig = self.key.sign(&[DOMAIN, &body].concat());
        let mut line = bytes(&Envelope {
            alg: "Ed25519-SW".into(),
            public_key: a.public_key.clone(),
            body: hex::encode(&body),
            signature: hex::encode(sig.to_bytes()),
        })?;
        line.push(10);
        self.file
            .write_all(&line)
            .and_then(|_| self.file.sync_data())
            .map_err(|e| e.to_string())?;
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
    let key = VerifyingKey::from_bytes(&raw(&a.public_key)?).map_err(|_| fail())?;
    let mut last = "0".repeat(64);
    let mut leaves = vec![];
    let mut records = vec![];
    for line in input[..input.len() - 1].split(|b| *b == 10) {
        if records.len() >= a.count || line.len() > 35000 {
            return Err(fail());
        }
        let e: Envelope = serde_json::from_slice(line).map_err(|_| fail())?;
        if e.alg != "Ed25519-SW"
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
        let sig = Signature::from_slice(&hex::decode(e.signature).map_err(|_| fail())?)
            .map_err(|_| fail())?;
        key.verify_strict(&[DOMAIN, &body].concat(), &sig)
            .map_err(|_| fail())?;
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
