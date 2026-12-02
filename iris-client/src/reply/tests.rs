use std::time::Duration;

use super::{
    REPLY_ADMISSION_RETENTION, REPLY_AUTOMATIC_REPLAY_HORIZON, REPLY_REISSUE_MAX_GENERATIONS,
    REPLY_REPLAY_HORIZON_MARGIN, ReissueError, ReplyStatusClass, classify_reply_status,
    reissued_client_request_id, reply_status_room_not_joined,
};
use crate::types::ReplyStatusSnapshot;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RetentionContract {
    #[serde(rename = "replyAdmissionRetentionMs")]
    admission_retention: u64,
    #[serde(rename = "replyReplayHorizonMarginMs")]
    replay_horizon_margin: u64,
    #[serde(rename = "replyAutomaticReplayHorizonMs")]
    automatic_replay_horizon: u64,
}

#[test]
fn admission_constants_match_iris_contract() {
    let contract: RetentionContract = serde_json::from_str(include_str!(
        "../../../iris/testdata/reply_admission_retention.json"
    ))
    .expect("contract parses");
    assert_eq!(
        REPLY_ADMISSION_RETENTION,
        Duration::from_millis(contract.admission_retention)
    );
    assert_eq!(
        REPLY_REPLAY_HORIZON_MARGIN,
        Duration::from_millis(contract.replay_horizon_margin)
    );
    assert_eq!(
        REPLY_AUTOMATIC_REPLAY_HORIZON,
        Duration::from_millis(contract.automatic_replay_horizon)
    );
}

#[test]
fn reissued_ids_append_bounded_generation_suffix() {
    assert_eq!(
        reissued_client_request_id("chatbotgo:abc123", 1).expect("valid"),
        "chatbotgo:abc123:r1"
    );
    assert_eq!(
        reissued_client_request_id("chatbotgo:abc123", REPLY_REISSUE_MAX_GENERATIONS)
            .expect("valid"),
        "chatbotgo:abc123:r2"
    );
    assert_eq!(
        reissued_client_request_id(&"a".repeat(157), 1)
            .expect("limit")
            .len(),
        160
    );
}

#[test]
fn reissued_ids_reject_out_of_range_generations() {
    for generation in [0, REPLY_REISSUE_MAX_GENERATIONS + 1] {
        assert!(matches!(
            reissued_client_request_id("chatbotgo:abc123", generation),
            Err(ReissueError::GenerationOutOfRange { .. })
        ));
    }
}

#[test]
fn reissued_ids_reject_invalid_bases() {
    assert!(matches!(
        reissued_client_request_id(" ", 1),
        Err(ReissueError::EmptyBase)
    ));
    assert!(matches!(
        reissued_client_request_id("chatbotgo:abc123:r1", 2),
        Err(ReissueError::BaseAlreadyReissued { .. })
    ));
    for base in [
        "a".repeat(158),
        "a".repeat(159),
        "chatbotgo:abc 123".to_owned(),
    ] {
        assert!(matches!(
            reissued_client_request_id(&base, 1),
            Err(ReissueError::InvalidCandidate(_))
        ));
    }
}

#[test]
fn reply_status_classification_is_exact() {
    for state in ["queued", "preparing", "prepared", "sending"] {
        assert_eq!(
            classify_reply_status(state),
            ReplyStatusClass::Pending,
            "{state}"
        );
    }
    assert_eq!(
        classify_reply_status("handoff_completed"),
        ReplyStatusClass::HandoffCompleted
    );
    assert_eq!(classify_reply_status("failed"), ReplyStatusClass::Failed);
    for state in [
        "outcome_unknown",
        "",
        "future_state",
        "HANDOFF_COMPLETED",
        " handoff_completed",
        "handoff_completed\n",
        "FAILED",
        "failed ",
        "sent",
        "pending",
        "canceled",
    ] {
        assert_eq!(
            classify_reply_status(state),
            ReplyStatusClass::Unknown,
            "{state:?}"
        );
    }
    assert_eq!(ReplyStatusClass::Unknown.as_str(), "outcome_unknown");
}

#[test]
fn room_not_joined_requires_failed_state_and_exact_reason() {
    let snapshot = |state: &str, reason: Option<&str>| ReplyStatusSnapshot {
        state: state.to_owned(),
        reason: reason.map(str::to_owned),
        ..ReplyStatusSnapshot::default()
    };
    assert!(!reply_status_room_not_joined(&snapshot("failed", None)));
    assert!(reply_status_room_not_joined(&snapshot(
        "failed",
        Some("room_not_joined")
    )));
    assert!(!reply_status_room_not_joined(&snapshot(
        "failed",
        Some("future_reason")
    )));
    assert!(!reply_status_room_not_joined(&snapshot(
        "outcome_unknown",
        Some("room_not_joined")
    )));
    assert!(!reply_status_room_not_joined(&snapshot(
        "failed",
        Some("ROOM_NOT_JOINED")
    )));
}
