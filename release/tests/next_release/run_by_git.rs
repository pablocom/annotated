//! `git rebase --exec` in a linked worktree, and git's hooks, name their repository to every command they run. A test
//! run by one still releases a repository of its own, and leaves the one git names alone.

use crate::support::Repository;

const A_TEST_THAT_RELEASES_A_REPOSITORY: &str = "next_version::before_1_0_a_fix_releases_the_next_patch_version";

#[test]
fn a_test_run_by_git_releases_a_repository_of_its_own() {
    let named_by_git = Repository::released("0.1.0");

    let outcome = named_by_git.run_a_test_as_git_would(A_TEST_THAT_RELEASES_A_REPOSITORY);

    assert_eq!(
        outcome,
        "test next_version::before_1_0_a_fix_releases_the_next_patch_version ... ok"
    );
}

#[test]
fn a_test_run_by_git_leaves_the_repository_git_names_as_it_was() {
    let named_by_git = Repository::released("0.1.0");

    named_by_git.run_a_test_as_git_would(A_TEST_THAT_RELEASES_A_REPOSITORY);

    assert_eq!(named_by_git.commits(), "chore(repo): release 0.1.0");
    assert_eq!(named_by_git.tags(), "annotated-v0.1.0");
}
