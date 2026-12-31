//! Git over the checkout's commits and files, without the ways this machine has of its own to merge.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

use yw_domain::commit::CommitSha;

use super::git::{common_dir, git, git_command, run};
use super::{TreeError, Trees};

/// Where the git directory lies that [`Apart`] works in, in the one of the checkout. It stands beside the
/// directory for yw's settings there: some repositories have that by its older name, and once there is one by
/// the new name, theirs is not read any more.
const PLACE: &str = "yw-merging";

/// What of the caller's environment would lead git elsewhere or bring settings along.
const LEADS_ELSEWHERE: [&str; 6] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_PARAMETERS",
    "GIT_INDEX_FILE",
    "GIT_WORK_TREE",
];

/// A git directory that holds nothing but the way to the checkout's objects. A setting can be put out of
/// force one by one, but no option of git leaves out the attributes that a person keeps in the checkout's
/// own directory, and those choose the programs that merge.
pub(super) struct Apart {
    dir: PathBuf,
    objects: String,
    /// The file that says where the history of a shallow clone ends.
    shallow: Option<PathBuf>,
    /// The settings of a checkout that fetches files only once git needs them. It cannot do that without
    /// the settings that lead to the remote and sign in there.
    fetches_by: Option<PathBuf>,
}

impl Trees {
    /// Git over the objects of the checkout and nothing else of it.
    pub(super) fn apart(&self) -> Result<Apart, TreeError> {
        let common = common_dir(self.checkout())?;
        let dir = common.join(PLACE);
        if !dir.join("HEAD").is_file() {
            make(
                &dir,
                &git(self.checkout(), ["rev-parse", "--show-object-format"])?,
            )?;
        }
        let promises = ["config", "--get-regexp", r"^remote\..*\.promisor$"];
        let is_partial = run(self.checkout(), promises)?.status.success();
        let shallow = common.join("shallow");
        Ok(Apart {
            dir,
            objects: git(
                self.checkout(),
                [
                    "rev-parse",
                    "--path-format=absolute",
                    "--git-path",
                    "objects",
                ],
            )?,
            shallow: shallow.is_file().then_some(shallow),
            fetches_by: is_partial.then(|| common.join("config")),
        })
    }
}

/// Makes the directory beside its place first, so that nobody who works at the same time finds half of it.
fn make(dir: &Path, object_format: &str) -> Result<(), TreeError> {
    let beside = dir.with_extension(process::id().to_string());
    let format = format!("--object-format={object_format}");
    let place = beside.to_string_lossy();
    let parent = dir.parent().unwrap_or(dir);
    fs::create_dir_all(parent)?;
    git(
        parent,
        ["init", "--quiet", "--bare", "--template=", &format, &place],
    )?;
    match fs::rename(&beside, dir) {
        Ok(()) => Ok(()),
        Err(_) if dir.join("HEAD").is_file() => Ok(fs::remove_dir_all(&beside)?),
        Err(error) => Err(error.into()),
    }
}

impl Apart {
    /// Git, which knows of attributes, hooks, replaced commits and settings only what every machine does.
    pub(super) fn command(&self) -> Command {
        let mut command = git_command(&self.dir);
        for variable in LEADS_ELSEWHERE {
            command.env_remove(variable);
        }
        command
            .env("GIT_DIR", &self.dir)
            .env("GIT_OBJECT_DIRECTORY", &self.objects)
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_NO_REPLACE_OBJECTS", "1");
        // The last setting of a name counts, so what is fixed here comes after what is brought along.
        if let Some(settings) = &self.fetches_by {
            command.args(["-c", &format!("include.path={}", settings.display())]);
        } else {
            command
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1");
        }
        if let Some(shallow) = &self.shallow {
            command.env("GIT_SHALLOW_FILE", shallow);
        }
        command
            .args(["-c", "core.attributesFile=/dev/null"])
            .args(["-c", "merge.default=text"])
            .args(["-c", "merge.renames=true"])
            .args(["-c", "merge.renameLimit=7000"])
            .args(["-c", "merge.directoryRenames=conflict"])
            .args(["-c", "merge.renormalize=false"]);
        command
    }

    /// The same without any attributes of the project either. The commits have names as long as `commit`'s.
    pub(super) fn without_attributes(&self, commit: &CommitSha) -> Command {
        let nothing = if commit.as_str().len() == 64 {
            "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321"
        } else {
            "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
        };
        let mut command = self.command();
        command.env("GIT_ATTR_SOURCE", nothing);
        command
    }
}
