use super::*;

const SERVER: &str = "https://vmate.aster0.dev";
const REGNO: &str = "22BCE0001";

fn kept(token: &str) -> Refresh {
    Refresh {
        server: SERVER.into(),
        token: token.into(),
        regno: REGNO.into(),
    }
}

fn input<'a>(refresh: Option<&'a Refresh>, allow_proof: bool, now_ms: i64) -> StepInput<'a> {
    StepInput {
        server: SERVER,
        regno: Some(REGNO),
        refresh,
        saved_jwt: None,
        allow_proof,
        now_ms,
    }
}

#[test]
fn ready_jwt_is_reused_until_renew_ahead_then_cleared_before_refresh() {
    let mut machine = AuthMachine::new();
    let refresh = kept("vrt_1");
    let (stamp, effects) = machine.on_issued(
        GrantKind::Refresh,
        SERVER,
        REGNO,
        "jwt-1".into(),
        1_000_000,
        Some("vrt_2".into()),
    );
    assert_eq!(
        stamp,
        Stamp {
            generation: 1,
            jwt_epoch: 1
        }
    );
    assert!(effects.contains(&Effect::SetSocketAuth(Some("jwt-1".into()))));

    // Still fresh: reused with no effects.
    let (step, effects) = machine.next_step(&input(Some(&refresh), true, 900_000));
    assert!(matches!(step, Step::Ready(s) if s == stamp));
    assert!(effects.is_empty());

    // Within RENEW_AHEAD_MS: clears expired socket auth before fetching a new token via refresh.
    let (step, effects) =
        machine.next_step(&input(Some(&refresh), true, 1_000_000 - RENEW_AHEAD_MS));
    assert!(matches!(step, Step::FetchToken(Grant::Refresh(r)) if r.token.expose() == "vrt_1"));
    assert_eq!(
        effects,
        vec![Effect::SetSocketAuth(None), Effect::SaveJwt(None)]
    );
    assert_eq!(machine.socket_jwt(), None);
}

#[test]
fn a_saved_jwt_is_taken_up_after_a_restart_only_while_fresh_and_for_its_student() {
    fn with<'a>(
        saved: &'a Jwt,
        refresh: &'a Refresh,
        regno: &'a str,
        now_ms: i64,
    ) -> StepInput<'a> {
        StepInput {
            server: SERVER,
            regno: Some(regno),
            refresh: Some(refresh),
            saved_jwt: Some(saved),
            allow_proof: false,
            now_ms,
        }
    }
    let saved = Jwt {
        server: SERVER.into(),
        regno: REGNO.into(),
        token: "jwt-saved".into(),
        expires_at_ms: 1_000_000,
    };
    let refresh = kept("");
    let mut machine = AuthMachine::new();
    let (step, effects) = machine.next_step(&with(&saved, &refresh, REGNO, 900_000));
    assert!(matches!(step, Step::Ready(_)));
    assert!(effects.contains(&Effect::SetSocketAuth(Some("jwt-saved".into()))));
    assert_eq!(
        machine.socket_jwt().as_ref().map(|t| t.expose()),
        Some("jwt-saved")
    );

    // Too close to its end, or another student's: renewed instead.
    for (regno, now_ms) in [(REGNO, 1_000_000 - RENEW_AHEAD_MS), ("22BCE0002", 0)] {
        let mut machine = AuthMachine::new();
        let (step, _) = machine.next_step(&with(&saved, &refresh, regno, now_ms));
        assert!(!matches!(step, Step::Ready(_)));
        assert_eq!(machine.socket_jwt(), None);
    }
}

#[test]
fn a_renewal_without_a_refresh_token_saves_its_jwt_and_still_marks_the_student() {
    let mut machine = AuthMachine::new();
    let (_, effects) =
        machine.on_issued(GrantKind::Refresh, SERVER, REGNO, "jwt-2".into(), 5, None);
    assert!(effects.contains(&Effect::SaveRefresh(Some(kept("")))));
    assert!(effects.contains(&Effect::SaveJwt(Some(Jwt {
        server: SERVER.into(),
        regno: REGNO.into(),
        token: "jwt-2".into(),
        expires_at_ms: 5,
    }))));
}

#[test]
fn trailing_slash_in_server_url_still_matches_refresh_token() {
    let mut machine = AuthMachine::new();
    let refresh = Refresh {
        server: format!("{SERVER}/"),
        token: "vrt_1".into(),
        regno: REGNO.into(),
    };
    let step_in = StepInput {
        server: SERVER,
        regno: Some(REGNO),
        refresh: Some(&refresh),
        saved_jwt: None,
        allow_proof: true,
        now_ms: 0,
    };
    let (step, _) = machine.next_step(&step_in);
    assert!(matches!(step, Step::FetchToken(Grant::Refresh(r)) if r.token.expose() == "vrt_1"));
}

#[test]
fn stale_device_removed_never_wipes_a_newer_generation() {
    let mut machine = AuthMachine::new();
    let (old_stamp, _) = machine.on_issued(
        GrantKind::Proof,
        SERVER,
        REGNO,
        "jwt-old".into(),
        1_000_000,
        Some("vrt_old".into()),
    );
    // A new proof replaces the identity, bumping generation.
    let (new_stamp, _) = machine.on_issued(
        GrantKind::Proof,
        SERVER,
        REGNO,
        "jwt-new".into(),
        2_000_000,
        Some("vrt_new".into()),
    );
    assert!(new_stamp.generation > old_stamp.generation);

    // Late device_removed from old generation is ignored.
    let (applied, effects) = machine.on_device_removed(old_stamp.generation);
    assert!(!applied);
    assert!(effects.is_empty());
    assert_eq!(
        machine.socket_jwt().as_ref().map(|t| t.expose()),
        Some("jwt-new")
    );

    // Routine refresh keeps the same generation, so a real device_removed still applies.
    let (refreshed, _) = machine.on_issued(
        GrantKind::Refresh,
        SERVER,
        REGNO,
        "jwt-new-2".into(),
        3_000_000,
        Some("vrt_new_2".into()),
    );
    assert_eq!(refreshed.generation, new_stamp.generation);
    let (applied, effects) = machine.on_device_removed(new_stamp.generation);
    assert!(applied);
    assert!(effects.contains(&Effect::SaveRefresh(None)));
    assert!(effects.contains(&Effect::ForgetForwarding));
    assert!(effects.contains(&Effect::SetSocketAuth(None)));
}

#[test]
fn stale_jwt_rejected_does_not_invalidate_a_newer_jwt() {
    let mut machine = AuthMachine::new();
    let (first, _) = machine.on_issued(
        GrantKind::Refresh,
        SERVER,
        REGNO,
        "jwt-1".into(),
        1_000_000,
        Some("vrt_1".into()),
    );
    let (second, _) = machine.on_issued(
        GrantKind::Refresh,
        SERVER,
        REGNO,
        "jwt-2".into(),
        2_000_000,
        Some("vrt_2".into()),
    );
    let (changed, effects) = machine.on_jwt_rejected(Some(first.jwt_epoch));
    assert!(!changed);
    assert!(effects.is_empty());
    assert_eq!(
        machine.socket_jwt().as_ref().map(|t| t.expose()),
        Some("jwt-2")
    );

    let (changed, effects) = machine.on_jwt_rejected(Some(second.jwt_epoch));
    assert!(changed);
    assert_eq!(
        effects,
        vec![Effect::SetSocketAuth(None), Effect::SaveJwt(None)]
    );
    assert_eq!(machine.socket_jwt(), None);
}

#[test]
fn transient_token_error_keeps_refresh_while_refused_drops_it() {
    let mut machine = AuthMachine::new();
    let refused = |code| EdgeError::Status {
        code,
        message: String::new(),
    };
    let (retry, effects) =
        machine.on_token_refused(GrantKind::Refresh, &refused(ServerCode::ServerError));
    assert!(!retry);
    assert!(effects.is_empty());

    let (retry, effects) =
        machine.on_token_refused(GrantKind::Refresh, &refused(ServerCode::RefreshInvalid));
    assert!(retry);
    assert!(effects.contains(&Effect::SaveRefresh(None)));
    assert!(!effects.contains(&Effect::ForgetForwarding));

    let (retry, effects) =
        machine.on_token_refused(GrantKind::Refresh, &refused(ServerCode::DeviceRemoved));
    assert!(retry);
    assert!(effects.contains(&Effect::SaveRefresh(None)));
    assert!(effects.contains(&Effect::ForgetForwarding));

    // Proof refusal never retries in a loop.
    let (retry, effects) =
        machine.on_token_refused(GrantKind::Proof, &refused(ServerCode::DeviceRemoved));
    assert!(!retry);
    assert!(effects.is_empty());
    let (retry, effects) = machine.on_token_refused(GrantKind::Refresh, &EdgeError::Offline);
    assert!(!retry);
    assert!(effects.is_empty());
}

#[test]
fn unasked_call_without_grant_is_blocked_with_consent_denied() {
    let mut machine = AuthMachine::new();
    let (step, effects) = machine.next_step(&input(None, false, 0));
    assert!(matches!(step, Step::Blocked(Blocked::ConsentDenied)));
    assert!(effects.is_empty());

    let (step, _) = machine.next_step(&StepInput {
        server: SERVER,
        regno: None,
        refresh: None,
        saved_jwt: None,
        allow_proof: true,
        now_ms: 0,
    });
    assert!(matches!(step, Step::Blocked(Blocked::NotSignedIn)));
}

#[test]
fn a_proved_ticket_is_traded_in_again_until_the_server_says_no() {
    let mut machine = AuthMachine::new();
    let ticket = |machine: &mut AuthMachine, now_ms| match machine
        .next_step(&input(None, false, now_ms))
        .0
    {
        Step::FetchToken(Grant::Ticket(ticket)) => Some(ticket),
        _ => None,
    };
    machine.on_proved(SERVER, "22bce0001", "t1".into(), 0);
    assert!(machine.has_usable_identity(SERVER, Some(REGNO), None));
    // A lost answer, the server busy, or the engine still on it: the ticket stays, so no
    // proof runs again (not even where proving isn't allowed).
    for error in [
        EdgeError::Offline,
        EdgeError::Status {
            code: ServerCode::ServerError,
            message: String::new(),
        },
        EdgeError::Status {
            code: ServerCode::ProofPending,
            message: String::new(),
        },
    ] {
        assert_eq!(
            ticket(&mut machine, 1).as_ref().map(|t| t.expose()),
            Some("t1")
        );
        assert_eq!(
            machine.on_token_refused(GrantKind::Ticket, &error),
            (false, Vec::new())
        );
    }
    // Another student never takes it, and it goes.
    let other = StepInput {
        regno: Some("22BCE0002"),
        ..input(None, false, 1)
    };
    assert!(matches!(
        machine.next_step(&other).0,
        Step::Blocked(Blocked::ConsentDenied)
    ));
    assert_eq!(ticket(&mut machine, 1), None);
    machine.on_proved(SERVER, REGNO, "t1".into(), 0);
    // The server turned it down: proving is next.
    let unknown = EdgeError::Status {
        code: ServerCode::Unknown("challenge_invalid".into()),
        message: String::new(),
    };
    assert_eq!(
        ticket(&mut machine, 1).as_ref().map(|t| t.expose()),
        Some("t1")
    );
    assert_eq!(
        machine.on_token_refused(GrantKind::Ticket, &unknown),
        (false, Vec::new())
    );
    assert!(matches!(
        machine.next_step(&input(None, true, 1)).0,
        Step::FetchToken(Grant::Proof)
    ));

    // Issued: the ticket is spent. Expired: proving is next.
    machine.on_proved(SERVER, REGNO, "t2".into(), 0);
    machine.on_issued(
        GrantKind::Ticket,
        SERVER,
        REGNO,
        "jwt".into(),
        0,
        Some("vrt_1".into()),
    );
    machine.on_forget("explicit");
    assert_eq!(ticket(&mut machine, 1), None);
    machine.on_proved(SERVER, REGNO, "t3".into(), 0);
    assert_eq!(ticket(&mut machine, PROVED_TICKET_MS), None);
    assert!(!machine.has_usable_identity(SERVER, Some(REGNO), None));
}

#[test]
fn matching_refresh_requires_a_known_regno() {
    let refresh = kept("vrt_1");
    assert!(matching_refresh(SERVER, None, Some(&refresh)).is_none());
    assert!(matching_refresh(SERVER, Some(REGNO), Some(&refresh)).is_some());
    assert!(matching_refresh(SERVER, Some("22BCE9999"), Some(&refresh)).is_none());
    let machine = AuthMachine::new();
    assert!(!machine.has_usable_identity(SERVER, None, Some(&refresh)));
}

#[test]
fn device_removed_on_refresh_is_reported_only_for_generations_before_it() {
    let mut machine = AuthMachine::new();
    let before = machine.stamp().generation;
    let refused = EdgeError::Status {
        code: ServerCode::DeviceRemoved,
        message: "Removed on another phone.".into(),
    };
    let (retry, effects) = machine.on_token_refused(GrantKind::Refresh, &refused);
    assert!(retry);
    assert!(effects.contains(&Effect::ForgetForwarding));
    assert_eq!(
        machine.removed_since(before).as_deref(),
        Some("Removed on another phone.")
    );
    // Calls started after the removal don't inherit the old removal.
    let after = machine.stamp().generation;
    assert_eq!(machine.removed_since(after), None);
    // A later sign-in or forget clears it.
    machine.on_issued(
        GrantKind::Proof,
        SERVER,
        REGNO,
        "jwt-new".into(),
        1_000_000,
        Some("vrt_new".into()),
    );
    assert_eq!(machine.removed_since(before), None);
}
