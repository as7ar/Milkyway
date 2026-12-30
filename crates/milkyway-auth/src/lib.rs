use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use futures_util::StreamExt;
use ring::signature::{RsaPublicKeyComponents, RSA_PKCS1_2048_8192_SHA256};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::watch;
use tokio::task::JoinHandle;

pub const MOJANG_ISSUER: &str = "https://authorization.franchise.minecraft-services.net/";
pub const MOJANG_AUDIENCE: &str = "api://auth-minecraft-services/multiplayer";

const OPENID_CONFIGURATION_URL: &str =
    "https://authorization.franchise.minecraft-services.net/.well-known/openid-configuration";
const JWKS_URL: &str = "https://authorization.franchise.minecraft-services.net/.well-known/keys";
const REFRESH_INTERVAL: Duration = Duration::from_secs(30 * 60);
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_METADATA_BYTES: usize = 64 * 1024;
const MAX_JWKS_BYTES: usize = 1024 * 1024;
const MAX_TOKEN_BYTES: usize = 32 * 1024;
const CLOCK_SKEW_SECONDS: i64 = 60;

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("authentication service request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("authentication service returned invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("authentication service response exceeded its size limit")]
    ResponseTooLarge,
    #[error("unexpected Mojang OpenID metadata: {0}")]
    InvalidMetadata(&'static str),
    #[error("invalid RSA JWK: {0}")]
    InvalidJwk(&'static str),
    #[error("duplicate RSA JWK key ID")]
    DuplicateKeyId,
    #[error("JWKS contains no supported RS256 signing keys")]
    NoSupportedKeys,
    #[error("invalid base64url value in JWKS: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("invalid server identity key: {0}")]
    InvalidServerIdentityKey(String),
    #[error("failed to generate a cryptographically secure handshake salt")]
    Random,
}

#[derive(Debug, Deserialize)]
struct OpenIdConfiguration {
    issuer: String,
    jwks_uri: String,
    id_token_signing_alg_values_supported: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct JwkSet {
    keys: Vec<RsaJwk>,
}

#[derive(Debug, Deserialize)]
struct RsaJwk {
    kty: String,
    kid: Option<String>,
    alg: Option<String>,
    #[serde(rename = "use")]
    use_: Option<String>,
    n: Option<String>,
    e: Option<String>,
}

struct RsaKey {
    modulus: Vec<u8>,
    exponent: Vec<u8>,
}

#[derive(Debug, Deserialize)]
struct JwtHeader {
    alg: String,
    kid: Option<String>,
    crit: Option<Vec<String>>,
    b64: Option<bool>,
    jku: Option<String>,
    jwk: Option<Value>,
    x5u: Option<String>,
}

pub struct BedrockHandshakeSigner {
    signing_key: mcbrs_nethernet::identity::jose::SigningKey,
    x5u: String,
}

impl BedrockHandshakeSigner {
    pub fn from_pkcs8_pem(pem: &str) -> Result<Self, AuthError> {
        use p384::pkcs8::EncodePublicKey as _;

        let signing_key = mcbrs_nethernet::identity::jose::SigningKey::from_pkcs8_pem(pem)
            .map_err(|error| AuthError::InvalidServerIdentityKey(error.to_string()))?;
        let verifying_key = signing_key.verifying_key();
        let mcbrs_nethernet::identity::jose::VerifyingKey::Es384(verifying_key) = verifying_key
        else {
            return Err(AuthError::InvalidServerIdentityKey(
                "server identity key must use P-384".to_owned(),
            ));
        };
        let public_key =
            p384::PublicKey::from_sec1_bytes(verifying_key.to_encoded_point(false).as_bytes())
                .map_err(|error| AuthError::InvalidServerIdentityKey(error.to_string()))?;
        let public_key_der = public_key
            .to_public_key_der()
            .map_err(|error| AuthError::InvalidServerIdentityKey(error.to_string()))?;

        Ok(Self {
            signing_key,
            x5u: base64::engine::general_purpose::STANDARD.encode(public_key_der.as_bytes()),
        })
    }

    pub fn create_token(&self) -> Result<String, AuthError> {
        use ring::rand::SecureRandom as _;

        let mut salt = [0u8; 16];
        ring::rand::SystemRandom::new()
            .fill(&mut salt)
            .map_err(|_| AuthError::Random)?;

        let header = serde_json::json!({
            "alg": "ES384",
            "x5u": self.x5u,
        });
        let claims = serde_json::json!({
            "salt": base64::engine::general_purpose::STANDARD.encode(salt),
        });
        let header = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header)?);
        let claims = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims)?);
        let signing_input = format!("{header}.{claims}");
        let signature = self.signing_key.sign(signing_input.as_bytes());
        Ok(format!(
            "{signing_input}.{}",
            URL_SAFE_NO_PAD.encode(signature)
        ))
    }
}

pub struct MojangTokenVerifier {
    client: reqwest::Client,
    keys: RwLock<HashMap<String, RsaKey>>,
}

impl MojangTokenVerifier {
    pub async fn fetch() -> Result<Arc<Self>, AuthError> {
        let client = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("MilkyWay/0.1.0")
            .build()?;

        let metadata: OpenIdConfiguration =
            fetch_json(&client, OPENID_CONFIGURATION_URL, MAX_METADATA_BYTES).await?;
        if metadata.issuer != MOJANG_ISSUER {
            return Err(AuthError::InvalidMetadata(
                "issuer does not match the expected issuer",
            ));
        }
        if metadata.jwks_uri != JWKS_URL {
            return Err(AuthError::InvalidMetadata(
                "JWKS URI does not match the expected endpoint",
            ));
        }
        if !metadata
            .id_token_signing_alg_values_supported
            .iter()
            .any(|algorithm| algorithm == "RS256")
        {
            return Err(AuthError::InvalidMetadata(
                "RS256 is not listed as a supported signing algorithm",
            ));
        }

        let verifier = Arc::new(Self {
            client,
            keys: RwLock::new(HashMap::new()),
        });
        verifier.refresh().await?;
        Ok(verifier)
    }

    pub async fn refresh(&self) -> Result<(), AuthError> {
        let jwks: JwkSet = fetch_json(&self.client, JWKS_URL, MAX_JWKS_BYTES).await?;
        let keys = parse_jwks(jwks)?;
        let key_count = keys.len();
        *self
            .keys
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = keys;
        tracing::info!(key_count, "refreshed Mojang GameServerToken signing keys");
        Ok(())
    }

    pub fn spawn_refresh(self: Arc<Self>, mut shutdown: watch::Receiver<bool>) -> JoinHandle<()> {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(REFRESH_INTERVAL);
            interval.tick().await;

            loop {
                tokio::select! {
                    changed = shutdown.changed() => {
                        if changed.is_err() || *shutdown.borrow() {
                            break;
                        }
                    }
                    _ = interval.tick() => {
                        if let Err(error) = self.refresh().await {
                            tracing::warn!(%error, "failed to refresh Mojang signing keys; retaining the previous key set");
                        }
                    }
                }
            }
        })
    }

    fn verify_token(&self, token: &str) -> std::result::Result<Value, String> {
        if token.is_empty() || token.len() > MAX_TOKEN_BYTES {
            return Err("GameServerToken is empty or exceeds the size limit".to_owned());
        }

        let mut segments = token.split('.');
        let header_segment = segments.next().unwrap_or_default();
        let payload_segment = segments.next().unwrap_or_default();
        let signature_segment = segments.next().unwrap_or_default();
        if segments.next().is_some()
            || header_segment.is_empty()
            || payload_segment.is_empty()
            || signature_segment.is_empty()
        {
            return Err("GameServerToken is not a compact JWS".to_owned());
        }

        let header_bytes = URL_SAFE_NO_PAD
            .decode(header_segment)
            .map_err(|_| "invalid JWS header encoding".to_owned())?;
        let header: JwtHeader = serde_json::from_slice(&header_bytes)
            .map_err(|_| "invalid JWS header JSON".to_owned())?;
        if header.alg != "RS256" {
            return Err("GameServerToken must use RS256".to_owned());
        }
        if header.crit.is_some()
            || header.b64.is_some()
            || header.jku.is_some()
            || header.jwk.is_some()
            || header.x5u.is_some()
        {
            return Err("unsupported critical or remote JWS header".to_owned());
        }

        let kid = header
            .kid
            .filter(|kid| !kid.is_empty())
            .ok_or_else(|| "GameServerToken is missing its key ID".to_owned())?;
        let signature = URL_SAFE_NO_PAD
            .decode(signature_segment)
            .map_err(|_| "invalid JWS signature encoding".to_owned())?;

        let keys = self
            .keys
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let key = keys
            .get(&kid)
            .ok_or_else(|| "GameServerToken references an unknown signing key".to_owned())?;
        let signing_input = format!("{header_segment}.{payload_segment}");
        RsaPublicKeyComponents {
            n: &key.modulus,
            e: &key.exponent,
        }
        .verify(
            &RSA_PKCS1_2048_8192_SHA256,
            signing_input.as_bytes(),
            &signature,
        )
        .map_err(|_| "GameServerToken RS256 signature is invalid".to_owned())?;
        drop(keys);

        let payload_bytes = URL_SAFE_NO_PAD
            .decode(payload_segment)
            .map_err(|_| "invalid JWS payload encoding".to_owned())?;
        let claims: Value = serde_json::from_slice(&payload_bytes)
            .map_err(|_| "invalid GameServerToken claims JSON".to_owned())?;
        validate_claims(&claims)?;
        Ok(claims)
    }
}

impl milkyway_network::TokenVerifier for MojangTokenVerifier {
    fn verify(&self, token: &str) -> mcbrs_nethernet::error::Result<Value> {
        self.verify_token(token)
            .map_err(mcbrs_nethernet::error::Error::Identity)
    }
}

async fn fetch_json<T: serde::de::DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    max_bytes: usize,
) -> Result<T, AuthError> {
    let response = client.get(url).send().await?.error_for_status()?;
    if response
        .content_length()
        .is_some_and(|length| length > max_bytes as u64)
    {
        return Err(AuthError::ResponseTooLarge);
    }

    let initial_capacity = response
        .content_length()
        .unwrap_or_default()
        .min(max_bytes as u64) as usize;
    let mut body = Vec::with_capacity(initial_capacity);
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if body
            .len()
            .checked_add(chunk.len())
            .is_none_or(|length| length > max_bytes)
        {
            return Err(AuthError::ResponseTooLarge);
        }
        body.extend_from_slice(&chunk);
    }

    Ok(serde_json::from_slice(&body)?)
}

fn parse_jwks(jwks: JwkSet) -> Result<HashMap<String, RsaKey>, AuthError> {
    let mut keys = HashMap::new();
    for jwk in jwks.keys {
        if jwk.kty != "RSA"
            || jwk
                .alg
                .as_deref()
                .is_some_and(|algorithm| algorithm != "RS256")
            || jwk.use_.as_deref().is_some_and(|usage| usage != "sig")
        {
            continue;
        }

        let kid = jwk
            .kid
            .filter(|kid| !kid.is_empty())
            .ok_or(AuthError::InvalidJwk("an RS256 key is missing its key ID"))?;
        let modulus = URL_SAFE_NO_PAD.decode(
            jwk.n
                .as_deref()
                .ok_or(AuthError::InvalidJwk("an RS256 key is missing its modulus"))?,
        )?;
        let exponent = URL_SAFE_NO_PAD.decode(jwk.e.as_deref().ok_or(AuthError::InvalidJwk(
            "an RS256 key is missing its exponent",
        ))?)?;
        if !(256..=1024).contains(&modulus.len()) || exponent.is_empty() || exponent.len() > 8 {
            return Err(AuthError::InvalidJwk(
                "RSA key components are outside the supported bounds",
            ));
        }
        if keys.insert(kid, RsaKey { modulus, exponent }).is_some() {
            return Err(AuthError::DuplicateKeyId);
        }
    }

    if keys.is_empty() {
        return Err(AuthError::NoSupportedKeys);
    }
    Ok(keys)
}

fn validate_claims(claims: &Value) -> std::result::Result<(), String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "system clock is before the Unix epoch".to_owned())?
        .as_secs() as i64;
    validate_claims_at(claims, now)
}

fn validate_claims_at(claims: &Value, now: i64) -> std::result::Result<(), String> {
    if claims.get("iss").and_then(Value::as_str) != Some(MOJANG_ISSUER) {
        return Err("GameServerToken issuer is invalid".to_owned());
    }

    let audience_matches = match claims.get("aud") {
        Some(Value::String(audience)) => audience == MOJANG_AUDIENCE,
        Some(Value::Array(audiences)) => audiences
            .iter()
            .any(|audience| audience.as_str() == Some(MOJANG_AUDIENCE)),
        _ => false,
    };
    if !audience_matches {
        return Err("GameServerToken audience is invalid".to_owned());
    }

    let expiration = numeric_date(claims.get("exp"))
        .ok_or_else(|| "GameServerToken is missing a valid expiration".to_owned())?;
    if expiration <= now.saturating_sub(CLOCK_SKEW_SECONDS) {
        return Err("GameServerToken has expired".to_owned());
    }

    let issued_at = numeric_date(claims.get("iat"))
        .ok_or_else(|| "GameServerToken is missing a valid issued-at time".to_owned())?;
    if issued_at > now.saturating_add(CLOCK_SKEW_SECONDS) {
        return Err("GameServerToken issued-at time is in the future".to_owned());
    }
    if issued_at > expiration {
        return Err("GameServerToken expires before it was issued".to_owned());
    }

    if let Some(not_before) = claims.get("nbf") {
        let not_before = numeric_date(Some(not_before))
            .ok_or_else(|| "GameServerToken has an invalid not-before time".to_owned())?;
        if not_before > now.saturating_add(CLOCK_SKEW_SECONDS) {
            return Err("GameServerToken is not active yet".to_owned());
        }
        if not_before > expiration {
            return Err("GameServerToken expires before it becomes active".to_owned());
        }
    }

    let has_client_public_key = claims.get("cpk").is_some_and(|cpk| {
        cpk.is_object() || cpk.as_str().is_some_and(|value| !value.trim().is_empty())
    });
    if !has_client_public_key {
        return Err("GameServerToken is missing or has an invalid client public key".to_owned());
    }
    Ok(())
}

fn numeric_date(value: Option<&Value>) -> Option<i64> {
    value?.as_i64().or_else(|| {
        value?
            .as_u64()
            .and_then(|number| i64::try_from(number).ok())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    const TEST_MODULUS: &str = "o3DGHrf1QJOz1a0IsYFzKfuskm90E40iW_vm__AlpNFk6-YAureiIxqIb4XaP8dH_dQzTLJIDQiGGQ6eECdHxNPTP090OKLzAgJd2QASIIqtXru9F4VdZipa17zD_LZK1DMnyejCALt-Q78uLN0hObAoqcWBFaE6jzDqNUPhpssP3akYrmqxOLcHvKbIUChwfJox4oTgN5Stvpm0hRSQgW2joouvpa3Hw0AOopMJ1yXvZquUUfZoMPGzqh5lVKAUcA77BWPHf6ZFQIwUFWM9Ck64pDKkKhhRt0JQmlGg9cWa2xKXl5v1Kw2dW_HkywjCQUux2JGUyyAx20Em9UHMKw";
    const TEST_EXPONENT: &str = "AQAB";
    const VALID_TOKEN: &str = "eyJhbGciOiJSUzI1NiIsImtpZCI6Im1pbGt5d2F5LXRlc3Qta2V5IiwidHlwIjoiSldUIn0.eyJpc3MiOiJodHRwczovL2F1dGhvcml6YXRpb24uZnJhbmNoaXNlLm1pbmVjcmFmdC1zZXJ2aWNlcy5uZXQvIiwiYXVkIjoiYXBpOi8vYXV0aC1taW5lY3JhZnQtc2VydmljZXMvbXVsdGlwbGF5ZXIiLCJpYXQiOjE3NjcyMjU2MDAsImV4cCI6NDEwMjQ0NDgwMCwiY3BrIjp7Imt0eSI6IkVDIiwiY3J2IjoiUC0zODQiLCJ4IjoiQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQSIsInkiOiJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCIn0sInhpZCI6InRlc3QteHVpZCIsInhuYW1lIjoiTWlsa3lXYXlUZXN0In0.KJqy09qW8iV5RvTMFT8A43TxNMqOHg-TU70Qd_9WXWP7Z8x2Sw80WW9J5gQRjtQuT9uIM9vT8yZ3bpEjqiGzfYKJu4_LyIrWapzVOHClaBkoCWK3yuBic5lOR18_rnZR3_vFAWkKAUv6E9kHpqztdgh2D7THA0ivT7jex88MMQs0Yg0sWibPpr1utnVZM-kDPQlNDGzrCXgn2MVuSSMHKZfKSwZO9mjVpMBtu1-4OfbhiU6JInD5w9oiFAwKzrcB_n4Fep0fKtGAONatEFNqADGRmL08N4N1XgPWL_mZ_pCWsaRRqKjvVTlzpEwXQ01i23bXnFEreqsAWP7H6pKeBA";

    fn verifier() -> MojangTokenVerifier {
        let jwks = JwkSet {
            keys: vec![RsaJwk {
                kty: "RSA".to_owned(),
                kid: Some("milkyway-test-key".to_owned()),
                alg: Some("RS256".to_owned()),
                use_: Some("sig".to_owned()),
                n: Some(TEST_MODULUS.to_owned()),
                e: Some(TEST_EXPONENT.to_owned()),
            }],
        };
        MojangTokenVerifier {
            client: reqwest::Client::new(),
            keys: RwLock::new(parse_jwks(jwks).unwrap()),
        }
    }

    #[test]
    fn creates_a_verifiable_nethernet_handshake_token() {
        use base64::engine::general_purpose::STANDARD;
        use mcbrs_nethernet::identity::jose::{Jwt, SigningKey, VerifyingKey};

        let identity_key = SigningKey::generate();
        let pem = identity_key.to_pkcs8_pem().unwrap();
        let signer = BedrockHandshakeSigner::from_pkcs8_pem(&pem).unwrap();
        let token = signer.create_token().unwrap();
        let jwt = Jwt::parse(&token).unwrap();

        assert_eq!(jwt.alg(), "ES384");
        let x5u = jwt.header["x5u"].as_str().unwrap();
        let public_key = VerifyingKey::from_spki_base64(x5u).unwrap();
        jwt.verify_signature(&public_key).unwrap();

        let salt = STANDARD
            .decode(jwt.claims["salt"].as_str().unwrap())
            .unwrap();
        assert_eq!(salt.len(), 16);
    }

    #[test]
    fn verifies_a_valid_rsa_gameserver_token() {
        let claims = milkyway_network::TokenVerifier::verify(&verifier(), VALID_TOKEN).unwrap();
        assert_eq!(claims["xid"], "test-xuid");
    }

    #[test]
    fn rejects_a_tampered_signature() {
        let mut segments = VALID_TOKEN.split('.');
        let header = segments.next().unwrap();
        let payload = segments.next().unwrap();
        let signature = segments.next().unwrap();
        let mut signature = signature.as_bytes().to_vec();
        signature[0] = if signature[0] == b'A' { b'B' } else { b'A' };
        let signature = String::from_utf8(signature).unwrap();
        let token = format!("{header}.{payload}.{signature}");
        assert!(milkyway_network::TokenVerifier::verify(&verifier(), &token).is_err());
    }

    #[test]
    fn rejects_unknown_key_ids() {
        let mut segments = VALID_TOKEN.split('.');
        let _ = segments.next().unwrap();
        let payload = segments.next().unwrap();
        let signature = segments.next().unwrap();
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","kid":"unknown-key","typ":"JWT"}"#);
        let token = format!("{header}.{payload}.{signature}");
        assert!(milkyway_network::TokenVerifier::verify(&verifier(), &token).is_err());
    }

    #[test]
    fn rejects_wrong_audience_and_expired_claims() {
        let mut claims: Value = serde_json::from_str(
            r#"{"iss":"https://authorization.franchise.minecraft-services.net/","aud":"wrong","iat":1767225600,"exp":4102444800,"cpk":{}}"#,
        )
        .unwrap();
        assert!(validate_claims(&claims).is_err());

        claims["aud"] = Value::String(MOJANG_AUDIENCE.to_owned());
        claims["exp"] = Value::from(1);
        assert!(validate_claims(&claims).is_err());
    }

    fn current_unix_time() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
    }

    fn valid_claims_at(now: i64) -> Value {
        serde_json::json!({
            "iss": MOJANG_ISSUER,
            "aud": MOJANG_AUDIENCE,
            "iat": now,
            "exp": now + 3600,
            "cpk": {}
        })
    }

    #[test]
    fn rejects_missing_issued_at_claim() {
        let now = current_unix_time();
        let mut claims = valid_claims_at(now);
        claims.as_object_mut().unwrap().remove("iat");

        assert!(validate_claims(&claims).is_err());
    }

    #[test]
    fn rejects_issued_at_too_far_in_the_future() {
        let now = current_unix_time();
        let claims = valid_claims_at(now + CLOCK_SKEW_SECONDS + 1);

        assert!(validate_claims(&claims).is_err());
    }

    #[test]
    fn rejects_not_before_too_far_in_the_future() {
        let now = current_unix_time();
        let mut claims = valid_claims_at(now);
        claims["nbf"] = Value::from(now + CLOCK_SKEW_SECONDS + 1);

        assert!(validate_claims(&claims).is_err());
    }

    #[test]
    fn rejects_tokens_that_expire_before_they_are_issued_or_activated() {
        let now = 1_800_000_000;
        let mut claims = valid_claims_at(now + 50);
        claims["exp"] = Value::from(now + 30);
        assert!(validate_claims_at(&claims, now).is_err());

        let mut claims = valid_claims_at(now);
        claims["nbf"] = Value::from(now + 30);
        claims["exp"] = Value::from(now + 20);
        assert!(validate_claims_at(&claims, now).is_err());
    }

    #[test]
    fn accepts_consistent_issued_at_and_not_before_claims() {
        let now = 1_800_000_000;
        let mut claims = valid_claims_at(now - 30);
        claims["nbf"] = Value::from(now - 10);
        claims["exp"] = Value::from(now + 3600);

        assert!(validate_claims_at(&claims, now).is_ok());
    }

    #[test]
    fn accepts_audience_arrays_containing_the_expected_audience() {
        let now = current_unix_time();
        let mut claims = valid_claims_at(now);
        claims["aud"] = serde_json::json!(["api://another-service", MOJANG_AUDIENCE]);

        assert!(validate_claims(&claims).is_ok());
    }

    #[test]
    fn accepts_cpk_as_a_base64_spki_string() {
        let now = current_unix_time();
        let mut claims = valid_claims_at(now);
        claims["cpk"] = Value::String("base64-encoded-spki".to_owned());

        assert!(validate_claims(&claims).is_ok());
    }

    #[test]
    fn accepts_cpk_as_a_json_encoded_jwk_string() {
        let now = current_unix_time();
        let mut claims = valid_claims_at(now);
        claims["cpk"] = Value::String(r#"{"kty":"EC","crv":"P-384","x":"x","y":"y"}"#.to_owned());

        assert!(validate_claims(&claims).is_ok());
    }

    #[test]
    fn rejects_empty_or_non_string_cpk_values() {
        let now = current_unix_time();
        let mut claims = valid_claims_at(now);
        claims["cpk"] = Value::String("  ".to_owned());
        assert!(validate_claims(&claims).is_err());

        claims["cpk"] = Value::Bool(true);
        assert!(validate_claims(&claims).is_err());
    }
}
