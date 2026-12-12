// SPDX-License-Identifier: MIT
//! Windows Platform Crypto Provider session identity for receipt v1.
//! The local checks are provider observations. Verifying an ECDSA signature
//! proves possession of the signing key, never independent TPM attestation.
use super::Result;
use sha2::{Digest, Sha256};
use std::{
    mem::size_of,
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
};
use windows_sys::Win32::{
    Security::Cryptography::*,
    System::TpmBaseServices::{
        Tbsi_GetDeviceInfo, TPM_DEVICE_INFO, TPM_IFTYPE_EMULATOR, TPM_VERSION_20,
    },
};

const UNAVAILABLE: &str = "The Windows TPM signing provider is unavailable.";
const BAD_KEY: &str = "Windows could not establish a non-exportable TPM P-256 session key.";
const BAD_SIG: &str = "P-256 receipt signature rejected.";
const SIGN_FAILED: &str = "Windows could not sign the receipt with the selected TPM key.";

// CNG returns an owned, nonzero, pointer-sized token. Never duplicate the
// token. In particular a cloned Key must not close a sibling worker's key.
struct Handle(NCRYPT_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            NCryptFreeObject(self.0);
        }
    }
}
impl Handle {
    fn property(&self, name: *const u16) -> Option<u32> {
        let mut out = [0u8; 4];
        let mut size = 0;
        // All callers supply a static wide Windows property name.
        let status = unsafe {
            NCryptGetProperty(
                self.0,
                name,
                out.as_mut_ptr(),
                4,
                &mut size,
                NCRYPT_SILENT_FLAG,
            )
        };
        (status == 0 && size == 4).then(|| u32::from_le_bytes(out))
    }
}

struct Session {
    // Fields drop in order, so close the key before its provider.
    key: Handle,
    _provider: Handle,
}
#[derive(Clone)]
pub(super) struct Key {
    session: Arc<Mutex<Session>>,
    point: [u8; 65],
}

fn provider() -> Result<Handle> {
    let mut info = TPM_DEVICE_INFO::default();
    let mut h = 0;
    // Tbsi_GetDeviceInfo only inspects the TPM version and interface. Never
    // open the default provider or silently let CNG select a software KSP.
    unsafe {
        if Tbsi_GetDeviceInfo(
            size_of::<TPM_DEVICE_INFO>() as u32,
            (&mut info as *mut TPM_DEVICE_INFO).cast(),
        ) != 0
            || info.tpmVersion != TPM_VERSION_20
            || info.tpmInterfaceType == TPM_IFTYPE_EMULATOR
            || NCryptOpenStorageProvider(&mut h, MS_PLATFORM_CRYPTO_PROVIDER, 0) != 0
            || h == 0
        {
            return Err(UNAVAILABLE.into());
        }
    }
    let provider = Handle(h);
    let flags = provider
        .property(NCRYPT_IMPL_TYPE_PROPERTY)
        .ok_or(UNAVAILABLE)?;
    if flags & (NCRYPT_IMPL_HARDWARE_FLAG | NCRYPT_IMPL_SOFTWARE_FLAG) != NCRYPT_IMPL_HARDWARE_FLAG
    {
        return Err(UNAVAILABLE.into());
    }
    Ok(provider)
}

fn header() -> [u8; 8] {
    // BCRYPT_ECCKEY_BLOB as two little-endian ULONGs, followed by two
    // *big-endian* field elements for a public point. No private blob.
    let mut h = [0u8; 8];
    h[..4].copy_from_slice(&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    h[4..].copy_from_slice(&32u32.to_le_bytes());
    h
}

impl Key {
    pub(super) fn ephemeral() -> Result<Self> {
        let provider = provider()?;
        let mut raw = 0;
        // A NULL name makes this an ephemeral key. No machine-wide,
        // overwrite or import flags. No key store enumeration.
        if unsafe {
            NCryptCreatePersistedKey(
                provider.0,
                &mut raw,
                NCRYPT_ECDSA_P256_ALGORITHM,
                null(),
                0,
                0,
            )
        } != 0
            || raw == 0
        {
            return Err(BAD_KEY.into());
        }
        let key = Handle(raw);
        if unsafe { NCryptFinalizeKey(key.0, NCRYPT_SILENT_FLAG) } != 0
            || key.property(NCRYPT_EXPORT_POLICY_PROPERTY) != Some(0)
        {
            return Err(BAD_KEY.into());
        }
        let mut blob = [0u8; 72];
        let mut size = 0;
        if unsafe {
            NCryptExportKey(
                key.0,
                0,
                BCRYPT_ECCPUBLIC_BLOB,
                null(),
                blob.as_mut_ptr(),
                72,
                &mut size,
                NCRYPT_SILENT_FLAG,
            )
        } != 0
            || size != 72
            || blob[..8] != header()
        {
            return Err(BAD_KEY.into());
        }
        let mut point = [0; 65];
        point[0] = 4;
        point[1..].copy_from_slice(&blob[8..]);
        let _validated = Public::import(&point)?;
        Ok(Self {
            session: Arc::new(Mutex::new(Session {
                key,
                _provider: provider,
            })),
            point,
        })
    }

    pub(super) fn public(&self) -> Vec<u8> {
        self.point.to_vec()
    }

    pub(super) fn sign(&self, domain_and_body: &[u8]) -> Result<[u8; 64]> {
        let digest: [u8; 32] = Sha256::digest(domain_and_body).into();
        let mut signature = [0u8; 64];
        let mut size = 0;
        let session = self.session.lock().map_err(|_| SIGN_FAILED)?;
        // The caller supplies the exact domain separator and serialized body.
        // ES256 uses one digest and CNG returns P1363 r || s, never DER.
        let status = unsafe {
            NCryptSignHash(
                session.key.0,
                null(),
                digest.as_ptr(),
                32,
                signature.as_mut_ptr(),
                64,
                &mut size,
                NCRYPT_SILENT_FLAG,
            )
        };
        drop(session);
        if status != 0 || size != 64 {
            return Err(SIGN_FAILED.into());
        }
        // Detect an invalid provider output before a journal can advance.
        Public::import(&self.point)?.verify_digest(&digest, &signature)?;
        Ok(signature)
    }
}

struct Algorithm(BCRYPT_ALG_HANDLE);
impl Drop for Algorithm {
    fn drop(&mut self) {
        unsafe {
            BCryptCloseAlgorithmProvider(self.0, 0);
        }
    }
}
struct Public {
    key: BCRYPT_KEY_HANDLE,
    _algorithm: Algorithm,
}
impl Drop for Public {
    fn drop(&mut self) {
        unsafe {
            BCryptDestroyKey(self.key);
        }
    }
}
impl Public {
    fn import(public: &[u8]) -> Result<Self> {
        if public.len() != 65 || public[0] != 4 {
            return Err(BAD_SIG.into());
        }
        let mut blob = [0u8; 72];
        blob[..8].copy_from_slice(&header());
        blob[8..].copy_from_slice(&public[1..]);
        let mut h = null_mut();
        let mut key = null_mut();
        // Verification requires no TPM and can use a public point from a
        // trusted external pin. Import the P-256 point with validation on.
        unsafe {
            if BCryptOpenAlgorithmProvider(&mut h, BCRYPT_ECDSA_P256_ALGORITHM, null(), 0) != 0
                || h.is_null()
            {
                return Err(BAD_SIG.into());
            }
            let algorithm = Algorithm(h);
            if BCryptImportKeyPair(
                h,
                null_mut(),
                BCRYPT_ECCPUBLIC_BLOB,
                &mut key,
                blob.as_ptr(),
                72,
                0,
            ) != 0
                || key.is_null()
            {
                return Err(BAD_SIG.into());
            }
            Ok(Self {
                key,
                _algorithm: algorithm,
            })
        }
    }

    fn verify_digest(&self, digest: &[u8; 32], signature: &[u8; 64]) -> Result<()> {
        if unsafe {
            BCryptVerifySignature(
                self.key,
                null(),
                digest.as_ptr(),
                32,
                signature.as_ptr(),
                64,
                0,
            )
        } != 0
        {
            return Err(BAD_SIG.into());
        }
        Ok(())
    }
}

pub(super) fn verify(public: &[u8], domain_and_body: &[u8], signature: &[u8; 64]) -> Result<()> {
    Public::import(public)?.verify_digest(&Sha256::digest(domain_and_body).into(), signature)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn laptop_one_p256_vector_and_mutations() {
        let wire: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../eval/receipt_verifier/vectors/receipt.jsonl"
        ))
        .unwrap();
        let bytes = |field: &str| hex::decode(wire[field].as_str().unwrap()).unwrap();
        let point = bytes("public_key");
        let signature: [u8; 64] = bytes("signature").try_into().unwrap();
        let raw = bytes("body");
        assert_eq!(wire["alg"], "ES256-TPM-PCP");
        assert_eq!(
            hex::encode(Sha256::digest(&raw)),
            "8159630e5bb11a679f58a217e66cf47e820ec36380e52b6e8c4065a898cf0f55"
        );
        let message = [b"SwarmOS/receipt/v1\0".as_slice(), &raw].concat();
        verify(&point, &message, &signature).unwrap();
        assert!(verify(&point, &raw, &signature).is_err());
        assert!(verify(&point, &Sha256::digest(&message), &signature).is_err());
        assert!(verify(&point, &message, &[0; 64]).is_err());
        for bit in 0..512 {
            let mut altered = signature;
            altered[bit / 8] ^= 1 << (bit % 8);
            assert!(verify(&point, &message, &altered).is_err());
        }
    }
    #[test]
    fn refuses_wrong_or_invalid_curve_points() {
        for size in [0, 32, 33, 64, 65, 72, 97] {
            let mut invalid = vec![0; size];
            for tag in [2, 3, 4] {
                if size > 0 {
                    invalid[0] = tag;
                }
                assert!(Public::import(&invalid).is_err());
            }
        }
        let mut noncanonical = [0xff; 65];
        noncanonical[0] = 4;
        assert!(Public::import(&noncanonical).is_err());
    }
    #[test]
    #[ignore = "explicit Windows TPM test, creates only one unnamed temporary key"]
    fn ephemeral_provider_roundtrip() {
        fn assert_threadsafe<T: Clone + Send + Sync>() {}
        assert_threadsafe::<Key>();
        let key = Key::ephemeral().unwrap();
        let public = key.public();
        let worker = key.clone();
        let message = b"SwarmOS/session/test/v1\0ephemeral test";
        let thread = std::thread::spawn(move || worker.sign(message).unwrap());
        let second = key
            .sign(b"SwarmOS/session/test/v1\0another observation")
            .unwrap();
        let signature = thread.join().unwrap();
        drop(key);
        verify(&public, message, &signature).unwrap();
        assert!(verify(&public, message, &second).is_err());
    }
}
