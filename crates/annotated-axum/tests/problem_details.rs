//! `ProblemDetails` is RFC 9457 problem details, whose members an app can set to its own.

#[allow(dead_code, reason = "each test file uses some of the helpers")]
mod support;

use annotated::{Issue, Issues, Path, Problem, Validate};
use annotated_axum::ProblemDetails;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde_json::json;
use support::{content_type_of, json_body_of, text_body_of};

#[derive(Validate)]
struct NewPassword {
    #[validate(length(min = 8))]
    password: String,
}

fn issues_of_a_short_password() -> Issues {
    let new_password = NewPassword {
        password: "hunter2".to_owned(),
    };
    new_password
        .validate()
        .expect_err("a password shorter than 8 characters")
}

fn an_email_taken() -> Issue {
    Issue::new(
        Path::root().field("email"),
        Problem::custom("email_taken", "belongs to another member"),
    )
}

fn issues_of_a_short_password_found_failing_fast() -> Issues {
    let new_password = NewPassword {
        password: "hunter2".to_owned(),
    };
    new_password
        .validate_fail_fast()
        .expect_err("a password shorter than 8 characters")
}

#[tokio::test]
async fn a_problem_is_answered_with_its_status_as_problem_json() {
    let problem = ProblemDetails::new(StatusCode::CONFLICT);

    let response = problem.into_response();

    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(content_type_of(&response), "application/problem+json");
}

#[tokio::test]
async fn a_problem_has_the_type_about_blank_and_its_status_s_reason_phrase_as_its_title_by_default() {
    let problem = ProblemDetails::new(StatusCode::CONFLICT);

    let response = problem.into_response();

    assert_eq!(
        json_body_of(response).await,
        json!({ "type": "about:blank", "title": "Conflict", "status": 409 })
    );
}

#[tokio::test]
async fn a_problem_whose_status_has_no_reason_phrase_has_no_title() {
    let status_without_a_reason_phrase = StatusCode::from_u16(499).expect("a status code");
    let problem = ProblemDetails::new(status_without_a_reason_phrase);

    let response = problem.into_response();

    assert_eq!(
        json_body_of(response).await,
        json!({ "type": "about:blank", "status": 499 })
    );
}

#[tokio::test]
async fn a_problem_answers_the_members_an_app_sets() {
    let problem = ProblemDetails::new(StatusCode::CONFLICT)
        .with_type("https://example.com/problems/email-taken")
        .with_title("The email is taken")
        .with_detail(String::from("alex@example.com belongs to another member"))
        .with_instance("/members/42");

    let response = problem.into_response();

    assert_eq!(
        json_body_of(response).await,
        json!({
            "type": "https://example.com/problems/email-taken",
            "title": "The email is taken",
            "status": 409,
            "detail": "alex@example.com belongs to another member",
            "instance": "/members/42"
        })
    );
}

#[tokio::test]
async fn a_problem_answers_the_extension_members_an_app_adds() {
    let problem = ProblemDetails::new(StatusCode::FORBIDDEN)
        .with_type("https://example.com/probs/out-of-credit")
        .with_title("You do not have enough credit.")
        .with_extension("balance", 30)
        .with_extension("accounts", json!(["/account/12345", "/account/67890"]));

    let response = problem.into_response();

    assert_eq!(
        json_body_of(response).await,
        json!({
            "type": "https://example.com/probs/out-of-credit",
            "title": "You do not have enough credit.",
            "status": 403,
            "balance": 30,
            "accounts": ["/account/12345", "/account/67890"]
        })
    );
}

#[tokio::test]
async fn extension_members_follow_the_problem_s_own_in_the_order_they_were_added() {
    let problem = ProblemDetails::from(issues_of_a_short_password())
        .with_detail("choose a longer password")
        .with_instance("/members/42")
        .with_extension("zone", "eu")
        .with_extension("attempt", 2);

    let response = problem.into_response();

    assert_eq!(
        text_body_of(response).await,
        concat!(
            r#"{"type":"about:blank","title":"Unprocessable Content","status":422,"#,
            r#""detail":"choose a longer password","instance":"/members/42","#,
            r#""errors":[{"pointer":"/password","code":"length","params":{"min":8,"unit":"chars"},"#,
            r#""detail":"must be at least 8 characters long"}],"#,
            r#""zone":"eu","attempt":2}"#
        )
    );
}

#[tokio::test]
async fn an_extension_member_added_again_takes_the_new_value_in_its_place() {
    let problem = ProblemDetails::new(StatusCode::CONFLICT)
        .with_extension("zone", "eu")
        .with_extension("attempt", 2)
        .with_extension("zone", "us");

    let response = problem.into_response();

    assert_eq!(
        text_body_of(response).await,
        r#"{"type":"about:blank","title":"Conflict","status":409,"zone":"us","attempt":2}"#
    );
}

#[tokio::test]
async fn an_extension_named_as_a_member_the_problem_details_have_is_left_out() {
    let problem = ProblemDetails::new(StatusCode::CONFLICT)
        .with_extension("type", "https://example.com/problems/another")
        .with_extension("title", "Another title")
        .with_extension("status", 500)
        .with_extension("detail", "another detail")
        .with_extension("instance", "/members/7")
        .with_extension("errors", "none");

    let response = problem.into_response();

    assert_eq!(
        text_body_of(response).await,
        r#"{"type":"about:blank","title":"Conflict","status":409}"#
    );
}

#[tokio::test]
async fn the_problem_details_of_issues_keep_their_errors_under_a_type_of_the_app_s() {
    let problem = ProblemDetails::from(issues_of_a_short_password())
        .with_type("https://example.com/problems/invalid-body")
        .with_title("The body is invalid");

    let response = problem.into_response();

    assert_eq!(
        json_body_of(response).await,
        json!({
            "type": "https://example.com/problems/invalid-body",
            "title": "The body is invalid",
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
async fn the_problem_details_of_issues_cut_off_say_the_body_may_have_more_issues_than_the_ones_listed() {
    let problem = ProblemDetails::from(issues_of_a_short_password_found_failing_fast());

    let response = problem.into_response();

    assert_eq!(
        json_body_of(response).await,
        json!({
            "type": "about:blank",
            "title": "Unprocessable Content",
            "status": 422,
            "detail": "there may be more issues than the 1 listed",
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
async fn an_app_s_detail_replaces_the_one_saying_the_body_may_have_more_issues() {
    let problem =
        ProblemDetails::from(issues_of_a_short_password_found_failing_fast()).with_detail("fix the password first");

    let response = problem.into_response();

    assert_eq!(
        json_body_of(response).await,
        json!({
            "type": "about:blank",
            "title": "Unprocessable Content",
            "status": 422,
            "detail": "fix the password first",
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

#[test]
fn the_problem_details_of_issues_have_the_status_422() {
    let problem = ProblemDetails::from(issues_of_a_short_password());

    let status = problem.status();

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn the_problem_details_of_one_issue_of_an_app_s_own_list_it() {
    let problem = ProblemDetails::from(an_email_taken());

    let response = problem.into_response();

    assert_eq!(
        json_body_of(response).await,
        json!({
            "type": "about:blank",
            "title": "Unprocessable Content",
            "status": 422,
            "errors": [
                {
                    "pointer": "/email",
                    "code": "email_taken",
                    "params": {},
                    "detail": "belongs to another member"
                }
            ]
        })
    );
}

#[test]
fn the_problem_details_of_one_issue_have_the_status_422() {
    let problem = ProblemDetails::from(an_email_taken());

    let status = problem.status();

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}
