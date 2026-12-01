use std::time::Duration;

use jiff::Timestamp;
use synd_auth::jwt;

use crate::{TEST_EMAIL, private_key_buff};

pub(super) const DUMMY_GOOGLE_JWT_KEY_ID: &str = "dummy-google-jwt-kid-1";
pub const DUMMY_GOOGLE_CLIENT_ID: &str = "dummy_google_client_id";

pub(super) fn google_test_jwt() -> String {
    let header = jsonwebtoken::Header {
        typ: Some("JST".into()),
        // google use Allgorithm::RS256, but our testing private key use ECDSA
        alg: jsonwebtoken::Algorithm::ES256,
        kid: Some(DUMMY_GOOGLE_JWT_KEY_ID.to_owned()),
        ..Default::default()
    };
    let encoding_key =
        jsonwebtoken::EncodingKey::from_ec_pem(private_key_buff().as_slice()).unwrap();
    let iat = Timestamp::now();
    let exp = iat + Duration::from_hours(1);
    let claims = jwt::google::Claims {
        iss: "https://accounts.google.com".into(),
        azp: DUMMY_GOOGLE_CLIENT_ID.to_owned(),
        aud: DUMMY_GOOGLE_CLIENT_ID.to_owned(),
        sub: "123456789".into(),
        email: TEST_EMAIL.to_owned(),
        email_verified: true,
        iat: iat.as_second(),
        exp: exp.as_second(),
    };

    jsonwebtoken::encode(&header, &claims, &encoding_key).unwrap()
}

/// Return encoded expired jwt and `expired_at`
pub fn google_expired_jwt() -> (String, Timestamp) {
    let header = jsonwebtoken::Header {
        typ: Some("JST".into()),
        // google use Allgorithm::RS256, but our testing private key use ECDSA
        alg: jsonwebtoken::Algorithm::ES256,
        kid: Some(DUMMY_GOOGLE_JWT_KEY_ID.to_owned()),
        ..Default::default()
    };
    let encoding_key =
        jsonwebtoken::EncodingKey::from_ec_pem(private_key_buff().as_slice()).unwrap();
    let iat = Timestamp::now() - Duration::from_hours(24);
    let exp = iat + Duration::from_hours(1);
    let claims = jwt::google::Claims {
        iss: "https://accounts.google.com".into(),
        azp: DUMMY_GOOGLE_CLIENT_ID.to_owned(),
        aud: DUMMY_GOOGLE_CLIENT_ID.to_owned(),
        sub: "123456789".into(),
        email: TEST_EMAIL.to_owned(),
        email_verified: true,
        iat: iat.as_second(),
        exp: exp.as_second(),
    };

    (
        jsonwebtoken::encode(&header, &claims, &encoding_key).unwrap(),
        exp,
    )
}
