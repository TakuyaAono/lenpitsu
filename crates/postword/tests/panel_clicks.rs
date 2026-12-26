//! Presses the buttons of the proposal panel with real pointer movement (after resizing the window too).

use egui::{Rect, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::ai::PanelAction;
use postword::{App, sample_document};
use pw_core::{DeleteGuard, Edit, EditKind};

fn app_with_proposals(n: usize) -> App {
    postword::lang::set("ja");
    let mut app = App::new(sample_document(), None);
    app.set_autosave_root(None);
    let (session, ai) = app.session_and_ai();
    let rev = session.doc().rev();
    let ids: Vec<_> = session.doc().blocks().iter().map(|b| b.id.clone()).collect();
    for (i, id) in ids.iter().take(n).enumerate() {
        let edits = vec![Edit::block(id.clone(), EditKind::Replace, format!("書き換えた文 {i}"))];
        ai.queue.propose(session, ai.policy, DeleteGuard::default(), "AI#1", rev, edits, "言い回し", "読みやすく", 0).unwrap();
    }
    ai.arrived = true;
    app
}

fn harness(app: App, size: Vec2) -> Harness<'static, App> {
    let mut h = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(1.25)
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
    h.run_steps(6);
    h
}

/// The topmost `label` inside the right panel.
fn in_panel(h: &Harness<'static, App>, label: &str, width: f32) -> Rect {
    let mut v: Vec<Rect> = h.query_all_by_label(label).map(|n| n.rect()).filter(|r| r.left() > width - 330.0).collect();
    v.sort_by(|a, b| a.top().total_cmp(&b.top()));
    *v.first().unwrap_or_else(|| panic!("{label} がパネルにない"))
}

/// Moves, presses, waits a little and releases, as a person would.
fn press(h: &mut Harness<'static, App>, r: Rect) {
    let p = r.center();
    h.hover_at(p);
    h.run_steps(2);
    h.drag_at(p);
    h.run_steps(4);
    h.drop_at(p);
    h.run_steps(4);
}

fn check(first: Vec2, then: Vec2, n: usize) {
    let mut h = harness(app_with_proposals(n), first);
    h.set_size(then);
    h.run_steps(4);
    let pending = h.state().ai().queue.pending_count();
    let r = in_panel(&h, "直す", then.x);
    press(&mut h, r);
    assert!(h.state().ai().editing.is_some(), "{then:?} {n}: 直す {r:?}");
    let r = in_panel(&h, "直すのをやめる", then.x);
    press(&mut h, r);
    assert!(h.state().ai().editing.is_none(), "{then:?} {n}: やめる {r:?}");
    let r = in_panel(&h, "承認", then.x);
    press(&mut h, r);
    assert_eq!(h.state().ai().queue.pending_count(), pending - 1, "{then:?} {n}: 承認 {r:?}");
    let r = in_panel(&h, "この提案で入れた変更を戻す", then.x);
    press(&mut h, r);
    assert!(!h.state().ai().queue.proposals().iter().any(|p| p.edits.iter().any(|e| e.state == pw_core::EditState::Accepted)), "{then:?} {n}: 戻す {r:?}");
}

#[test]
fn card_buttons_work_at_any_window_size() {
    let small = Vec2::new(1280.0, 820.0);
    for then in [small, Vec2::new(1536.0, 816.0), Vec2::new(1920.0, 1040.0), Vec2::new(2560.0, 1400.0), Vec2::new(3277.0, 1650.0)] {
        for n in [1, 4, 10] {
            check(small, then, n);
            check(then, then, n);
        }
    }
}

/// A long press is still a click (even when the release is late because drawing is heavy).
#[test]
fn a_slow_click_still_counts() {
    let size = Vec2::new(3277.0, 1650.0);
    let mut h = harness(app_with_proposals(4), size);
    let p = in_panel(&h, "直す", size.x).center();
    h.hover_at(p);
    h.run_steps(2);
    h.drag_at(p);
    h.run_steps(90);
    h.drop_at(p);
    h.run_steps(4);
    assert!(h.state().ai().editing.is_some());
}

/// Only finished proposals can be closed, one by one or all together. The text does not change, and undoing
/// the acceptance shows them again.
#[test]
fn finished_proposals_can_be_closed() {
    use pw_i18n::tr;
    let mut h = harness(app_with_proposals(4), Vec2::new(1100.0, 1400.0));
    let count = |h: &Harness<'static, App>, key: &str| h.query_all_by_label(&tr(key)).count();
    let shown = |h: &Harness<'static, App>| h.state().ai().queue.shown().map(|p| p.id.clone()).collect::<Vec<_>>();
    let ids = shown(&h);
    assert_eq!((count(&h, "panel-close"), count(&h, "panel-close-done")), (0, 0), "承認待ちは閉じられない");
    h.state_mut().ai_action(PanelAction::Accept(ids[0].clone(), None));
    h.run_steps(3);
    assert_eq!((count(&h, "panel-close"), count(&h, "panel-close-done")), (1, 0));
    let text = h.state().session().doc().plain_text();
    h.get_by_label(&tr("panel-close")).click();
    h.run_steps(3);
    assert_eq!(shown(&h), ids[1..]);
    assert_eq!(h.state().session().doc().plain_text(), text, "本文は変わらない");
    // When the acceptance is undone, it appears again as waiting for approval
    let ctx = h.ctx.clone();
    h.state_mut().run(pw_core::ids::UNDO, &ctx);
    h.run_steps(3);
    assert_eq!(shown(&h), ids);
    // Closing them all together leaves those waiting for approval
    h.state_mut().ai_action(PanelAction::Accept(ids[0].clone(), None));
    h.state_mut().ai_action(PanelAction::Reject(ids[2].clone(), None));
    h.run_steps(3);
    h.get_by_label(&tr("panel-close-done")).click();
    h.run_steps(3);
    assert_eq!(shown(&h), [ids[1].clone(), ids[3].clone()]);
    // "Roll back AI changes" does not roll back closed ones. It cannot be pressed when there is nothing to
    // roll back
    let can = |h: &Harness<'static, App>| h.state().cmd_state(pw_core::ids::AI_REVERT).enabled;
    let has = |h: &Harness<'static, App>, i: usize| h.state().session().doc().plain_text().contains(&format!("書き換えた文 {i}"));
    assert!(!can(&h));
    h.state_mut().ai_action(PanelAction::Accept(ids[1].clone(), None));
    assert!(can(&h) && has(&h, 0) && has(&h, 1));
    h.state_mut().ai_action(PanelAction::Revert(None));
    assert!(!can(&h) && has(&h, 0) && !has(&h, 1));
}

/// The width of the list does not change even with a proposal that became stale because another correction
/// was accepted.
#[test]
fn an_outdated_proposal_keeps_the_list_width() {
    use pw_i18n::tr;
    let mut app = app_with_proposals(1);
    let (session, ai) = app.session_and_ai();
    let (id, rev) = (session.doc().blocks()[0].id.clone(), session.doc().rev());
    ai.queue.propose(session, ai.policy, DeleteGuard::default(), "AI#1", rev, vec![Edit::block(id, EditKind::Replace, "別の直し")], "", "", 0).unwrap();
    // In a narrow list, the state does not fit on one line
    let mut h = harness(app, Vec2::new(640.0, 1000.0));
    let left = |h: &Harness<'static, App>| h.get_all_by_label(&tr("ai-proposal")).map(|n| n.rect().left()).fold(0.0, f32::max);
    let before = left(&h);
    let first = h.state().ai().queue.proposals()[0].id.clone();
    h.state_mut().ai_action(PanelAction::Accept(first, None));
    h.run_steps(20);
    let row = h.get_by_label(&tr("state-stale.edit")).rect();
    assert_eq!(left(&h), before);
    assert!(row.right() <= 640.0 && row.left() >= before, "{row:?}");
}

/// A proposal with points still to check is not closed together with others, but can be closed alone once the
/// corrections are settled.
#[test]
fn a_proposal_with_open_questions_closes_one_by_one() {
    use pw_i18n::{t, tr};
    let mut app = app_with_proposals(1);
    let (session, ai) = app.session_and_ai();
    let id = ai.queue.proposals()[0].id.clone();
    let rev = session.doc().rev();
    ai.queue.add_notes(session.doc(), ai.policy, "AI#1", Some(&id), rev, "", vec![(None, "どちらですか".into())]).unwrap();
    ai.queue.close(Some(&id));
    assert_eq!(ai.queue.shown().count(), 1, "承認待ちは閉じられない");
    let mut h = harness(app, Vec2::new(1100.0, 1400.0));
    h.get_by_label(&t!("status-pending", count = 1));
    h.state_mut().ai_action(PanelAction::Reject(id.clone(), None));
    h.state_mut().ai_action(PanelAction::Close(None));
    h.run_steps(3);
    // Once the corrections are settled, it is not counted as waiting for approval even if points to check
    // remain, and closing the document does not ask about it
    assert!(h.query_by_label(&t!("status-pending", count = 1)).is_none());
    assert_eq!(h.query_all_by_label(&t!("panel-questions-left", count = 1)).count(), 2);
    assert_eq!(h.state().ai().queue.pending_count(), 0);
    h.get_by_label(&tr("dialog-close")).click();
    h.run_steps(3);
    assert_eq!(h.state().ai().queue.shown().count(), 0);
}
