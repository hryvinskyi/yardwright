//! What a report says to a person.

use std::fmt::Write as _;

use super::pool::PoolLocal;
use super::{Finding, Report, Roles, Status};

const fn word(status: Status) -> &'static str {
    match status {
        Status::Verified => "verified",
        Status::Blocked => "blocked",
        Status::LiveOnly => "live only",
    }
}

/// Writes what `finding` says is in the way under its line, which begins with `indent`: every line of
/// that further in than what else stands under there.
fn write_why(out: &mut String, indent: &str, finding: &Finding) {
    for line in finding.why.iter().flat_map(|why| why.lines()) {
        if line.is_empty() {
            out.push('\n');
        } else {
            let _ = writeln!(out, "{indent}    {line}");
        }
    }
}

/// How the options of an agent stand, with the code of what is wrong with them.
fn standing(profile: &Finding) -> String {
    match profile.status {
        Status::Verified | Status::LiveOnly => word(profile.status).to_owned(),
        Status::Blocked => format!("{}, {}", word(profile.status), profile.code),
    }
}

fn write_roles(out: &mut String, indent: &str, roles: &Roles) {
    for (role, profile) in roles {
        let _ = writeln!(
            out,
            "{indent}{} {} ({}), hooks {} ({})",
            role.as_str(),
            profile.host.unwrap_or("unavailable"),
            standing(&profile.profile),
            word(profile.hooks.status),
            profile.hooks.code
        );
        write_why(out, indent, &profile.profile);
        let timeout = profile
            .timeout_ms
            .map_or_else(|| "run limit".to_owned(), |ms| format!("{ms} ms"));
        let _ = writeln!(
            out,
            "{indent}  model {}, effort {}, timeout {timeout}",
            profile.model.as_deref().unwrap_or("host default"),
            profile
                .reasoning_effort
                .as_deref()
                .unwrap_or("host default")
        );
    }
}

impl Report {
    pub(in crate::commands) fn text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "Run settings {} ({})",
            word(self.settings.status),
            self.settings.code
        );
        write_why(&mut out, "", &self.settings);
        let base = word(self.base.status);
        let _ = writeln!(out, "  Base {base} ({})", self.base.code);
        write_why(&mut out, "  ", &self.base);
        for (name, finding) in &self.dependencies {
            let _ = writeln!(out, "  {name} {} ({})", word(finding.status), finding.code);
        }
        write_roles(&mut out, "  ", &self.profiles);
        for (name, roles) in &self.named_profiles {
            let _ = writeln!(out, "  Profile {name}");
            write_roles(&mut out, "    ", roles);
        }
        if let Some(limits) = &self.limits {
            let budget = limits.budget_micros.map_or_else(
                || "unlimited".to_owned(),
                |micros| format!("{}.{:06} USD", micros / 1_000_000, micros % 1_000_000),
            );
            let tokens = limits
                .tokens
                .map_or_else(|| "unlimited".to_owned(), |tokens| tokens.to_string());
            let _ = writeln!(
                out,
                "  Limits {} ms, {} fix rounds, {budget}, {tokens} tokens",
                limits.time_ms, limits.fix_rounds
            );
        }
        let _ = writeln!(
            out,
            "  Checks {} ({} required, {} preparation, {} before push, {} views, {} clean-up)",
            word(self.checks.finding.status),
            self.checks.required,
            self.checks.preparation,
            self.checks.before_push,
            self.checks.views,
            self.checks.clean_up
        );
        write_why(&mut out, "  ", &self.checks.finding);
        for (stage, names) in &self.checks.stages {
            if !names.is_empty() {
                let shown = names.join(", ");
                let _ = writeln!(out, "    {stage} {shown}");
            }
        }
        for (executor, names) in &self.checks.executors {
            let shown = if names.is_empty() {
                "no command of the run settings".to_owned()
            } else {
                names.join(", ")
            };
            let _ = writeln!(out, "    executor {executor} runs {shown}");
        }
        let local = match self.pool.local {
            PoolLocal::Absent => "absent",
            PoolLocal::Invalid => "invalid",
            PoolLocal::Unprepared => "unprepared",
            PoolLocal::Exhausted => "locally exhausted",
            PoolLocal::Stale => "stale local records",
            PoolLocal::Ready => "locally ready",
        };
        let _ = writeln!(
            out,
            "  Pool {local}, availability {}, run mode {}",
            word(self.pool.availability.status),
            self.pool.use_for_run.code
        );
        write_why(&mut out, "  ", &self.pool.use_for_run);
        out
    }
}

#[cfg(test)]
#[path = "printed_tests.rs"]
mod tests;
