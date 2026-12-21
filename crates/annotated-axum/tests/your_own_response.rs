//! A rejection of `ValidJson` holds the issues as data, so an app can answer them with a response of its own, or in
//! its own words, and converts into the problem details it is answered with, so an app can set their type. And
//! `ProblemDetails` answers the issues `Validate::validate` finds.

// The fields here are read from requests, and never used.
#![allow(dead_code)]

mod support;

use annotated::{Bounds, DeserializeError, Issue, Issues, Problem, Validate};
use annotated_axum::{ProblemDetails, ValidJson, ValidJsonRejection};
use axum::extract::FromRequest;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::json;
use support::{content_type_of, json_body_of};

#[derive(annotated::Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewMember {
    #[validate(required, length(max = 50))]
    full_name: String,
    #[validate(range(min = 18, max = 120))]
    age: u8,
}

/// A JSON body read by `ValidJson`, refused with the app's own response.
#[derive(FromRequest)]
#[from_request(via(ValidJson), rejection(ApiError))]
struct AppJson<T>(T);

enum ApiError {
    Invalid(Issues),
    Unreadable(ValidJsonRejection),
}

impl From<ValidJsonRejection> for ApiError {
    fn from(rejection: ValidJsonRejection) -> Self {
        match rejection {
            ValidJsonRejection::Deserialize(DeserializeError::Issues(issues)) => Self::Invalid(issues),
            rejection => Self::Unreadable(rejection),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            Self::Invalid(issues) => {
                let fields: Vec<String> = issues.iter().map(|issue| issue.path().to_string()).collect();
                let body = json!({ "message": "Some fields are wrong", "fields": fields });
                (StatusCode::BAD_REQUEST, Json(body)).into_response()
            }
            Self::Unreadable(rejection) => rejection.into_response(),
        }
    }
}

async fn add_member(AppJson(_new_member): AppJson<NewMember>) -> StatusCode {
    StatusCode::CREATED
}

/// A JSON body read by `ValidJson`, refused with problem details of the app's own type.
#[derive(FromRequest)]
#[from_request(via(ValidJson), rejection(InvalidBody))]
struct CheckedJson<T>(T);

struct InvalidBody(ProblemDetails);

impl From<ValidJsonRejection> for InvalidBody {
    fn from(rejection: ValidJsonRejection) -> Self {
        Self(ProblemDetails::from(rejection).with_type("https://example.com/problems/invalid-body"))
    }
}

impl IntoResponse for InvalidBody {
    fn into_response(self) -> Response {
        self.0.into_response()
    }
}

async fn add_checked_member(CheckedJson(_new_member): CheckedJson<NewMember>) -> StatusCode {
    StatusCode::CREATED
}

/// A JSON body read by `ValidJson`, whose issues are answered in the app's own words.
#[derive(FromRequest)]
#[from_request(via(ValidJson), rejection(BodyRefusedInOurWords))]
struct JsonRefusedInOurWords<T>(T);

struct BodyRefusedInOurWords(ProblemDetails);

impl From<ValidJsonRejection> for BodyRefusedInOurWords {
    fn from(rejection: ValidJsonRejection) -> Self {
        let problem = match rejection {
            ValidJsonRejection::Deserialize(DeserializeError::Issues(issues)) => {
                ProblemDetails::from(issues.map(in_our_words))
            }
            rejection => ProblemDetails::from(rejection),
        };
        Self(problem.with_type("https://example.com/problems/invalid-body"))
    }
}

fn in_our_words(issue: Issue) -> Issue {
    match issue.problem() {
        Problem::Missing => issue.with_message("the field is missing"),
        Problem::Length {
            bounds: Bounds::AtMost(_),
            ..
        } => issue.with_message("the field has at most {max} characters"),
        _ => issue,
    }
}

impl IntoResponse for BodyRefusedInOurWords {
    fn into_response(self) -> Response {
        self.0.into_response()
    }
}

async fn add_member_refused_in_our_words(
    JsonRefusedInOurWords(_new_member): JsonRefusedInOurWords<NewMember>,
) -> StatusCode {
    StatusCode::CREATED
}

#[derive(serde::Deserialize, Validate)]
#[serde(rename_all = "camelCase")]
struct NewPassword {
    #[validate(length(min = 8))]
    password: String,
}

async fn change_password(Json(new_password): Json<NewPassword>) -> Result<StatusCode, ProblemDetails> {
    new_password.validate()?;
    Ok(StatusCode::NO_CONTENT)
}

#[tokio::test]
async fn issues_can_be_answered_with_a_response_of_your_own() {
    let app = Router::new().route("/", post(add_member));

    let response = support::post(app, "application/json", r#"{ "fullName": "  ", "age": 12 }"#).await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_body_of(response).await,
        json!({ "message": "Some fields are wrong", "fields": ["fullName", "age"] })
    );
}

#[tokio::test]
async fn a_rejection_of_your_own_can_refuse_the_rest_as_valid_json_does() {
    let app = Router::new().route("/", post(add_member));

    let response = support::post(app, "application/json", "not json").await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(content_type_of(&response), "application/problem+json");
    assert_eq!(
        json_body_of(response).await,
        json!({
            "type": "about:blank",
            "title": "Bad Request",
            "status": 400,
            "detail": "the body is not JSON: syntax error at line 1 column 2"
        })
    );
}

#[tokio::test]
async fn issues_found_by_validate_are_answered_as_problem_details() {
    let app = Router::new().route("/", post(change_password));

    let response = support::post(app, "application/json", r#"{ "password": "hunter2" }"#).await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(content_type_of(&response), "application/problem+json");
    assert_eq!(
        json_body_of(response).await,
        json!({
            "type": "about:blank",
            "title": "Unprocessable Content",
            "status": 422,
            "errors": [
                {
                    "pointer": "/password",
                    "code": "length",
                    "params": { "min": 8, "unit": "chars" },
                    "detail": "must be at least 8 characters long"
                }
            ]
        })
    );
}

#[tokio::test]
async fn a_refusal_can_be_answered_as_problem_details_of_a_type_of_your_own() {
    let app = Router::new().route("/", post(add_checked_member));

    let response = support::post(app, "application/json", r#"{ "fullName": "Alex Morgan", "age": 12 }"#).await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(content_type_of(&response), "application/problem+json");
    assert_eq!(
        json_body_of(response).await,
        json!({
            "type": "https://example.com/problems/invalid-body",
            "title": "Unprocessable Content",
            "status": 422,
            "errors": [
                {
                    "pointer": "/age",
                    "code": "range",
                    "params": { "min": 18, "max": 120 },
                    "detail": "must be between 18 and 120"
                }
            ]
        })
    );
}

#[tokio::test]
async fn issues_can_be_answered_in_words_of_your_own() {
    let app = Router::new().route("/", post(add_member_refused_in_our_words));
    let a_name_of_51_characters = r#"{ "fullName": "Maximiliana Alexandrina Wilhelmina von Hohenzollern" }"#;

    let response = support::post(app, "application/json", a_name_of_51_characters).await;

    assert_eq!(
        json_body_of(response).await,
        json!({
            "type": "https://example.com/problems/invalid-body",
            "title": "Unprocessable Content",
            "status": 422,
            "errors": [
                {
                    "pointer": "/fullName",
                    "code": "length",
                    "params": { "max": 50, "unit": "chars" },
                    "detail": "the field has at most 50 characters"
                },
                {
                    "pointer": "/age",
                    "code": "missing",
                    "params": {},
                    "detail": "the field is missing"
                }
            ]
        })
    );
}
