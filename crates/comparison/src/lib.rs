//! The same tasks done by several configurations, attempt by attempt: what comes next, what it may
//! cost and what it shows.
//!
//! A [`Plan`] names the configurations, the tasks and how often each task is done by each
//! configuration. A [`Comparison`] is the plan with what was found of its tasks and the attempts
//! made so far. It says which attempt comes next and whether the money reaches for it, and
//! [`Comparison::report`] counts what the attempts show. The first configuration is the one that
//! the others are held against.
//!
//! Whoever makes an attempt says how it ended. What does the work, and what judges it, is not known
//! here.
//!
//! Nothing here reads a file, starts a program or looks at a clock.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod attempt;
mod comparison;
mod money;
mod plan;
mod report;

pub use attempt::{Attempt, By, End, Ended, Slot};
pub use comparison::{Comparison, Fitness, Next, NotRecorded};
pub use money::{Money, Price};
pub use plan::{Configuration, Name, NotAName, Plan, PlanError};
pub use report::{
    Against, Change, Cost, LeftOpen, NoPrice, PerAccepted, Report, Standing, TaskChange, Times,
    Unfit, WhyOpen,
};
