//! vetKeys for salary, date of birth and home address (#78): Candid types and
//! the calls to the management canister.

use crate::api::ApiError;
use bos_core::sensitive as s;
use candid::CandidType;
use serde::Deserialize;

/// The vetKD master key: `key_1` is the production key on mainnet (staging uses
/// it too, so staging tests the real thing). A canister environment variable
/// `VETKD_KEY_NAME` overrides it (local replicas offer `dfx_test_key`).
pub fn key_name() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let name = "VETKD_KEY_NAME";
        if ic_cdk::api::env_var_name_exists(name) {
            return ic_cdk::api::env_var_value(name);
        }
    }
    "key_1".to_string()
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensitiveKeyFor {
    /// A company's HR key; empty version is the current one.
    Company {
        company_id: u64,
        version: Option<u32>,
    },
    /// Your own key.
    Me,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SensitiveKey {
    /// The vetKey, encrypted to the transport key you sent.
    pub encrypted_key: Vec<u8>,
    /// The derivation input, to verify the key and to encrypt to.
    pub identity: Vec<u8>,
    pub version: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SealedView {
    pub company_id: u64,
    pub hr_version: u32,
    pub hr_ciphertext: Vec<u8>,
    pub self_ciphertext: Option<Vec<u8>>,
    pub updated_at_ns: u64,
    pub hr_can_open: bool,
    pub person_id: u64,
}

impl From<s::Sealed> for SealedView {
    fn from(v: s::Sealed) -> Self {
        Self {
            person_id: v.person_id as u64,
            company_id: v.company_id as u64,
            hr_version: v.hr_version,
            hr_ciphertext: v.hr_ciphertext,
            self_ciphertext: v.self_ciphertext,
            updated_at_ns: v.updated_at_ns,
            hr_can_open: v.hr_can_open,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SaveSensitive {
    pub person_id: u64,
    pub company_id: u64,
    pub hr_version: u32,
    pub hr_ciphertext: Vec<u8>,
    pub self_ciphertext: Vec<u8>,
}

/// Public facts for encrypting in the browser: the derived public key and the
/// identities' format.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SensitivePublicKey {
    pub public_key: Vec<u8>,
}

#[cfg(target_arch = "wasm32")]
fn key_id() -> ic_cdk_management_canister::VetKDKeyId {
    ic_cdk_management_canister::VetKDKeyId {
        curve: ic_cdk_management_canister::VetKDCurve::Bls12_381_G2,
        name: key_name(),
    }
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static PUBLIC_KEY: std::cell::RefCell<Option<Vec<u8>>> = const { std::cell::RefCell::new(None) };
}

/// The canister's derived public key for the sensitive-fields context (cached).
pub async fn public_key() -> Result<Vec<u8>, ApiError> {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(k) = PUBLIC_KEY.with_borrow(|k| k.clone()) {
            return Ok(k);
        }
        let r = ic_cdk_management_canister::vetkd_public_key(
            &ic_cdk_management_canister::VetKDPublicKeyArgs {
                canister_id: None,
                context: s::CONTEXT.to_vec(),
                key_id: key_id(),
            },
        )
        .await
        .map_err(|_| ApiError::Invalid("the key service didn't answer; try again".into()))?;
        PUBLIC_KEY.with_borrow_mut(|k| *k = Some(r.public_key.clone()));
        Ok(r.public_key)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Ok(vec![])
    }
}

/// Derives the key for `identity`, encrypted to `transport_public_key`.
pub async fn derive(identity: Vec<u8>, transport_public_key: Vec<u8>) -> Result<Vec<u8>, ApiError> {
    #[cfg(target_arch = "wasm32")]
    {
        let r = ic_cdk_management_canister::vetkd_derive_key(
            &ic_cdk_management_canister::VetKDDeriveKeyArgs {
                input: identity,
                context: s::CONTEXT.to_vec(),
                transport_public_key,
                key_id: key_id(),
            },
        )
        .await
        .map_err(|_| ApiError::Invalid("the key service didn't answer; try again".into()))?;
        Ok(r.encrypted_key)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (identity, transport_public_key);
        Ok(vec![])
    }
}
