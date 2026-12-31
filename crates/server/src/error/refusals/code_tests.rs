use yw_app::AppError;
use yw_app::ports::EmbedError;
use yw_code_model::answer::ContinuationRefused;
use yw_code_model::gaps::StopReason;
use yw_code_model::publication::{
    AnnouncementRefused, ArchiveError, PackError, PackKind, StateRefused,
};
use yw_code_model::snapshot::Revision;
use yw_code_team::{CodeError, EngineError};

use crate::error::ApiError;
use crate::error::tests::body_of;

fn unavailable() -> CodeError {
    let cause = std::io::Error::other("no such table: /data/yw.db.code");
    CodeError::Archive(ArchiveError::Unavailable(Box::new(cause)))
}

#[test]
fn every_refusal_of_the_code_graphs_has_its_status() {
    let archive = CodeError::Archive;
    let engine = CodeError::Engine;
    for (error, status, code) in [
        (CodeError::App(AppError::Unauthorized), 401, "unauthorized"),
        (CodeError::MayNotPublish, 403, "forbidden"),
        (CodeError::NoRepository, 404, "not_found"),
        (
            CodeError::NoRevision(Revision::parse(&"a".repeat(40)).unwrap()),
            404,
            "no_snapshot",
        ),
        (CodeError::ViewExpired, 410, "view_expired"),
        (CodeError::ScopeChanged, 409, "scope_changed"),
        (
            CodeError::Continuation(ContinuationRefused::Damaged),
            400,
            "invalid_continuation",
        ),
        (CodeError::TextsOff, 409, "texts_off"),
        (engine(EngineError::NoSuchReference), 422, "no_such_place"),
        (engine(EngineError::EmptyQuestion), 422, "invalid_question"),
        (
            engine(EngineError::Stopped(StopReason::Time)),
            503,
            "question_stopped",
        ),
        (
            archive(ArchiveError::Announced(AnnouncementRefused::Target)),
            422,
            "invalid_publication",
        ),
        (
            archive(ArchiveError::TooManyOpen),
            429,
            "too_many_publications",
        ),
        (
            archive(ArchiveError::State(StateRefused::Ended)),
            409,
            "publication_state",
        ),
        (
            archive(ArchiveError::Pack(PackError::Digest)),
            422,
            "invalid_pack",
        ),
        (
            archive(ArchiveError::PlaceTaken {
                kind: PackKind::Files,
                place: 0,
            }),
            409,
            "pack_taken",
        ),
        (
            archive(ArchiveError::TooLarge),
            413,
            "publication_too_large",
        ),
        (
            archive(ArchiveError::Moved { now: None }),
            409,
            "target_moved",
        ),
        (CodeError::Full, 429, "code_graph_busy"),
        (unavailable(), 503, "code_graph_unavailable"),
        (CodeError::Interrupted, 500, "internal"),
        (
            CodeError::Model(EmbedError::Count {
                asked: 2,
                answered: 1,
            }),
            500,
            "internal",
        ),
    ] {
        let told = ApiError::from(error);
        assert_eq!((told.status().as_u16(), told.code()), (status, code));
    }
}

#[tokio::test]
async fn what_failed_in_the_file_of_the_graphs_is_told_to_nobody() {
    let (_, body, _) = body_of(ApiError::from(unavailable())).await;
    let told = body.to_string();
    assert!(!told.contains("table") && !told.contains("/data"), "{told}");
}
