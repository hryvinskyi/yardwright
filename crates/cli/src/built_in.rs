//! What yw does itself for the extensions of a project: it runs their modules, and has checks of its own.

use yw_check_headers as headers;
use yw_domain::program;
use yw_extension::{ExtensionId, ExtensionVersion};
use yw_extension_host::{BuiltIn, Finder, Host};
use yw_extension_kit::{SettingRule, Unjudged, Verdict, Work};

use crate::release;

/// What the identifiers of these checks begin with, and of nothing else.
const OWN: &str = "yw.";

/// The command by which yw is started for a call of a module or of one of these checks.
const HOST: &str = "extension-host";

/// How a check judges work.
pub type Judge = fn(&Work<'_>) -> Result<Verdict, Unjudged>;

/// One of these checks.
struct Check {
    id: &'static str,
    version: &'static str,
    settings: &'static [(&'static str, SettingRule)],
    judge: Judge,
}

const CHECKS: [Check; 1] = [Check {
    id: "yw.headers",
    version: headers::VERSION,
    settings: &headers::SETTINGS,
    judge: headers::judge,
}];

impl Check {
    fn described(&self) -> Option<BuiltIn> {
        Some(BuiltIn {
            id: ExtensionId::try_from(self.id.to_owned()).ok()?,
            version: ExtensionVersion::try_from(self.version.to_owned()).ok()?,
            settings: self.settings.iter().copied().collect(),
        })
    }
}

/// What finds the extensions of a project here.
pub fn finder() -> Finder {
    let host = release::program_file().ok().map(|program| Host {
        program,
        name: program::NAME,
        command: HOST,
    });
    Finder {
        host,
        own: OWN,
        built_in: CHECKS.iter().filter_map(Check::described).collect(),
    }
}

/// How the check known by this `id` judges, when it still has this `version`.
pub fn judge_of(id: &ExtensionId, version: &ExtensionVersion) -> Option<Judge> {
    let check = CHECKS.iter().find(|check| check.id == id.as_str())?;
    (check.version == version.as_str()).then_some(check.judge)
}
