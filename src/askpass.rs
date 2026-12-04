//! The askpass helper: how a password reaches a program that asks for one.
//!
//! ssh, sudo and git do not take a password as an argument or from a
//! variable. They run a helper program, with the question as its argument,
//! and read the answer from what it prints: `SSH_ASKPASS`, `SUDO_ASKPASS`,
//! `GIT_ASKPASS`. For a run that has `askpass` answers, Keyholder is that
//! helper: [`install`] writes the answers to a private file of the run and
//! puts a `kh-askpass` program next to it, and the program, started by ssh or
//! sudo, prints the answer to the question it was asked ([`run`]).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// The helper's file name, without the system's extension.
pub const HELPER: &str = "kh-askpass";

/// Names the file with the answers. Set only by the runner.
pub const ENV_ANSWERS: &str = "KEYHOLDER_ASKPASS_FILE";

/// One answer: given when the question contains `prompt`, in any letter
/// case. An empty `prompt` answers every question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    #[serde(default)]
    pub prompt: String,
    pub answer: String,
}

/// The first answer whose `prompt` is part of the question.
pub fn pick<'a>(answers: &'a [Answer], question: &str) -> Option<&'a str> {
    let question = question.to_lowercase();
    answers
        .iter()
        .find(|a| question.contains(&a.prompt.to_lowercase()))
        .map(|a| a.answer.as_str())
}

/// Whether this process was started as the helper, by its own name.
pub fn invoked_as_helper() -> bool {
    std::env::args_os()
        .next()
        .as_deref()
        .map(Path::new)
        .and_then(Path::file_stem)
        .is_some_and(|stem| stem == HELPER)
}

/// The helper itself: prints the answer to the question in the first
/// argument. Returns the process exit code; a question nobody answered is a
/// failure, so the program that asked reports it instead of sending nothing.
pub fn run() -> i32 {
    let question = std::env::args().nth(1).unwrap_or_default();
    let answers: Vec<Answer> = std::env::var_os(ENV_ANSWERS)
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default();
    match pick(&answers, &question) {
        Some(answer) => {
            println!("{answer}");
            0
        }
        None => {
            // The question is the program's own text, never a value.
            eprintln!("keyholder: no askpass answer matches the question {question:?}");
            1
        }
    }
}

/// Prepares the helper for one run, in the run's private directory: the
/// answers in a file only the owner can read, and `kh-askpass` as a link to
/// `program`. Returns the variables that make ssh, sudo and git use it.
pub fn install(dir: &Path, answers: &[Answer], program: &Path) -> Result<Vec<(String, String)>> {
    let fail = |what: &str, e: std::io::Error| Error::other(format!("askpass: {what}: {e}"));
    let file = dir.join("askpass.json");
    let text = serde_json::to_vec(answers)
        .map_err(|e| Error::other(format!("askpass: encode the answers: {e}")))?;
    crate::runner::write_private(&file, &text).map_err(|e| fail("write the answers", e))?;
    let helper = dir.join(format!("{HELPER}{}", std::env::consts::EXE_SUFFIX));
    link(program, &helper).map_err(|e| fail("install the helper", e))?;
    let helper = helper.to_string_lossy().into_owned();
    Ok(vec![
        (ENV_ANSWERS.to_owned(), file.to_string_lossy().into_owned()),
        ("SSH_ASKPASS".to_owned(), helper.clone()),
        // Without it ssh only uses the helper when it has no terminal.
        ("SSH_ASKPASS_REQUIRE".to_owned(), "force".to_owned()),
        ("SUDO_ASKPASS".to_owned(), helper.clone()),
        ("GIT_ASKPASS".to_owned(), helper),
        // git must ask the helper, never a terminal it may have inherited.
        ("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned()),
    ])
}

#[cfg(unix)]
fn link(program: &Path, helper: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(program, helper)
}

/// Windows needs a privilege to create a symbolic link; a hard link, or a
/// copy when the directories are on different volumes, needs none.
#[cfg(not(unix))]
fn link(program: &Path, helper: &Path) -> std::io::Result<()> {
    std::fs::hard_link(program, helper).or_else(|_| std::fs::copy(program, helper).map(drop))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answers() -> Vec<Answer> {
        vec![
            Answer {
                prompt: "Username".into(),
                answer: "ci-bot".into(),
            },
            Answer {
                prompt: "password".into(),
                answer: "pw-fake".into(),
            },
        ]
    }

    #[test]
    fn picks_by_what_the_question_contains() {
        let a = answers();
        assert_eq!(
            pick(&a, "Username for 'https://git.example.test': "),
            Some("ci-bot")
        );
        assert_eq!(
            pick(&a, "Password for 'https://ci-bot@git.example.test': "),
            Some("pw-fake")
        );
        assert_eq!(pick(&a, "[sudo] password for ana: "), Some("pw-fake"));
        assert_eq!(pick(&a, "Enter PIN: "), None);
    }

    #[test]
    fn an_empty_prompt_answers_everything() {
        let a = [Answer {
            prompt: String::new(),
            answer: "pw-fake".into(),
        }];
        assert_eq!(pick(&a, "anything at all"), Some("pw-fake"));
        assert_eq!(pick(&a, ""), Some("pw-fake"));
    }

    #[test]
    fn install_writes_a_private_file_and_names_the_helper() {
        let dir = tempfile::tempdir().unwrap();
        let program = std::env::current_exe().unwrap();
        let env = install(dir.path(), &answers(), &program).unwrap();
        let get = |name: &str| {
            env.iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| panic!("{name} is set"))
        };
        let stored: Vec<Answer> =
            serde_json::from_slice(&std::fs::read(get(ENV_ANSWERS)).unwrap()).unwrap();
        assert_eq!(stored, answers());
        let helper = get("SSH_ASKPASS");
        assert_eq!(get("SUDO_ASKPASS"), helper);
        assert_eq!(get("GIT_ASKPASS"), helper);
        assert_eq!(get("SSH_ASKPASS_REQUIRE"), "force");
        assert!(Path::new(&helper).exists());
        assert_eq!(Path::new(&helper).file_stem().unwrap(), HELPER);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(get(ENV_ANSWERS))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }
}
