//! An app whose clients read each issue's `pointer` as the fragment of a URI, `#/age`, as RFC 9457's example writes
//! it, asks its problem details for that form. RFC 6901's section 6 says how a JSON Pointer is written as one.

#[allow(dead_code, reason = "each test file uses some of the helpers")]
mod support;

use annotated::{Issue, Issues, Path, Problem, Report};
use annotated_axum::ProblemDetails;
use axum::response::IntoResponse;
use serde_json::{Value, json};
use support::json_body_of;

fn issues_of_a_blank_value_at(path: Path) -> Issues {
    let mut found = Report::new();
    found.push_issue(Issue::new(path, Problem::Required));
    found.into_result().expect_err("a report with an issue")
}

async fn pointer_answered_by(problem: ProblemDetails) -> Value {
    let body = json_body_of(problem.into_response()).await;
    body["errors"][0]["pointer"].clone()
}

#[tokio::test]
async fn the_problem_details_of_issues_list_each_pointer_as_a_uri_fragment_when_an_app_asks_for_it() {
    let issues = issues_of_a_blank_value_at(Path::root().field("members").index(1).field("name"));
    let problem = ProblemDetails::from(issues).with_pointers_as_uri_fragments();

    let response = problem.into_response();

    assert_eq!(
        json_body_of(response).await,
        json!({
            "type": "about:blank",
            "title": "Unprocessable Content",
            "status": 422,
            "errors": [
                { "pointer": "#/members/1/name", "code": "required", "params": {}, "detail": "is required" }
            ]
        })
    );
}

#[tokio::test]
async fn the_pointer_of_the_value_itself_as_a_uri_fragment_is_a_hash_alone() {
    let issues = issues_of_a_blank_value_at(Path::root());
    let problem = ProblemDetails::from(issues).with_pointers_as_uri_fragments();

    let pointer = pointer_answered_by(problem).await;

    assert_eq!(pointer, json!("#"));
}

#[tokio::test]
async fn a_pointer_as_a_uri_fragment_percent_encodes_the_characters_a_fragment_can_t_hold() {
    let issues = issues_of_a_blank_value_at(Path::root().field("labels").key(r#"50% "off" ^|\"#));
    let problem = ProblemDetails::from(issues).with_pointers_as_uri_fragments();

    let pointer = pointer_answered_by(problem).await;

    assert_eq!(pointer, json!("#/labels/50%25%20%22off%22%20%5E%7C%5C"));
}

#[tokio::test]
async fn a_pointer_as_a_uri_fragment_percent_encodes_each_byte_of_a_character_outside_ascii() {
    let issues = issues_of_a_blank_value_at(Path::root().field("labels").key("año"));
    let problem = ProblemDetails::from(issues).with_pointers_as_uri_fragments();

    let pointer = pointer_answered_by(problem).await;

    assert_eq!(pointer, json!("#/labels/a%C3%B1o"));
}

#[tokio::test]
async fn a_pointer_as_a_uri_fragment_keeps_the_characters_a_fragment_may_hold() {
    let issues = issues_of_a_blank_value_at(Path::root().field("labels").key("Ab1-._!$&'()*+,;=:@?"));
    let problem = ProblemDetails::from(issues).with_pointers_as_uri_fragments();

    let pointer = pointer_answered_by(problem).await;

    assert_eq!(pointer, json!("#/labels/Ab1-._!$&'()*+,;=:@?"));
}

#[tokio::test]
async fn a_pointer_as_a_uri_fragment_keeps_json_pointer_s_own_escapes() {
    let issues = issues_of_a_blank_value_at(Path::root().field("labels").key("m~n/o"));
    let problem = ProblemDetails::from(issues).with_pointers_as_uri_fragments();

    let pointer = pointer_answered_by(problem).await;

    assert_eq!(pointer, json!("#/labels/m~0n~1o"));
}

#[tokio::test]
async fn pointers_asked_for_as_uri_fragments_twice_are_encoded_once() {
    let issues = issues_of_a_blank_value_at(Path::root().field("labels").key("50%"));
    let problem = ProblemDetails::from(issues)
        .with_pointers_as_uri_fragments()
        .with_pointers_as_uri_fragments();

    let pointer = pointer_answered_by(problem).await;

    assert_eq!(pointer, json!("#/labels/50%25"));
}
