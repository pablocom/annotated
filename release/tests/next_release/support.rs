use std::process::Command;
use std::sync::OnceLock;
use std::{env, fs};

use tempfile::TempDir;

const CODE_OF_THE_CRATES: &str = "crates/annotated/src/lib.rs";
const DAY_OF_THE_RELEASE: &str = "2026-11-13";

pub struct Repository {
    directory: TempDir,
    annotated_version: String,
}

impl Repository {
    pub fn released(version: &str) -> Self {
        let repository = Self {
            directory: TempDir::new().expect("a temporary directory is created"),
            annotated_version: version.to_owned(),
        };
        repository.git(&["init", "--quiet", "--initial-branch=main"]);
        repository.write("Cargo.toml", &format!("[workspace.package]\nversion = \"{version}\"\n"));
        repository.write(
            "crates/annotated/Cargo.toml",
            &format!(
                "[dependencies]\nannotated-derive = {{ version = \"={version}\", path = \"../annotated-derive\" }}\n"
            ),
        );
        repository.write(CODE_OF_THE_CRATES, "");
        repository.write("Cargo.lock", &lock_file(version));
        repository.write("benchmarks/Cargo.lock", &lock_file(version));
        repository.write("serde-json-features/Cargo.lock", &lock_file(version));
        repository.write("CHANGELOG.md", &changelog(version));
        repository.commit(&format!("chore(repo): release {version}"));
        repository.git(&["tag", &format!("annotated-v{version}")]);
        repository
    }

    /// A crate in `crates/` with a version of its own, released at `version` and tagged `{name}-v{version}`.
    pub fn release_on_its_own(&self, name: &str, version: &str) {
        self.add_on_its_own(name, version);
        self.commit(&format!("chore(repo): release {name}-v{version}"));
        self.git(&["tag", &format!("{name}-v{version}")]);
    }

    /// A crate in `crates/` with a version of its own, that has never been released.
    pub fn add_on_its_own(&self, name: &str, version: &str) {
        let annotated_version = &self.annotated_version;
        self.write(
            &format!("crates/{name}/Cargo.toml"),
            &format!(
                "[package]\nname = \"{name}\"\nversion = \"{version}\"\n\n[dependencies]\nannotated = {{ version = \"{annotated_version}\", path = \"../annotated\" }}\n"
            ),
        );
        self.write(&format!("crates/{name}/src/lib.rs"), "");
        self.write(
            &format!("crates/{name}/CHANGELOG.md"),
            &changelog_tagged(version, &format!("{name}-v")),
        );
        let lock_file = self.read("Cargo.lock");
        self.write(
            "Cargo.lock",
            &format!("{lock_file}\n[[package]]\nname = \"{name}\"\nversion = \"{version}\"\n"),
        );
    }

    /// A commit to the crates' code that says what users can notice under Unreleased, as every such commit has to.
    pub fn commit_to_the_crates(&self, message: &str) {
        self.commit_noting("### Changed\n\n- A change that users can notice.", message);
    }

    pub fn commit_noting(&self, unreleased_changes: &str, message: &str) {
        self.note_unreleased_changes("CHANGELOG.md", unreleased_changes);
        self.commit_changing(CODE_OF_THE_CRATES, message);
    }

    /// A commit to the code of the crate `name`, released on its own, that says what users can notice in its changelog.
    pub fn commit_to_the_crate(&self, name: &str, message: &str) {
        self.note_unreleased_changes(
            &format!("crates/{name}/CHANGELOG.md"),
            "### Changed\n\n- A change that users can notice.",
        );
        self.commit_changing(&format!("crates/{name}/src/lib.rs"), message);
    }

    pub fn note_unreleased_changes(&self, changelog: &str, unreleased_changes: &str) {
        let noted = self.read(changelog).replacen(
            "## [Unreleased]\n",
            &format!("## [Unreleased]\n\n{unreleased_changes}\n"),
            1,
        );
        self.write(changelog, &noted);
    }

    /// Commits what a release wrote, as CI does, without the tag that publishing it would add.
    pub fn commit_the_release_without_publishing_it(&self) {
        self.commit("chore(repo): release");
    }

    pub fn commit_changing(&self, path: &str, message: &str) {
        let grown = format!(
            "{}\n",
            fs::read_to_string(self.directory.path().join(path)).unwrap_or_default()
        );
        self.write(path, &grown);
        self.commit(message);
    }

    pub fn write_next_release(&self) -> Result<String, String> {
        self.run_annotated_release(&[DAY_OF_THE_RELEASE])
    }

    pub fn write_next_release_on(&self, day: &str) -> Result<String, String> {
        self.run_annotated_release(&[day])
    }

    pub fn write_next_release_without_its_day(&self) -> Result<String, String> {
        self.run_annotated_release(&[])
    }

    /// Runs the test `name` of this suite as git runs a command of `rebase --exec` in a linked worktree, or a hook:
    /// with its environment naming the repository it works on, here this one. Returns the line the test harness
    /// prints for the test.
    pub fn run_a_test_as_git_would(&self, name: &str) -> String {
        let output = Command::new(env::current_exe().expect("the tests know their own path"))
            .args(["--exact", name])
            .env("GIT_DIR", self.directory.path().join(".git"))
            .output()
            .expect("the tests run");
        let line_of_the_test = format!("test {name} ");
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .find(|line| line.starts_with(&line_of_the_test))
            .unwrap_or_default()
            .to_owned()
    }

    /// The subject of each commit, newest first, one per line.
    pub fn commits(&self) -> String {
        self.git(&["log", "--format=%s"])
    }

    /// Each tag, one per line.
    pub fn tags(&self) -> String {
        self.git(&["tag", "--list"])
    }

    pub fn read(&self, path: &str) -> String {
        fs::read_to_string(self.directory.path().join(path)).expect("the file is read")
    }

    pub fn write(&self, path: &str, contents: &str) {
        let file = self.directory.path().join(path);
        fs::create_dir_all(file.parent().expect("the file is in a directory")).expect("its directory is created");
        fs::write(file, contents).expect("the file is written");
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message", message]);
    }

    fn git(&self, arguments: &[&str]) -> String {
        let output = self
            .command("git")
            .args([
                "-c",
                "user.name=A maintainer",
                "-c",
                "user.email=maintainer@example.com",
            ])
            .args(arguments)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {arguments:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// A command that runs in this repository and acts on it, whatever repository git's environment names.
    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        command.current_dir(self.directory.path());
        for variable in variables_that_name_a_repository() {
            command.env_remove(variable);
        }
        command
    }

    fn run_annotated_release(&self, arguments: &[&str]) -> Result<String, String> {
        let output = self
            .command(env!("CARGO_BIN_EXE_annotated-release"))
            .args(arguments)
            .output()
            .expect("annotated-release runs");
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
        }
    }
}

/// The variables that tell git of a repository other than the one it runs in, as git itself lists them. It sets them
/// for the commands of `git rebase --exec` in a linked worktree, and for hooks.
fn variables_that_name_a_repository() -> &'static [String] {
    static VARIABLES: OnceLock<Vec<String>> = OnceLock::new();
    VARIABLES.get_or_init(|| {
        let listed = Command::new("git")
            .args(["rev-parse", "--local-env-vars"])
            .output()
            .expect("git runs");
        assert!(
            listed.status.success(),
            "git can't list the variables that name a repository: {}",
            String::from_utf8_lossy(&listed.stderr)
        );
        String::from_utf8_lossy(&listed.stdout)
            .lines()
            .map(str::to_owned)
            .collect()
    })
}

fn lock_file(version: &str) -> String {
    format!(
        "\
[[package]]
name = \"annotated\"
version = \"{version}\"

[[package]]
name = \"annotated-derive\"
version = \"{version}\"
"
    )
}

fn changelog(version: &str) -> String {
    changelog_tagged(version, "annotated-v")
}

fn changelog_tagged(version: &str, tag_prefix: &str) -> String {
    format!(
        "\
# Changelog

## [Unreleased]

## [{version}] - 2026-11-12

[Unreleased]: https://github.com/pablocom/annotated/compare/{tag_prefix}{version}...HEAD
[{version}]: https://github.com/pablocom/annotated/releases/tag/{tag_prefix}{version}
"
    )
}
