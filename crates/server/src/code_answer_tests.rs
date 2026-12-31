use axum::Json;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use http_body_util::BodyExt;
use serde_json::Value;

use super::CodeAnswer;

#[tokio::test]
async fn an_answer_of_more_than_256_kib_is_refused_with_the_limit_that_it_met() {
    // The two quotation marks of the text are a part of the answer.
    let of = |bytes: usize| CodeAnswer::new(Json("a".repeat(bytes - 2)), HeaderMap::new());
    let whole = of(256 * 1024).into_response();
    assert_eq!(whole.status(), StatusCode::OK);

    let refused = of(256 * 1024 + 1).into_response();
    assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(!refused.headers().contains_key(header::ETAG));
    let told = refused.into_body().collect().await.unwrap().to_bytes();
    let told: Value = serde_json::from_slice(&told).unwrap();
    assert_eq!(told["error"]["code"], "question_stopped", "{told}");
    let message = told["error"]["message"].as_str().unwrap();
    assert!(message.contains("the limit of size"), "{message}");
}
