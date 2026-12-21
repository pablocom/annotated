//! An app says the issues of a validation its own way before it answers them: `Issues::map` returns them with each
//! one as a function changes it, in the same order and as complete as they were.

use annotated::{Issue, Path, Validate};

#[derive(Validate)]
#[serde(rename_all = "camelCase")]
struct NewMember {
    #[validate(required)]
    full_name: String,
    #[validate(length(max = 20))]
    bio: String,
}

fn a_member_without_a_name_and_with_a_long_bio() -> NewMember {
    NewMember {
        full_name: String::new(),
        bio: "Climbs, bakes and plays the cello.".to_owned(),
    }
}

#[test]
fn mapped_issues_are_each_the_issue_the_function_returns_in_the_same_order() {
    let issues = a_member_without_a_name_and_with_a_long_bio().validate().unwrap_err();

    let mapped = issues.map(|issue| Issue::new(Path::root().field("members").index(0), issue.problem().clone()));

    assert_eq!(
        mapped.to_string(),
        "members[0]: is required\nmembers[0]: must be at most 20 characters long"
    );
}

#[test]
fn a_mapped_issue_takes_the_message_the_function_gives_it_filled_from_its_problem_s_parameters() {
    let member = NewMember {
        full_name: "Alex".to_owned(),
        bio: "Climbs, bakes and plays the cello.".to_owned(),
    };
    let issues = member.validate().unwrap_err();

    let reworded = issues.map(|issue| issue.with_message("use {max} characters or fewer"));

    assert_eq!(reworded.to_string(), "bio: use 20 characters or fewer");
}

#[test]
fn complete_issues_are_still_complete_once_mapped() {
    let issues = a_member_without_a_name_and_with_a_long_bio().validate().unwrap_err();

    let mapped = issues.map(|issue| issue.with_message("fix this field"));

    assert!(mapped.is_complete());
}

#[test]
fn issues_cut_off_at_their_limit_are_still_incomplete_once_mapped() {
    let issues = a_member_without_a_name_and_with_a_long_bio()
        .validate_fail_fast()
        .unwrap_err();

    let mapped = issues.map(|issue| issue.with_message("fix this field"));

    assert!(!mapped.is_complete());
}
